//! Btrfs snapshots of the root subvolume, with the kernels needed to boot them.
//!
//! Rules that keep the machine bootable whenever the power goes out:
//! * Boot files of a snapshot are stored under their content hash and never change.
//! * A snapshot counts only once its info.json exists, which is written last.
//! * Restoring first saves the current system as a snapshot, then swaps the root in
//!   a single atomic step. Until the boot files match again, the menu starts the
//!   snapshot itself, which needs neither.
//! * Only one of these operations runs at a time.
use crate::{boot, run};
use anyhow::{Context, Result, bail};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub const DIR: &str = "/.snapshots";
const STORE: &str = "/boot/snapshots";
/// The current root subvolume, as findmnt shows it.
const CURRENT: &str = "/@";
/// Automatic snapshots kept. Ones made by hand stay until they are deleted.
const KEEP_AUTO: usize = 6;
/// Space to leave free on the ESP so that a kernel update always fits.
const ESP_RESERVE: u64 = 400 << 20;
/// Present after a restore, until the restart that finishes it.
const RESTORED: &str = "/run/saphirre-restored";
/// Set for pacman when a snapshot was already made for this update.
pub const DONE_ENV: &str = "SAPHIRRE_SNAPSHOT_DONE";

/// File names are content hashes, so snapshots that share a kernel share the file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredKernel {
    pub pkgbase: String,
    pub vmlinuz: String,
    pub initramfs: String,
}

