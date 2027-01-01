//! Carries out an install. Every step reports what it does; a failure stops the
//! install and unmounts everything.
use crate::config::{Config, Mode};
use crate::disk::{self, NewIds};
use anyhow::{Context, Result, bail};
use saphirre_system::{channel, run};
use serde::Serialize;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const TARGET: &str = "/run/saphirre-target";
const CORE: &str = "/run/saphirre/iso/saphirre/core.sfs";
const CRYPT: &str = "saphirre-root";
const SUBVOLUMES: &[(&str, &str)] = &[
    ("@", ""),
    ("@home", "home"),
    ("@snapshots", ".snapshots"),
    ("@log", "var/log"),
    ("@pkg", "var/cache/pacman/pkg"),
];

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event<'a> {
    Step { index: usize, total: usize, title: &'a str },
    /// Progress of the current step, 0 to 1.
    Progress { value: f64 },
    Warning { text: &'a str },
    Done,
    Error { text: &'a str },
}

pub fn emit(e: Event) {
    let line = serde_json::to_string(&e).expect("events always serialize");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Run a command with something on stdin. Used for passwords, which must not
/// appear in the process list.
fn run_with_input(cmd: &str, args: &[&str], input: &str) -> Result<()> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not start {cmd}"))?;
    child.stdin.take().unwrap().write_all(input.as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("{cmd} failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

fn chroot(args: &[&str]) -> Result<String> {
    let mut full = vec![TARGET];
    full.extend(args);
    run("arch-chroot", &full)
}

fn target(path: &str) -> PathBuf {
    Path::new(TARGET).join(path)
}

fn write(path: &str, text: &str) -> Result<()> {
    let p = target(path);
    fs::create_dir_all(p.parent().unwrap())?;
    fs::write(&p, text).with_context(|| format!("writing {}", p.display()))
}

fn new_uuid() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/uuid")?.trim().to_string())
}

fn by_partuuid(id: &str) -> Result<String> {
    run("udevadm", &["settle", "--timeout=20"])?;
    let link = format!("/dev/disk/by-partuuid/{id}");
    let dev = fs::canonicalize(&link).with_context(|| format!("the new partition {id} did not appear"))?;
    Ok(dev.to_string_lossy().into_owned())
}

pub fn is_uefi() -> bool {
    Path::new("/sys/firmware/efi/efivars").exists()
}

struct Devices {
    root: String,
    esp: String,
    /// PARTUUID of the partition for the BIOS loader. Only when we created one.
    bios: Option<String>,
}

fn find_disk(c: &Config) -> Result<disk::Disk> {
    let d = disk::list()?
        .into_iter()
        .find(|d| d.path == c.disk)
        .with_context(|| format!("{} is no longer connected", c.disk))?;
    if d.id != c.disk_id {
        bail!("{} is not the disk you picked any more. Nothing was changed; go back and pick it again.", c.disk);
    }
    if !d.blocked.is_empty() {
        bail!("{}: {}", c.disk, d.blocked);
    }
    Ok(d)
}

fn partition(c: &Config, d: &disk::Disk) -> Result<Devices> {
    // Without UEFI there is one place on the disk for a boot loader, and the other
    // system is using it.
    if c.mode != Mode::Erase && !is_uefi() {
        bail!("Keeping another system on this disk needs a computer that starts in UEFI mode.");
    }
    if c.mode == Mode::Manual {
        let m = c.manual.as_ref().unwrap();
        let size = |p: &str| d.partitions.iter().find(|x| x.path == p).map_or(0, |x| x.size);
        if size(&m.root) < disk::MIN_SPACE {
            bail!("{} is too small; Saphirre needs 30 GB", m.root);
        }
        let part = |p: &str| {
            d.partitions
                .iter()
                .find(|x| x.path == p)
                .with_context(|| format!("{p} is not a partition of {}", c.disk))
        };
        part(&m.root)?;
        if part(&m.esp)?.fstype != "vfat" {
            bail!("{} is not a FAT32 boot partition", m.esp);
        }
        if part(&m.esp)?.size < 900 * disk::MIB {
            bail!("{} is too small to be the boot partition; it needs at least 1 GB", m.esp);
        }
        check_shared_esp(&m.esp)?;
        same_disk(d)?;
        return Ok(Devices { root: m.root.clone(), esp: m.esp.clone(), bios: None });
    }
    let ids = NewIds { bios: new_uuid()?, esp: new_uuid()?, root: new_uuid()? };
    same_disk(d)?;
    if c.mode == Mode::Erase {
        for p in &d.partitions {
            run("wipefs", &["-a", &p.path])?;
        }
        // -f only gets past the partition table itself; the disk was checked for use above.
        run("wipefs", &["-a", "-f", &c.disk])?;
        run_with_input("sfdisk", &["--wipe", "always", "--wipe-partitions", "always", &c.disk], &disk::erase_script(&ids))?;
    } else {
        let name = c.disk.trim_start_matches("/dev/");
        let sector: u64 = fs::read_to_string(format!("/sys/class/block/{name}/queue/logical_block_size"))?.trim().parse()?;
        let script = disk::alongside_script(d, &ids, sector)?;
        // Keep a copy of the old table; it can be put back with sfdisk.
        fs::write("/run/saphirre-old-table.txt", run("sfdisk", &["--dump", &c.disk])?)?;
        run_with_input("sfdisk", &["--append", "--wipe-partitions", "always", &c.disk], &script)?;
    }
    Ok(Devices {
        root: by_partuuid(&ids.root)?,
        esp: by_partuuid(&ids.esp)?,
        bios: by_partuuid(&ids.bios).map(|_| Some(ids.bios))?,
    })
}

/// Looking at all disks takes a moment. Make sure this one wasn't swapped since.
fn same_disk(d: &disk::Disk) -> Result<()> {
    if disk::diskseq(&d.path) != d.seq {
        bail!("{} was disconnected. Nothing was changed; go back and pick a disk again.", d.path);
    }
    Ok(())
}

/// A boot partition that another system uses must have room, and must not hold
/// files that ours would replace. Checked before anything is formatted.
fn check_shared_esp(esp: &str) -> Result<()> {
    let at = "/run/saphirre-esp-check";
    fs::create_dir_all(at)?;
    run("mount", &["-t", "vfat", "-o", "ro", esp, at])?;
    let clash = ["vmlinuz-linux-zen", "vmlinuz-linux-lts", "initramfs-linux-zen.img", "initramfs-linux-lts.img", "amd-ucode.img", "intel-ucode.img", "saphirre-boot.png", "saphirre-boot.new", "saphirre-boot.old", "snapshots", "EFI/saphirre"]
        .into_iter()
        .find(|f| Path::new(at).join(f).exists());
    let free = run("df", &["--output=avail", "-B1", at]);
    run("umount", &[at])?;
    if let Some(f) = clash {
        bail!("{esp} already has a file called {f} from another Linux system. Use a different boot partition.");
    }
    let free: u64 = free?.lines().nth(1).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
    if free < 800 * disk::MIB {
        bail!("{esp} needs at least 800 MB of free space");
    }
    Ok(())
}

/// Unpack the core system, turning unsquashfs's percentages into progress.
fn unpack() -> Result<()> {
    let mut child = Command::new("unsquashfs")
        .args(["-f", "-percentage", "-d", TARGET, CORE])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start unsquashfs")?;
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let (mut buf, mut num, mut last) = ([0u8; 256], String::new(), 101);
    loop {
        let n = out.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b.is_ascii_digit() {
                num.push(b as char);
            } else {
                if let Ok(p) = num.parse::<u32>()
                    && p <= 100
                    && p != last
                {
                    last = p;
                    emit(Event::Progress { value: p as f64 / 100.0 });
                }
                num.clear();
            }
        }
    }
    if !child.wait()?.success() {
        bail!("unpacking the system failed: {}", errors.join().unwrap_or_default().trim());
    }
    Ok(())
}

/// Console keymap for a graphical layout, from systemd's own table.
pub fn console_keymap(table: &str, layout: &str, variant: &str) -> String {
    let rows: Vec<Vec<&str>> = table
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|f| f.len() >= 4)
        .collect();
    let var = if variant.is_empty() { "-" } else { variant };
    rows.iter()
        .find(|f| f[1] == layout && f[3] == var)
        .or_else(|| rows.iter().find(|f| f[1].split(',').next() == Some(layout)))
        .map(|f| f[0].to_string())
        .unwrap_or_else(|| "us".into())
}

/// The country whose rules for Wi-Fi count here, from the table of time zones. Many zones are for several countries. Then
/// the language decides, and if that is from elsewhere, nothing does: the rules of another country can break the law.
pub fn wifi_country<'a>(zones: &'a str, zone: &str, locale: &str) -> Option<&'a str> {
    let row = zones.lines().filter(|l| !l.starts_with('#')).find(|l| l.split('\t').nth(2) == Some(zone))?;
    let countries: Vec<&str> = row.split('\t').next()?.split(',').collect();
    let spoken = locale.split(['.', '@']).next()?.split('_').nth(1);
    countries.iter().find(|c| countries.len() == 1 || Some(**c) == spoken).copied()
}

