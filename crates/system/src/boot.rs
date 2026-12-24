//! Generates Limine's menu and keeps the bootloader files on the ESP current.
use crate::{commit_on_fat, replace_on_fat, run, snapshot::Snapshot, stage};
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

pub const ESP: &str = "/boot";
const CMDLINE: &str = "etc/kernel/cmdline";
/// PARTUUID of the BIOS boot partition. Only on machines without UEFI.
const BIOS_PART: &str = "/etc/saphirre/bios-partition";
/// Present when the boot partition also holds another system's boot files.
pub const SHARED_ESP: &str = "/etc/saphirre/shared-esp";
const COLORS: &str = "/usr/share/saphirre/limine/colors.conf";
const BACKGROUND: &str = "/usr/share/saphirre/limine/background.png";
const LIMINE: &str = "/usr/share/limine";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kernel {
    pub pkgbase: String,
    pub version: String,
}

pub fn cmdline(root: &Path) -> Result<String> {
    let p = root.join(CMDLINE);
    let text = fs::read_to_string(&p).with_context(|| format!("reading {}", p.display()))?;
    Ok(text.trim().to_string())
}

/// Kernels installed in `root` that have both boot files on the ESP.
pub fn kernels(root: &Path) -> Result<Vec<Kernel>> {
    let mut found = Vec::new();
    let modules = root.join("usr/lib/modules");
    for entry in fs::read_dir(&modules).with_context(|| format!("reading {}", modules.display()))? {
        let dir = entry?.path();
        let Ok(pkgbase) = fs::read_to_string(dir.join("pkgbase")) else {
            continue;
        };
        let pkgbase = pkgbase.trim().to_string();
        let have = |f: String| Path::new(ESP).join(f).exists();
        if have(format!("vmlinuz-{pkgbase}")) && have(format!("initramfs-{pkgbase}.img")) {
            let version = dir.file_name().unwrap().to_string_lossy().into_owned();
            found.push(Kernel { pkgbase, version });
        }
    }
    // The first entry boots by default: zen, then anything else, LTS last.
    found.sort_by_key(|k| {
        let rank = match k.pkgbase.as_str() {
            "linux-zen" => 0,
            "linux-lts" => 2,
            _ => 1,
        };
        (rank, k.pkgbase.clone())
    });
    Ok(found)
}

/// Kernel command line for booting a snapshot instead of the live system.
pub fn snapshot_cmdline(cmdline: &str, id: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    for word in cmdline.split_whitespace() {
        match word.strip_prefix("rootflags=") {
            Some(flags) => {
                let flags: Vec<String> = flags
                    .split(',')
                    .map(|f| match f.strip_prefix("subvol=") {
                        Some(_) => format!("subvol=@snapshots/{id}/root"),
                        None => f.to_string(),
                    })
                    .collect();
                parts.push(format!("rootflags={}", flags.join(",")));
            }
            None => parts.push(word.to_string()),
        }
    }
    parts.push(format!("saphirre.snapshot={id}"));
    parts.join(" ")
}

fn entry(out: &mut String, depth: usize, title: &str, kernel: &str, initrd: &str, cmdline: &str) {
    let pad = "    ".repeat(depth);
    out.push_str(&format!(
        "{}{title}\n{pad}protocol: linux\n{pad}path: boot():{kernel}\n{pad}module_path: boot():{initrd}\n{pad}cmdline: {cmdline}\n\n",
        "/".repeat(depth)
    ));
}