impl StoredKernel {
    fn files(&self) -> [(&str, String); 2] {
        [
            (&self.vmlinuz, format!("vmlinuz-{}", self.pkgbase)),
            (&self.initramfs, format!("initramfs-{}.img", self.pkgbase)),
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: u32,
    pub created: String,
    pub reason: String,
    pub auto: bool,
    /// Kernel command line this system was using.
    pub cmdline: String,
    pub kernels: Vec<StoredKernel>,
}

fn dir(id: u32) -> PathBuf {
    Path::new(DIR).join(id.to_string())
}

fn mount_info(path: &str) -> Result<(String, String)> {
    let out = run("findmnt", &["-no", "FSTYPE,FSROOT", "--mountpoint", path])
        .with_context(|| format!("{path} is not mounted"))?;
    let mut f = out.split_whitespace();
    Ok((f.next().unwrap_or("").into(), f.next().unwrap_or("").into()))
}

/// The directories behind these mounts also exist when nothing is mounted there,
/// and working on them would save snapshots nobody can boot, or throw away the
/// kernels that real ones need.
fn check_mounts() -> Result<()> {
    if mount_info(DIR)? != ("btrfs".into(), "/@snapshots".into()) {
        bail!("{DIR} is not the snapshot storage; is it mounted?");
    }
    if mount_info(boot::ESP)?.0 != "vfat" {
        bail!("{} is not the boot partition; is it mounted?", boot::ESP);
    }
    // Another installation's disk can look just the same.
    for path in [DIR, boot::ESP] {
        let mounted = run("findmnt", &["-no", "SOURCE", "--nofsroot", "--mountpoint", path])?;
        let ours = run("findmnt", &["--fstab", "--evaluate", "-no", "SOURCE", path])?;
        if fs::canonicalize(mounted.trim())? != fs::canonicalize(ours.trim())? {
            bail!("{path} belongs to another system ({}, not {})", mounted.trim(), ours.trim());
        }
    }
    Ok(())
}

/// Held for as long as the returned file is open.
pub fn lock() -> Result<fs::File> {
    let f = fs::File::create("/run/saphirre-snapshot.lock")?;
    f.lock().context("waiting for another snapshot operation")?;
    Ok(f)
}

/// /boot is read-only in a running snapshot. Writable while this exists.
struct WritableBoot(bool);

impl WritableBoot {
    fn new() -> Result<Self> {
        let needed = booted().is_some();
        if needed {
            run("mount", &["-o", "remount,rw", boot::ESP])?;
        }
        Ok(Self(needed))
    }
}

impl Drop for WritableBoot {
    fn drop(&mut self) {
        if self.0 {
            let _ = run("mount", &["-o", "remount,ro", boot::ESP]);
        }
    }
}

/// False between a restore and the restart that finishes it: the running system
/// has been replaced, so changing packages would write boot files that belong
/// to the other one.
pub fn running_is_current() -> bool {
    !Path::new(RESTORED).exists() && mount_info("/").is_ok_and(|(_, root)| root == CURRENT)
}

/// The snapshot this system was booted from, if any.
pub fn booted() -> Option<u32> {
    fs::read_to_string("/proc/cmdline")
        .ok()?
        .split_whitespace()
        .find_map(|w| w.strip_prefix("saphirre.snapshot=")?.parse().ok())
}

/// All snapshots, oldest first. Half-made ones (no info.json) are skipped.
pub fn list() -> Result<Vec<Snapshot>> {
    let mut all = Vec::new();
    let entries = match fs::read_dir(DIR) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(all),
        Err(e) => return Err(e).with_context(|| format!("reading {DIR}")),
    };
    for e in entries {
        let info = e?.path().join("info.json");
        // Anything but "not there" must stop us: a snapshot we can't see would lose its kernels.
        match fs::read_to_string(&info) {
            Ok(text) => all.push(serde_json::from_str::<Snapshot>(&text).with_context(|| format!("reading {}", info.display()))?),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {}
            Err(e) => return Err(e).with_context(|| format!("reading {}", info.display())),
        }
    }
    all.sort_by_key(|s| s.id);
    Ok(all)
}

/// Automatic snapshots to delete so that at most `keep` remain. Oldest go first.
/// `protect` is never chosen.
pub fn expired(all: &[Snapshot], keep: usize, protect: Option<u32>) -> Vec<u32> {
    let auto: Vec<u32> = all.iter().filter(|s| s.auto).map(|s| s.id).collect();
    auto[..auto.len().saturating_sub(keep)]
        .iter()
        .copied()
        .filter(|id| Some(*id) != protect && Some(*id) != booted())
        .collect()
}

fn esp_free() -> Result<u64> {
    let s = rustix::fs::statvfs(boot::ESP).context("reading free space on /boot")?;
    Ok(s.f_bavail * s.f_frsize)
}

fn hash_name(data: &[u8]) -> String {
    Sha256::digest(data).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// Remove stored kernels that no snapshot refers to.
fn collect_garbage(all: &[Snapshot]) -> Result<()> {
    let used: HashSet<&str> = all
        .iter()
        .flat_map(|s| &s.kernels)
        .flat_map(|k| [k.vmlinuz.as_str(), k.initramfs.as_str()])
        .collect();
    if let Ok(entries) = fs::read_dir(STORE) {
        for e in entries {
            let e = e?;
            if !used.contains(e.file_name().to_string_lossy().as_ref()) {
                fs::remove_file(e.path())?;
            }
        }
    }
    Ok(())
}

fn remove_record(id: u32) -> Result<()> {
    let d = dir(id);
    let root = d.join("root");
    if root.exists() {
        run("btrfs", &["subvolume", "delete", "--commit-after", &root.to_string_lossy()])?;
    }
    // Only now, so that a failed delete can be tried again.
    fs::remove_dir_all(&d).with_context(|| format!("removing {}", d.display()))
}

pub fn delete(id: u32) -> Result<()> {
    if booted().is_some() || !running_is_current() {
        bail!("restart into the normal system first");
    }
    let _lock = lock()?;
    check_mounts()?;
    if !dir(id).join("info.json").exists() {
        bail!("there is no snapshot {id}");
    }
    remove(&[id], Path::new("/"))
}

/// Delete snapshots, for the current system in `root`. The menu goes first, so it
/// never offers something that is already gone.
fn remove(ids: &[u32], root: &Path) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut rest = list()?;
    rest.retain(|s| !ids.contains(&s.id));
    // A system without kernels can't have a menu of its own; it is about to be replaced.
    if !boot::kernels(root).unwrap_or_default().is_empty() {
        boot::write_menu(root, &rest)?;
    }
    for id in ids {
        remove_record(*id)?;
    }
    collect_garbage(&rest)
}

/// Numbered directories under /.snapshots, finished or not.
fn record_ids() -> Result<Vec<u32>> {
    Ok(fs::read_dir(DIR)
        .with_context(|| format!("reading {DIR}"))?
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect())
}

/// Save `source`, a mounted root whose kernels are the ones in /boot now. Leaves
/// `reserve` bytes free in /boot. While restoring, `protect` is the snapshot that
/// will be used, and a source too broken to boot is saved without boot files.
fn record(source: &Path, reason: &str, auto: bool, reserve: u64, protect: Option<u32>) -> Result<Snapshot> {
    // Leftovers of a snapshot that was interrupted.
    for id in record_ids()? {
        if !dir(id).join("info.json").exists() {
            remove_record(id)?;
        }
    }
    let kernels = if protect.is_some() { boot::kernels(source).unwrap_or_default() } else { boot::kernels(source)? };
    if kernels.is_empty() && protect.is_none() {
        bail!("no bootable kernel found, so a snapshot could not be started later");
    }
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut stored = Vec::new();
    for k in &kernels {
        let mut load = |name: String| -> Result<String> {
            let path = Path::new(boot::ESP).join(name);
            let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            let hash = hash_name(&data);
            files.insert(hash.clone(), data);
            Ok(hash)
        };
        stored.push(StoredKernel {
            vmlinuz: load(format!("vmlinuz-{}", k.pkgbase))?,
            initramfs: load(format!("initramfs-{}.img", k.pkgbase))?,
            pkgbase: k.pkgbase.clone(),
        });
    }
    // Make room, counting what this snapshot itself will add.
    remove(&expired(&list()?, KEEP_AUTO - 1, protect), source)?;
    loop {
        let missing: u64 = files
            .iter()
            .filter(|(hash, _)| !Path::new(STORE).join(hash).exists())
            .map(|(_, data)| data.len() as u64)
            .sum();
        if esp_free()? >= missing + reserve {
            break;
        }
        match expired(&list()?, 1, protect).first() {
            Some(&id) => remove(&[id], source)?,
            None => bail!("/boot is too full for a snapshot. Delete one you no longer need: saphirre-snapshot list"),
        }
    }

    let id = record_ids()?.into_iter().max().unwrap_or(0) + 1;
    let d = dir(id);
    fs::create_dir(&d)?;
    let make = || -> Result<Snapshot> {
        fs::create_dir_all(STORE)?;
        for (hash, data) in &files {
            let target = Path::new(STORE).join(hash);
            if fs::read(&target).ok().as_ref() != Some(data) {
                crate::write_atomic(&target, data)?;
            }
        }
        run("btrfs", &["subvolume", "snapshot", "-r", &source.to_string_lossy(), &d.join("root").to_string_lossy()])?;
        let snap = Snapshot {
            id,
            created: run("date", &["+%Y-%m-%d %H:%M"])?.trim().to_string(),
            // The boot menu is line based.
            reason: reason.replace(char::is_control, " "),
            auto,
            cmdline: if kernels.is_empty() { String::new() } else { boot::cmdline(source)? },
            kernels: stored.clone(),
        };
        run("sync", &["-f", boot::ESP])?;
        run("btrfs", &["filesystem", "sync", DIR])?;
        crate::write_atomic(&d.join("info.json"), &serde_json::to_vec_pretty(&snap)?)?;
        run("btrfs", &["filesystem", "sync", DIR])?;
        Ok(snap)
    };
    make().inspect_err(|_| {
        let _ = remove_record(id);
        let _ = list().and_then(|l| collect_garbage(&l));
    })
}

/// Save the running system and add it to the boot menu.
pub fn create(reason: &str, auto: bool) -> Result<Snapshot> {
    if booted().is_some() {
        bail!("you are running a snapshot. To keep it, use: saphirre-snapshot restore ID");
    }
    let _lock = lock()?;
    if !running_is_current() {
        bail!("a snapshot was just restored. Restart before changing anything");
    }
    check_mounts()?;
    let snap = record(Path::new("/"), reason, auto, ESP_RESERVE, None)?;
    // Straight away, not after the update: if the update breaks, this entry is the way back.
    boot::write_menu(Path::new("/"), &list()?)?;
    run("sync", &["-f", boot::ESP])?;
    Ok(snap)
}

/// Make a snapshot the system that starts from now on. What was there before is
/// saved as a snapshot of its own.
pub fn restore(id: u32) -> Result<Snapshot> {
    let _lock = lock()?;
    if Path::new(RESTORED).exists() || (booted().is_none() && !running_is_current()) {
        bail!("a snapshot was already restored. Restart first");
    }
    check_mounts()?;
    let _writable = WritableBoot::new()?;
    let snap = list()?
        .into_iter()
        .find(|s| s.id == id)
        .with_context(|| format!("there is no snapshot {id}"))?;
    if snap.kernels.is_empty() {
        bail!("snapshot {id} was saved from a broken system and can't start. Its files are in {}", dir(id).join("root").display());
    }
    for (hash, name) in snap.kernels.iter().flat_map(StoredKernel::files) {
        let data = fs::read(Path::new(STORE).join(hash)).with_context(|| format!("{name} of snapshot {id} is missing"))?;
        if hash_name(&data) != hash {
            bail!("{name} of snapshot {id} is damaged, so it can't be restored");
        }
    }
    let device = run("findmnt", &["-no", "SOURCE", "--nofsroot", "--mountpoint", DIR])?;
    let top = Path::new("/run/saphirre-restore");
    fs::create_dir_all(top)?;
    fs::set_permissions(top, fs::Permissions::from_mode(0o700))?;
    let top_s = top.to_string_lossy().into_owned();
    run("mount", &["-t", "btrfs", "-o", "subvolid=5,nosuid,nodev", device.trim(), &top_s])?;
    let result = swap_root(top, &snap);
    let _ = run("umount", &[&top_s]);
    result
}

fn swap_root(top: &Path, snap: &Snapshot) -> Result<Snapshot> {
    let current = top.join("@");
    let esp = Path::new(boot::ESP);
    // Leftovers of earlier restores. Not in use: we checked that the running system
    // is either a snapshot or the current root.
    for e in fs::read_dir(top)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.strip_prefix("@replaced-").is_some_and(|d| d.len() == 15 && d.bytes().all(|c| c.is_ascii_digit() || c == b'-')) {
            let _ = run("btrfs", &["subvolume", "delete", &e.path().to_string_lossy()]);
        }
    }
    for e in fs::read_dir(esp)?.flatten() {
        if e.file_name().to_string_lossy().ends_with(".restore") {
            fs::remove_file(e.path())?;
        }
    }
    let mut needed = 16 << 20;
    for (hash, _) in snap.kernels.iter().flat_map(StoredKernel::files) {
        needed += fs::metadata(Path::new(STORE).join(hash))?.len();
    }
    let saved = record(&current, &format!("before going back to {}", snap.id), true, needed, Some(snap.id))?;