/// Arch's list of countries for Wi-Fi with this one switched on, or nothing if it isn't there.
pub fn wifi_rules(list: &str, country: &str) -> Option<String> {
    let line = format!("WIRELESS_REGDOM=\"{country}\"");
    let off = format!("#{line}");
    list.lines().any(|l| l == off).then(|| list.lines().map(|l| if l == off { &*line } else { l }).map(|l| format!("{l}\n")).collect())
}

pub fn cmdline(root_uuid: &str, luks_uuid: Option<&str>, extra: &str) -> String {
    let root = match luks_uuid {
        Some(l) => format!("cryptdevice=UUID={l}:{CRYPT}:allow-discards root=/dev/mapper/{CRYPT}"),
        None => format!("root=UUID={root_uuid}"),
    };
    format!("{root} rw rootflags=subvol=@ quiet splash {extra}").trim_end().to_string()
}

pub fn fstab(root_uuid: &str, esp_uuid: &str) -> String {
    let mut out = String::from("# Made by the Saphirre installer\n");
    for (sub, path) in SUBVOLUMES {
        // Old copies of sudo and friends live in snapshots; nobody should be able to run them.
        let extra = if *sub == "@snapshots" { ",nosuid,nodev,noexec" } else { "" };
        out.push_str(&format!("UUID={root_uuid} /{path} btrfs rw,noatime,compress=zstd:1,subvol={sub}{extra} 0 0\n"));
    }
    out.push_str(&format!("UUID={esp_uuid} /boot vfat rw,noatime,fmask=0077,dmask=0077 0 2\n"));
    out
}

