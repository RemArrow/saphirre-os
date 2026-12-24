//! Btrfs snapshots of the root subvolume, with the kernels needed to boot them.
use crate::{boot, run};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const DIR: &str = "/.snapshots";
const STORE: &str = "/boot/snapshots";
/// Automatic snapshots kept. Ones made by hand stay until they are deleted.
const KEEP_AUTO: usize = 6;
/// Space to leave free on the ESP so that a kernel update always fits.
const ESP_RESERVE: u64 = 400 << 20;

/// File names are content hashes, so snapshots that share a kernel share the file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredKernel {
    pub pkgbase: String,
    pub vmlinuz: String,
    pub initramfs: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: u32,
    pub created: String,
    pub reason: String,
    pub auto: bool,
    pub kernels: Vec<StoredKernel>,
}

fn dir(id: u32) -> PathBuf {
    Path::new(DIR).join(id.to_string())
}

/// All snapshots, oldest first. Half-made ones (no info.json) are skipped.
pub fn list() -> Result<Vec<Snapshot>> {
    let mut all = Vec::new();
    let Ok(entries) = fs::read_dir(DIR) else {
        return Ok(all);
    };
    for e in entries {
        if let Ok(text) = fs::read_to_string(e?.path().join("info.json")) {
            all.push(serde_json::from_str::<Snapshot>(&text).context("reading snapshot info")?);
        }
    }
    all.sort_by_key(|s| s.id);
    Ok(all)
}

fn esp_free() -> Result<u64> {
    let out = run("df", &["--output=avail", "-B1", boot::ESP])?;
    out.lines()
        .nth(1)
        .and_then(|l| l.trim().parse().ok())
        .context("could not read free space on /boot")
}

fn store(file: &Path) -> Result<String> {
    let data = fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let hash = Sha256::digest(&data);
    let name: String = hash.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let target = Path::new(STORE).join(&name);
    if !target.exists() {
        fs::create_dir_all(STORE)?;
        crate::write_atomic(&target, &data)?;
    }
    Ok(name)
}

/// Automatic snapshots to delete so that at most `keep` remain. Oldest go first.
pub fn expired(all: &[Snapshot], keep: usize) -> Vec<u32> {
    let auto: Vec<u32> = all.iter().filter(|s| s.auto).map(|s| s.id).collect();
    auto[..auto.len().saturating_sub(keep)].to_vec()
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

pub fn delete(id: u32) -> Result<()> {
    let d = dir(id);
    if !d.join("info.json").exists() {
        bail!("there is no snapshot {id}");
    }
    if booted() == Some(id) {
        bail!("snapshot {id} is running right now");
    }
    fs::remove_file(d.join("info.json"))?;
    run("btrfs", &["subvolume", "delete", &d.join("root").to_string_lossy()])?;
    fs::remove_dir_all(&d)?;
    collect_garbage(&list()?)
}

/// The snapshot this system was booted from, if any.
pub fn booted() -> Option<u32> {
    fs::read_to_string("/proc/cmdline")
        .ok()?
        .split_whitespace()
        .find_map(|w| w.strip_prefix("saphirre.snapshot=")?.parse().ok())
}

pub fn create(reason: &str, auto: bool) -> Result<Snapshot> {
    if booted().is_some() {
        bail!("this is a snapshot already; restore it first to make changes that last");
    }
    // Make room first, but never delete the newest automatic snapshot for space.
    for id in expired(&list()?, KEEP_AUTO - 1) {
        delete(id)?;
    }
    while esp_free()? < ESP_RESERVE {
        match expired(&list()?, 1).first() {
            Some(&id) => delete(id)?,
            None => bail!("not enough free space on /boot for a snapshot"),
        }
    }
    let used = fs::read_dir(DIR).with_context(|| format!("reading {DIR}"))?;
    let id = used
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let d = dir(id);
    fs::create_dir(&d)?;
    run("btrfs", &["subvolume", "snapshot", "-r", "/", &d.join("root").to_string_lossy()])?;
    let mut kernels = Vec::new();
    for k in boot::kernels()? {
        let esp = Path::new(boot::ESP);
        kernels.push(StoredKernel {
            vmlinuz: store(&esp.join(format!("vmlinuz-{}", k.pkgbase)))?,
            initramfs: store(&esp.join(format!("initramfs-{}.img", k.pkgbase)))?,
            pkgbase: k.pkgbase,
        });
    }
    let snap = Snapshot {
        id,
        created: run("date", &["+%Y-%m-%d %H:%M"])?.trim().to_string(),
        // The boot menu is line based.
        reason: reason.replace(['\n', '\r'], " "),
        auto,
        kernels,
    };
    crate::write_atomic(&d.join("info.json"), &serde_json::to_vec_pretty(&snap)?)?;
    Ok(snap)
}

/// Make a snapshot the running system from the next boot on. The current root is
/// kept as @before-restore-ID, so nothing is lost.
pub fn restore(id: u32) -> Result<String> {
    let snap = list()?
        .into_iter()
        .find(|s| s.id == id)
        .with_context(|| format!("there is no snapshot {id}"))?;
    let device = run("findmnt", &["-no", "SOURCE", "--nofsroot", DIR])?;
    let top = Path::new("/run/saphirre-restore");
    fs::create_dir_all(top)?;
    let top_s = top.to_string_lossy();
    run("mount", &["-o", "subvolid=5", device.trim(), &top_s])?;
    let result = (|| {
        let stamp = run("date", &["+%Y%m%d-%H%M%S"])?;
        let old = format!("@before-restore-{}", stamp.trim());
        // Prepare the new root completely before touching the current one.
        let fresh = top.join("@new");
        if fresh.exists() {
            run("btrfs", &["subvolume", "delete", &fresh.to_string_lossy()])?;
        }
        let from = top.join(format!("@snapshots/{id}/root"));
        run("btrfs", &["subvolume", "snapshot", &from.to_string_lossy(), &fresh.to_string_lossy()])?;
        for k in &snap.kernels {
            let esp = Path::new(boot::ESP);
            for (stored, name) in [
                (&k.vmlinuz, format!("vmlinuz-{}", k.pkgbase)),
                (&k.initramfs, format!("initramfs-{}.img", k.pkgbase)),
            ] {
                let data = fs::read(Path::new(STORE).join(stored))?;
                crate::write_atomic(&esp.join(name), &data)?;
            }
        }
        fs::rename(top.join("@"), top.join(&old))?;
        fs::rename(&fresh, top.join("@"))?;
        run("btrfs", &["filesystem", "sync", &top_s])?;
        Ok(old)
    })();
    run("umount", &[&top_s])?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: u32, auto: bool) -> Snapshot {
        Snapshot { id, created: String::new(), reason: String::new(), auto, kernels: vec![] }
    }

    #[test]
    fn only_old_automatic_snapshots_expire() {
        let all = [s(1, true), s(2, false), s(3, true), s(4, true)];
        assert_eq!(expired(&all, 2), vec![1]);
        assert_eq!(expired(&all, 0), vec![1, 3, 4]);
        assert!(expired(&all, 9).is_empty());
    }
}