    let stamp = run("date", &["+%Y%m%d-%H%M%S"])?;
    let staged = top.join(format!("@replaced-{}", stamp.trim()));
    let source = top.join(format!("@snapshots/{}/root", snap.id));
    run("btrfs", &["subvolume", "snapshot", &source.to_string_lossy(), &staged.to_string_lossy()])?;
    // Snapshots are taken while pacman holds its lock.
    let _ = fs::remove_file(staged.join("var/lib/pacman/db.lck"));

    let mut renames = Vec::new();
    for (hash, name) in snap.kernels.iter().flat_map(StoredKernel::files) {
        let ready = esp.join(format!("{name}.restore"));
        fs::copy(Path::new(STORE).join(hash), &ready).with_context(|| format!("copying {name}"))?;
        renames.push((ready, esp.join(name)));
    }
    run("sync", &["-f", boot::ESP])?;
    run("btrfs", &["filesystem", "sync", &top.to_string_lossy()])?;

    boot::write_restore_menu(snap, &list()?)?;
    run("sync", &["-f", boot::ESP])?;

    // The switch itself: "@" and the staged copy trade places in one step.
    renameat_with(CWD, &staged, CWD, &current, RenameFlags::EXCHANGE).context("switching to the snapshot")?;
    fs::write(RESTORED, "")?;
    run("btrfs", &["filesystem", "sync", &top.to_string_lossy()])?;
    for (ready, name) in renames {
        fs::rename(ready, name)?;
    }
    // Only a complete set may get back into the normal menu.
    run("sync", &["-f", boot::ESP])?;
    boot::write_menu(&current, &list()?)?;
    run("sync", &["-f", boot::ESP])?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: u32, auto: bool) -> Snapshot {
        Snapshot { id, created: String::new(), reason: String::new(), auto, cmdline: String::new(), kernels: vec![] }
    }

    #[test]
    fn only_old_automatic_snapshots_expire() {
        let all = [s(1, true), s(2, false), s(3, true), s(4, true)];
        assert_eq!(expired(&all, 2, None), vec![1]);
        assert_eq!(expired(&all, 0, None), vec![1, 3, 4]);
        assert!(expired(&all, 9, None).is_empty());
    }

    #[test]
    fn a_snapshot_being_restored_is_never_deleted() {
        let all = [s(1, true), s(2, true), s(3, true)];
        assert_eq!(expired(&all, 1, Some(1)), vec![2]);
    }

    #[test]
    fn the_atomic_swap_really_swaps() {
        let t = std::env::temp_dir().join(format!("saphirre-swap-{}", std::process::id()));
        fs::create_dir_all(t.join("a")).unwrap();
        fs::create_dir_all(t.join("b")).unwrap();
        fs::write(t.join("a/x"), "a").unwrap();
        renameat_with(CWD, t.join("a"), CWD, t.join("b"), RenameFlags::EXCHANGE).unwrap();
        assert!(t.join("b/x").exists() && !t.join("a/x").exists());
        fs::remove_dir_all(t).unwrap();
    }
}