fn uuid_of(dev: &str) -> Result<String> {
    let u = run("blkid", &["-c", "/dev/null", "-s", "UUID", "-o", "value", dev])?;
    let u = u.trim();
    if u.is_empty() {
        bail!("{dev} has no UUID");
    }
    Ok(u.to_string())
}

struct State {
    dev: Devices,
    /// Where the btrfs filesystem is: the partition, or the opened LUKS volume.
    fs: String,
}

fn format_and_mount(c: &Config, dev: Devices, opened: &mut bool) -> Result<State> {
    let fs_dev = match &c.encryption {
        Some(pass) => {
            run_with_input("cryptsetup", &["luksFormat", "--batch-mode", "--type", "luks2", "--key-file", "-", &dev.root], pass)?;
            run_with_input("cryptsetup", &["open", "--key-file", "-", "--allow-discards", &dev.root, CRYPT], pass)?;
            *opened = true;
            format!("/dev/mapper/{CRYPT}")
        }
        None => dev.root.clone(),
    };
    run("mkfs.btrfs", &["-f", "-q", "-L", "Saphirre", &fs_dev])?;
    if c.mode != Mode::Manual {
        run("mkfs.fat", &["-F", "32", "-n", "SAPHBOOT", &dev.esp])?;
    }
    fs::create_dir_all(TARGET)?;
    // Always with the type: right after formatting, mount can fail to recognise it by itself.
    run("mount", &["-t", "btrfs", &fs_dev, TARGET])?;
    for (sub, _) in SUBVOLUMES {
        run("btrfs", &["subvolume", "create", &target(sub).to_string_lossy()])?;
    }
    run("umount", &[TARGET])?;
    for (sub, path) in SUBVOLUMES {
        let at = target(path);
        fs::create_dir_all(&at)?;
        run("mount", &["-t", "btrfs", "-o", &format!("noatime,compress=zstd:1,subvol={sub}"), &fs_dev, &at.to_string_lossy()])?;
    }
    fs::set_permissions(target(".snapshots"), fs::Permissions::from_mode(0o700))?;
    fs::create_dir_all(target("boot"))?;
    run("mount", &["-t", "vfat", "-o", "fmask=0077,dmask=0077", &dev.esp, &target("boot").to_string_lossy()])?;
    Ok(State { dev, fs: fs_dev })
}