/// Names of other systems the firmware can start, from efibootmgr's list. Firmware
/// keeps entries of systems that are long gone, so `exists` checks the partition.
pub fn other_systems(efibootmgr: &str, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found: Vec<(String, String)> = Vec::new();
    for line in efibootmgr.lines() {
        // Boot0001* Windows Boot Manager<TAB>HD(1,GPT,partuuid,0x800,0x64000)/\EFI\...
        let Some((title, target)) = line.split_once('\t') else { continue };
        let Some((number, name)) = title.split_once("* ") else { continue };
        let is_entry = number.len() == 8 && number.starts_with("Boot") && number[4..].bytes().all(|c| c.is_ascii_hexdigit());
        let Some((partuuid, file)) = target
            .strip_prefix("HD(")
            .and_then(|t| t.split_once(")/"))
            .and_then(|(hd, file)| Some((hd.split(',').nth(2)?, file.to_lowercase())))
        else {
            continue;
        };
        let ours = file.starts_with("\\efi\\saphirre\\");
        let removable = file.starts_with("\\efi\\boot\\");
        let name = name.trim();
        // The menu file is line based and uses "/" and "$" for its own purposes.
        let printable = !name.is_empty() && !name.contains(|c: char| c.is_control() || "/${}".contains(c));
        let place = format!("{partuuid} {file}");
        if is_entry && !ours && !removable && printable && exists(partuuid) && !found.iter().any(|f| f.1 == place) {
            found.push((name.to_string(), place));
        }
    }
    // Limine finds the entry by its name. When two systems share one, leave both to
    // the firmware's own menu instead of starting the wrong one.
    let count = |name: &str| found.iter().filter(|f| f.0 == name).count();
    found.iter().filter(|f| count(&f.0) == 1).map(|f| f.0.clone()).collect()
}

/// The whole menu. Pure, so it can be tested without a bootloader.
pub fn render(cmdline: &str, colors: &str, kernels: &[Kernel], snapshots: &[Snapshot], others: &[String]) -> String {
    let mut out = String::from("# Generated by saphirre-boot. Changes here are overwritten.\n");
    out.push_str("timeout: 3\nremember_last_entry: no\n");
    out.push_str(colors.trim_end());
    out.push_str("\nwallpaper: boot():/saphirre-boot.png");
    out.push_str("\n\n");
    for (i, k) in kernels.iter().enumerate() {
        let title = match (i, k.pkgbase.as_str()) {
            (0, _) => "Saphirre OS".to_string(),
            (_, "linux-lts") => "Saphirre OS (backup kernel)".to_string(),
            (_, other) => format!("Saphirre OS ({other})"),
        };
        entry(
            &mut out,
            1,
            &title,
            &format!("/vmlinuz-{}", k.pkgbase),
            &format!("/initramfs-{}.img", k.pkgbase),
            cmdline,
        );
    }
    let bootable: Vec<_> = snapshots.iter().filter(|s| !s.kernels.is_empty()).collect();
    if !bootable.is_empty() {
        out.push_str("/Snapshots\n\n");
        for s in bootable.iter().rev() {
            // One entry per snapshot is enough: the first stored kernel is the default one.
            let k = &s.kernels[0];
            entry(
                &mut out,
                2,
                &format!("{}  {}", s.created, s.reason),
                &format!("/snapshots/{}", k.vmlinuz),
                &format!("/snapshots/{}", k.initramfs),
                &snapshot_cmdline(&s.cmdline, s.id),
            );
        }
    }
    // Started by the firmware after a restart, not from here: Windows with BitLocker
    // asks for its recovery key when another boot loader starts it.
    for name in others {
        out.push_str(&format!("/{name}\n    protocol: efi_boot_entry\n    entry: {name}\n\n"));
    }
    out
}

/// Write the menu for the system in `root`, plus its snapshots.
pub fn write_menu(root: &Path, snapshots: &[Snapshot]) -> Result<()> {
    let kernels = kernels(root)?;
    if kernels.is_empty() {
        bail!("no bootable kernel found in {ESP}; leaving the boot menu unchanged");
    }
    install_menu(|colors, others| render(&cmdline(root).unwrap_or_default(), colors, &kernels, snapshots, others))
}

/// The menu while `snap` is being restored. For a moment the system and its boot
/// files don't match, so the first entry starts the snapshot itself, which is
/// complete whatever happens. The restore can simply be run again from there.
pub fn write_restore_menu(snap: &Snapshot, snapshots: &[Snapshot]) -> Result<()> {
    install_menu(|colors, others| render_restore(snap, colors, snapshots, others))
}

fn render_restore(snap: &Snapshot, colors: &str, snapshots: &[Snapshot], others: &[String]) -> String {
    let menu = render("", colors, &[], snapshots, others);
    let k = &snap.kernels[0];
    let mut first = String::new();
    entry(
        &mut first,
        1,
        &format!("Saphirre OS (snapshot {}, restore not finished)", snap.id),
        &format!("/snapshots/{}", k.vmlinuz),
        &format!("/snapshots/{}", k.initramfs),
        &snapshot_cmdline(&snap.cmdline, snap.id),
    );
    let at = menu.find("\n/").map_or(menu.len(), |i| i + 1);
    format!("{}{first}{}", &menu[..at], &menu[at..])
}

