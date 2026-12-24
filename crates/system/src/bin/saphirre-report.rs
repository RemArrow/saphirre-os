//! Writes down what helps to find out why something doesn't work. It stays on this computer.
use anyhow::{Context, Result};
use saphirre_system::{bundle, channel, report::{Cleaner, without_repeats}, run, snapshot};
use std::fs;
use std::path::PathBuf;

const HELP: &str = "\
saphirre-report: write a file about this computer, for when you ask for help

It says which hardware and versions you have, and what went wrong since the start.
Names, addresses and serial numbers are taken out. Nothing is sent anywhere.";

/// Packages of other people that most problems are about.
const PARTS: &[&str] = &["linux-zen", "linux-lts", "linux-firmware", "mesa", "nvidia-utils", "qt6-base", "plasma-workspace", "plasma-desktop", "pipewire", "wireplumber", "networkmanager", "steam"];

fn read(path: &str) -> String { fs::read_to_string(path).unwrap_or_default().trim().to_string() }

/// What a command says. That it fails is worth knowing too.
fn say(cmd: &str, args: &[&str]) -> String {
    let text = run(cmd, args).unwrap_or_else(|e| format!("({e:#})"));
    let lines = text.lines().map(|line| line.char_indices().nth(400).map_or(line, |(end, _)| &line[..end]));
    let text = lines.collect::<Vec<_>>().join("\n");
    if text.trim().is_empty() { "nothing".into() } else { text }
}

fn system() -> String {
    let date = channel::current(&read(channel::MIRRORLIST)).map_or("unknown".into(), |date| date.to_string());
    let running = snapshot::booted().map_or(String::new(), |id| format!(", running snapshot {id}"));
    let bundles = bundle::added().map(|bundles| bundles.into_keys().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let packages = run("pacman", &["-Q"]).unwrap_or_default();
    let ours = |line: &&str| line.split(' ').next().is_some_and(|name| name.starts_with("saphirre-") || PARTS.contains(&name));
    let packages: Vec<&str> = packages.lines().filter(ours).collect();
    format!("Saphirre {date}{running}\nBundles: {bundles}\nKernel: {}\n\n{}", read("/proc/sys/kernel/osrelease"), packages.join("\n"))
}

fn computer() -> String {
    let dmi = |name| read(&format!("/sys/class/dmi/id/{name}"));
    let info = read("/proc/cpuinfo");
    let processors: Vec<&str> = info.lines().filter_map(|line| line.strip_prefix("model name")?.split_once(": ")).map(|(_, name)| name).collect();
    // The last byte says it, after four that describe the variable.
    let secure_boot = fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").is_ok_and(|bytes| bytes.last() == Some(&1));
    let firmware = if !fs::exists("/sys/firmware/efi").unwrap_or(false) { "BIOS" } else if secure_boot { "UEFI, Secure Boot on" } else { "UEFI" };
    format!(
        "{} {} ({})\nFirmware: {firmware}, {} from {}\nProcessor: {}, {} threads\n{}",
        dmi("sys_vendor"), dmi("product_name"), dmi("board_name"), dmi("bios_version"), dmi("bios_date"),
        processors.first().unwrap_or(&"unknown"), processors.len(),
        read("/proc/meminfo").lines().next().unwrap_or_default(),
    )
}

fn displays() -> String {
    let mut found: Vec<String> = fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let file = |file| read(&format!("/sys/class/drm/{name}/{file}"));
        (file("status") == "connected").then(|| format!("{name}: {}, {}", file("modes").lines().next().unwrap_or("no modes"), file("enabled")))
    }).collect();
    found.sort();
    if found.is_empty() { "none".into() } else { found.join("\n") }
}

/// What the window manager says about itself, if this runs inside the desktop.
fn window_manager() -> Option<String> {
    let answer = run("busctl", &["--user", "--json=short", "call", "org.kde.KWin", "/KWin", "org.kde.KWin", "supportInformation"]).ok()?;
    let answer: serde_json::Value = serde_json::from_str(&answer).ok()?;
    Some(answer["data"][0].as_str()?.trim().to_string())
}

fn private_names() -> Vec<(String, &'static str)> {
    let mut names = vec![(read("/proc/sys/kernel/hostname"), "computer")];
    for line in read("/etc/passwd").lines() {
        let fields: Vec<&str> = line.split(':').collect();
        let is_person = fields.get(2).and_then(|id| id.parse::<u32>().ok()).is_some_and(|id| (1000..60000).contains(&id));
        if is_person {
            names.push((fields[0].into(), "user"));
            let full = fields.get(4).copied().unwrap_or_default().trim_end_matches(',');
            names.push((full.into(), "name"));
            names.extend(full.split_whitespace().filter(|part| part.chars().count() > 2).map(|part| (part.to_string(), "name")));
        }
    }
    let networks = run("nmcli", &["-t", "-e", "no", "-f", "TYPE,NAME", "connection", "show"]).unwrap_or_default();
    let named = networks.lines().filter_map(|line| line.split_once(':')).filter(|(kind, _)| !matches!(*kind, "loopback" | "802-3-ethernet" | "bridge" | "tun"));
    names.extend(named.map(|(_, name)| (name.to_string(), "network")));
    names
}

fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        println!("{HELP}");
        return Ok(());
    }
    let mut sections = vec![
        ("System", system()),
        ("Computer", computer()),
        ("Displays", displays()),
        ("Devices", say("lspci", &["-nnk"])),
        ("USB", say("lsusb", &[])),
        ("Disks", say("lsblk", &["-o", "NAME,SIZE,TYPE,FSTYPE,TRAN,MODEL"])),
        ("Start", format!("{}\n{}", read("/proc/cmdline"), say("systemd-analyze", &["time"]))),
        ("Services that failed", without_repeats(&say("systemctl", &["--failed", "--plain", "--no-legend", "--no-pager"]), 100)),
        ("Programs that crashed", say("coredumpctl", &["--no-pager", "--no-legend", "-r", "-n", "20", "--since", "-14d", "list"])),
        ("Warnings since the start", without_repeats(&say("journalctl", &["-b", "-p", "warning", "-n", "3000", "--no-hostname", "--no-pager", "-o", "short-monotonic"]), 300)),
        // If the computer froze or turned itself off, these are the last things it wrote.
        ("Last messages of the time before", say("journalctl", &["-b", "-1", "-n", "60", "--no-hostname", "--no-pager", "-o", "short-monotonic"])),
    ];
    if let Some(text) = window_manager() {
        sections.push(("Window manager", text));
    }
    let text: String = sections.iter().map(|(title, body)| format!("== {title}\n{}\n\n", body.trim_end())).collect();
    let text = Cleaner::new(private_names()).clean(&text);

    let path: PathBuf = std::env::home_dir().context("you have no home directory")?.join("saphirre-report.txt");
    fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    println!("Written to {}\nRead it before you give it to someone. Names, addresses and serial numbers were taken out, but something private can be left.", path.display());
    Ok(())
}