fn configure(c: &Config, st: &State) -> Result<()> {
    let root_uuid = uuid_of(&st.fs)?;
    let luks = c.encryption.as_ref().map(|_| uuid_of(&st.dev.root)).transpose()?;
    write("etc/fstab", &fstab(&root_uuid, &uuid_of(&st.dev.esp)?))?;
    write("etc/kernel/cmdline", &format!("{}\n", cmdline(&root_uuid, luks.as_deref(), &c.extra_cmdline)))?;

    // English stays available: some programs misbehave without it.
    let mut locales = vec!["en_US.UTF-8 UTF-8".to_string()];
    if c.locale != "en_US.UTF-8" {
        locales.push(format!("{} UTF-8", c.locale));
    }
    write("etc/locale.gen", &format!("{}\n", locales.join("\n")))?;
    write("etc/locale.conf", &format!("LANG={}\n", c.locale))?;
    chroot(&["locale-gen"])?;

    let table = fs::read_to_string("/usr/share/systemd/kbd-model-map").unwrap_or_default();
    let keymap = console_keymap(&table, &c.layout, &c.variant);
    write("etc/vconsole.conf", &format!("KEYMAP={keymap}\nXKBLAYOUT={}\nXKBVARIANT={}\n", c.layout, c.variant))?;
    write("etc/xdg/kxkbrc", &format!("[Layout]\nLayoutList={}\nVariantList={}\nUse=true\n", c.layout, c.variant))?;

    let zone = format!("usr/share/zoneinfo/{}", c.timezone);
    if c.timezone.contains("..") || !target(&zone).is_file() {
        bail!("Unknown time zone {}", c.timezone);
    }
    let link = target("etc/localtime");
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(format!("../{zone}"), &link)?;
    // Without it, many cards use only what is allowed everywhere, and are slow or miss networks.
    const WIFI: &str = "etc/conf.d/wireless-regdom";
    let [zones, rules] = ["usr/share/zoneinfo/zone1970.tab", WIFI].map(|f| fs::read_to_string(target(f)).unwrap_or_default());
    if let Some(rules) = wifi_country(&zones, &c.timezone, &c.locale).and_then(|country| wifi_rules(&rules, country)) {
        write(WIFI, &rules)?;
    }
    write("etc/hostname", &format!("{}\n", c.hostname))?;
    write("etc/hosts", &format!("127.0.0.1 localhost\n::1 localhost\n127.0.1.1 {}\n", c.hostname))?;
    if let Ok(list) = fs::read_to_string(target("etc/pacman.d/saphirre-mirrorlist")) {
        channel::current(&list).context("the image has no snapshot date")?;
    }

    chroot(&["useradd", "-m", "-G", "wheel", "-c", &c.full_name, "-s", "/bin/bash", &c.username])?;
    run_with_input("arch-chroot", &[TARGET, "chpasswd"], &format!("{}:{}\n", c.username, c.password))?;
    chroot(&["passwd", "-l", "root"])?;
    write("etc/sudoers.d/10-wheel", "%wheel ALL=(ALL:ALL) ALL\n")?;
    fs::set_permissions(target("etc/sudoers.d/10-wheel"), fs::Permissions::from_mode(0o440))?;
    if c.autologin {
        write("etc/plasmalogin.conf", &format!("[Autologin]\nUser={}\nSession=plasma\n", c.username))?;
    }
    Ok(())
}