fn install_menu(render: impl Fn(&str, &[String]) -> String) -> Result<()> {
    let colors = fs::read_to_string(COLORS).unwrap_or_default();
    let firmware = if Path::new("/sys/firmware/efi").exists() { run("efibootmgr", &[]).unwrap_or_default() } else { String::new() };
    let others = other_systems(&firmware, |id| Path::new("/dev/disk/by-partuuid").join(id.to_lowercase()).exists());
    let menu = render(&colors, &others);
    let esp = Path::new(ESP);
    // Limine first looks next to its own EFI file, so this can't be confused
    // with another system's configuration.
    // It goes on to the next place when a file is missing, and these are replaced one
    // after the other, so a power cut always leaves a complete one to find.
    let places: &[&str] = if Path::new(SHARED_ESP).exists() { &["EFI/saphirre"] } else { &["EFI/saphirre", "limine", ""] };
    for dir in places {
        fs::create_dir_all(esp.join(dir))?;
        replace_on_fat(&esp.join(dir).join("limine.conf"), menu.as_bytes())?;
    }
    Ok(())
}

fn copy_if_changed(from: &Path, to: &Path) -> Result<()> {
    let new = fs::read(from).with_context(|| format!("reading {}", from.display()))?;
    if fs::read(to).ok().as_deref() == Some(&new[..]) {
        return Ok(());
    }
    fs::create_dir_all(to.parent().unwrap())?;
    replace_on_fat(to, &new)
}

/// Disk and partition number for a PARTUUID, looked up now: names like /dev/sda
/// can belong to a different disk after every start.
fn locate(partuuid: &str) -> Result<(String, String)> {
    let dev = fs::canonicalize(format!("/dev/disk/by-partuuid/{partuuid}")).context("the BIOS boot partition is missing")?;
    let name = dev.file_name().unwrap().to_string_lossy().into_owned();
    let number = fs::read_to_string(format!("/sys/class/block/{name}/partition"))?;
    let disk = run("lsblk", &["-ndo", "PKNAME", &dev.to_string_lossy()])?;
    Ok((format!("/dev/{}", disk.trim()), number.trim().to_string()))
}