fn install_boot(c: &Config, st: &State) -> Result<()> {
    // The same script pacman runs after a kernel update, so the first boot
    // image is made exactly like all later ones.
    let mut input = String::new();
    for e in fs::read_dir(target("usr/lib/modules"))? {
        let e = e?;
        if e.path().join("pkgbase").exists() {
            input.push_str(&format!("usr/lib/modules/{}/vmlinuz\n", e.file_name().to_string_lossy()));
        }
    }
    run_with_input("arch-chroot", &[TARGET, "/usr/share/libalpm/scripts/mkinitcpio", "install"], &input)?;

    if !is_uefi() {
        let bios = st.dev.bios.as_ref().context("no BIOS boot partition")?;
        write("etc/saphirre/bios-partition", &format!("{bios}\n"))?;
    }
    if c.mode == Mode::Manual {
        write("etc/saphirre/shared-esp", "")?;
    }
    chroot(&["saphirre-boot", "--force"])?;
    if is_uefi() {
        let name = st.dev.esp.trim_start_matches("/dev/");
        let number = fs::read_to_string(format!("/sys/class/block/{name}/partition"))?;
        let made = run("efibootmgr", &["--create", "--disk", &c.disk, "--part", number.trim(), "--label", "Saphirre OS", "--loader", "\\EFI\\saphirre\\limine.efi"]);
        if let Err(e) = made {
            // Some firmware refuses new entries. EFI/BOOT/BOOTX64.EFI still works, except on
            // a shared boot partition, where that file belongs to the other system.
            let hint = if c.mode == Mode::Manual {
                "Before restarting, add an entry for \\EFI\\saphirre\\limine.efi in your firmware settings, or Saphirre won't start."
            } else {
                "The standard boot file is in place, so the disk should still start."
            };
            emit(Event::Warning { text: &format!("The firmware did not save a boot entry ({e:#}). {hint}") });
        }
    }
    Ok(())
}

fn install_bundles(c: &Config) -> Result<()> {
    let mut args = vec!["saphirre-bundle", "add", "--noconfirm", "--hardware"];
    args.extend(c.bundles.iter().map(String::as_str));
    if let Err(e) = chroot(&args) {
        // The system works without them, so don't throw away a good install.
        eprintln!("{e:#}");
        emit(Event::Warning {
            text: &format!(
                "The extra software could not be downloaded. After you restart, connect to the internet and run: sudo saphirre-bundle add --hardware {}",
                c.bundles.join(" ")
            ),
        });
    }
    Ok(())
}

fn finish() -> Result<()> {
    write("etc/saphirre/installed", "")?;
    run("sync", &[])?;
    Ok(())
}

fn cleanup(opened: bool) {
    let _ = run("umount", &["-R", TARGET]);
    if opened {
        let _ = run("cryptsetup", &["close", CRYPT]);
    }
}