/// Copy Limine and its background to the ESP when they changed.
pub fn refresh_loader() -> Result<()> {
    let esp = Path::new(ESP);
    let lim = Path::new(LIMINE);
    copy_if_changed(&lim.join("BOOTX64.EFI"), &esp.join("EFI/saphirre/limine.efi"))?;
    if !Path::new(SHARED_ESP).exists() {
        // What firmware starts when it has no saved boot entry.
        for f in ["BOOTX64.EFI", "BOOTIA32.EFI"] {
            copy_if_changed(&lim.join(f), &esp.join("EFI/BOOT").join(f))?;
        }
    }
    if Path::new(BACKGROUND).exists() {
        copy_if_changed(Path::new(BACKGROUND), &esp.join("saphirre-boot.png"))?;
    }
    if let Ok(partuuid) = fs::read_to_string(BIOS_PART) {
        let sys = esp.join("limine-bios.sys");
        let new = fs::read(lim.join("limine-bios.sys"))?;
        if fs::read(&sys).ok().as_deref() != Some(&new[..]) {
            let (disk, number) = locate(partuuid.trim())?;
            let source = run("findmnt", &["-no", "SOURCE", "--mountpoint", ESP])?;
            let esp_disk = run("lsblk", &["-ndo", "PKNAME", source.trim()])?;
            if format!("/dev/{}", esp_disk.trim()) != disk {
                bail!("the BIOS boot partition and /boot are on different disks; not touching either");
            }
            // The two parts must match, so get everything slow done first. Put in place last:
            // if installing fails, the difference makes the next run try again.
            let staged = stage(&sys, &new)?;
            run("limine", &["bios-install", &disk, &number])?;
            commit_on_fat(&staged, &sys)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::StoredKernel;

    const CMD: &str = "root=UUID=ab rw rootflags=subvol=@,compress=zstd quiet";

    fn kernel(p: &str) -> Kernel {
        Kernel { pkgbase: p.into(), version: "7.3".into() }
    }

    #[test]
    fn snapshot_cmdline_only_changes_the_subvolume() {
        assert_eq!(
            snapshot_cmdline(CMD, 7),
            "root=UUID=ab rw rootflags=subvol=@snapshots/7/root,compress=zstd quiet saphirre.snapshot=7"
        );
    }

    #[test]
    fn menu_lists_kernels_then_newest_snapshot_first() {
        let snap = |id, created: &str| Snapshot {
            id,
            created: created.into(),
            reason: "before update".into(),
            auto: true,
            cmdline: format!("{CMD} old=1"),
            kernels: vec![StoredKernel {
                pkgbase: "linux-zen".into(),
                vmlinuz: "aa".into(),
                initramfs: "bb".into(),
            }],
        };
        let menu = render(
            CMD,
            "term_palette: x\n",
            &[kernel("linux-zen"), kernel("linux-lts")],
            &[snap(1, "2026-12-01 10:00"), snap(2, "2026-12-08 10:00")],
            &[],
        );
        let restoring = render_restore(&snap(2, "2026-12-08 10:00"), "x", &[snap(2, "2026-12-08 10:00")], &["Windows".into()]);
        let first = restoring.find("\n/Saphirre OS (snapshot 2, restore not finished)").unwrap();
        assert!(first < restoring.find("\n/Snapshots").unwrap() && restoring.starts_with("# Generated"));
        assert_eq!(restoring.matches("saphirre.snapshot=2").count(), 2);
        let pos = |s: &str| menu.find(s).unwrap_or_else(|| panic!("missing {s} in\n{menu}"));
        assert!(pos("/Saphirre OS\n") < pos("/Saphirre OS (backup kernel)"));
        assert!(pos("(backup kernel)") < pos("/Snapshots"));
        assert!(pos("//2026-12-08") < pos("//2026-12-01"));
        assert!(menu.contains("path: boot():/snapshots/aa"));
        // A snapshot boots with the options it had, not today's.
        assert!(menu.contains("subvol=@snapshots/2/root,compress=zstd quiet old=1 saphirre.snapshot=2"));
    }

    #[test]
    fn snapshots_without_kernels_are_not_offered() {
        let s = Snapshot {
            id: 1,
            created: "x".into(),
            reason: "y".into(),
            auto: false,
            cmdline: String::new(),
            kernels: vec![],
        };
        assert!(!render(CMD, "", &[kernel("linux-zen")], &[s], &[]).contains("/Snapshots"));
    }

    #[test]
    fn only_other_systems_that_still_exist_are_listed() {
        let firmware = "BootCurrent: 0003\nTimeout: 2 seconds\nBootOrder: 0003,0001\n\
            Boot0001* Windows Boot Manager\tHD(1,GPT,AAAA,0x800,0x64000)/\\EFI\\Microsoft\\Boot\\bootmgfw.efi57494e\n\
            Boot0002* Old Linux\tHD(1,GPT,gone,0x800,0x64000)/\\EFI\\old\\grubx64.efi\n\
            Boot0003* Saphirre OS\tHD(1,GPT,bbbb,0x800,0x64000)/\\EFI\\saphirre\\limine.efi\n\
            Boot0004* UEFI OS\tHD(1,GPT,bbbb,0x800,0x64000)/\\EFI\\BOOT\\BOOTX64.EFI\n\
            Boot0005  Setup\tFvFile(721c8b66)\n\
            Boot0006* USB HDD\tVenMsg(bc7838d2,33e8)\n\
            Boot0007* Bad\u{1}name\tHD(1,GPT,AAAA,0x800,0x64000)/\\EFI\\x.efi\n\
            Boot0008* Fedora\tHD(1,GPT,AAAA,0x800,0x64000)/\\EFI\\fedora\\shimx64.efi\n\
            Boot0009* Fedora\tHD(1,GPT,cccc,0x800,0x64000)/\\EFI\\fedora\\shimx64.efi\n";
        let others = other_systems(firmware, |id| id != "gone");
        assert_eq!(others, ["Windows Boot Manager"]);
        let menu = render("quiet", "", &[], &[], &others);
        assert!(menu.contains("\n/Windows Boot Manager\n    protocol: efi_boot_entry\n    entry: Windows Boot Manager\n"));
    }
}