pub fn install(c: &Config) -> Result<()> {
    c.check()?;
    if !Path::new(CORE).exists() {
        bail!("The installer only works from the Saphirre live system.");
    }
    if Path::new(TARGET).join("etc").exists() {
        bail!("Another install seems to be running.");
    }
    if c.encryption.is_some() && Path::new("/dev/mapper").join(CRYPT).exists() {
        bail!("An encrypted Saphirre disk is already open. Close it first: cryptsetup close {CRYPT}");
    }
    // Names are checked against this list; without it a clash would go unnoticed.
    fs::metadata("/run/saphirre/core/etc/passwd").context("the live system is incomplete")?;
    let disk = find_disk(c)?;
    let mut opened = false;
    let titles = [
        "Preparing the disk",
        "Copying Saphirre",
        "Setting up your account",
        "Preparing encryption keys for updates",
        "Making it bootable",
        "Installing extra software",
        "Finishing up",
    ];
    let step = |i: usize| emit(Event::Step { index: i + 1, total: titles.len(), title: titles[i] });
    let result = (|| {
        step(0);
        let st = format_and_mount(c, partition(c, &disk)?, &mut opened)?;
        step(1);
        unpack()?;
        step(2);
        configure(c, &st)?;
        step(3);
        chroot(&["pacman-key", "--init"])?;
        chroot(&["pacman-key", "--populate"])?;
        step(4);
        install_boot(c, &st)?;
        step(5);
        install_bundles(c)?;
        step(6);
        finish()
    })();
    cleanup(opened);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymaps() {
        let t = "# comment\nde  de pc105 -  terminate:ctrl_alt_bksp\nde-latin1-nodeadkeys de pc105 nodeadkeys x\nus us pc105+inet - x\nru ru,us pc105 -,- x\n";
        assert_eq!(console_keymap(t, "de", ""), "de");
        assert_eq!(console_keymap(t, "de", "nodeadkeys"), "de-latin1-nodeadkeys");
        assert_eq!(console_keymap(t, "ru", ""), "ru");
        assert_eq!(console_keymap(t, "xx", ""), "us");
    }

    #[test]
    fn wifi_rules_only_of_a_country_that_is_certain() {
        let zones = "# comment\nUS\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\nDE,DK,NO,SE,SJ\t+5230+01322\tEurope/Berlin\tmost of Germany\nSG,AQ,MY\t+0117+10351\tAsia/Singapore\n";
        for (zone, locale, country) in [
            ("America/New_York", "de_DE.UTF-8", Some("US")),
            ("Europe/Berlin", "de_DE.UTF-8", Some("DE")),
            ("Europe/Berlin", "da_DK.UTF-8", Some("DK")),
            ("Europe/Berlin", "en_US.UTF-8", None),
            ("Europe/Berlin", "C.UTF-8", None),
            ("Asia/Singapore", "ms_MY", Some("MY")),
            ("UTC", "en_US.UTF-8", None),
        ] {
            assert_eq!(wifi_country(zones, zone, locale), country, "{zone} {locale}");
        }
        let list = "# Countries\n#WIRELESS_REGDOM=\"DE\"\n#WIRELESS_REGDOM=\"DK\"\n";
        assert_eq!(wifi_rules(list, "DK").as_deref(), Some("# Countries\n#WIRELESS_REGDOM=\"DE\"\nWIRELESS_REGDOM=\"DK\"\n"));
        assert_eq!(wifi_rules(list, "AQ"), None);
        assert_eq!(wifi_rules("", "DE"), None);
    }

    #[test]
    fn command_lines() {
        assert_eq!(cmdline("A", None, ""), "root=UUID=A rw rootflags=subvol=@ quiet splash");
        assert_eq!(
            cmdline("A", Some("L"), "console=ttyS0"),
            "cryptdevice=UUID=L:saphirre-root:allow-discards root=/dev/mapper/saphirre-root rw rootflags=subvol=@ quiet splash console=ttyS0"
        );
    }

    #[test]
    fn fstab_has_every_subvolume_and_boot() {
        let f = fstab("A", "B-C");
        assert_eq!(f.lines().count(), 1 + SUBVOLUMES.len() + 1);
        assert!(f.contains("UUID=A / btrfs"));
        assert!(f.contains("UUID=B-C /boot vfat"));
    }
}
