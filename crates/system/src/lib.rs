//! Shared code for Saphirre's system tools.
pub mod boot;
pub mod bundle;
pub mod channel;
pub mod packages;
pub mod report;
pub mod snapshot;

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Written by the installer as its last step. Without it the pacman hooks do
/// nothing, so building an image or installing into a chroot never tries to
/// take snapshots.
pub const INSTALLED_MARKER: &str = "/etc/saphirre/installed";

pub fn is_installed() -> bool {
    Path::new(INSTALLED_MARKER).exists()
}

/// Run a command and return its stdout. Fails with the command's stderr.
pub fn run(cmd: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .output()
        .with_context(|| format!("could not start {cmd}"))?;
    if !out.status.success() {
        bail!(
            "{cmd} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn require_root() -> Result<()> {
    if run("id", &["-u"])?.trim() != "0" {
        bail!("this needs root; run it with sudo");
    }
    Ok(())
}

/// Replace a file so that a crash leaves either the old or the new version.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    commit(&stage(path, data)?, path)
}

/// Write the new version of a file next to it, safely on disk.
pub fn stage(path: &Path, data: &[u8]) -> Result<PathBuf> {
    use std::io::Write;
    let tmp = path.with_extension("new");
    let mut f = std::fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(tmp)
}

/// Replace a file on the FAT boot partition. Renaming over an existing file is not
/// safe there: after a power cut the old name can point at space that was already
/// given away. So the old file is moved aside first and only deleted next time.
/// At every moment the name holds the old version, the new one, or nothing.
pub fn replace_on_fat(path: &Path, data: &[u8]) -> Result<()> {
    commit_on_fat(&stage(path, data)?, path)
}

pub fn commit_on_fat(tmp: &Path, path: &Path) -> Result<()> {
    let old = path.with_extension("old");
    if old.exists() {
        std::fs::remove_file(&old)?;
    }
    sync_dir(path)?;
    if path.exists() {
        commit(path, &old)?;
    }
    commit(tmp, path)
}

fn sync_dir(path: &Path) -> Result<()> {
    let dir = path.parent().context("a file needs a folder")?;
    std::fs::File::open(dir)?.sync_all().with_context(|| format!("saving {}", dir.display()))
}

/// Put a staged file in place. Survives a power cut once this returns.
pub fn commit(tmp: &Path, path: &Path) -> Result<()> {
    std::fs::rename(tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    // FAT keeps a file's size in the folder, and the renamed entry starts out with size
    // zero. Saving the file fills it in, so that has to come before saving the folder.
    std::fs::File::open(path)?.sync_all()?;
    sync_dir(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_keeps_the_previous_version_aside() {
        let d = std::env::temp_dir().join(format!("saphirre-fat-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("limine.conf");
        for text in ["one", "two", "three"] {
            replace_on_fat(&f, text.as_bytes()).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "three");
        assert_eq!(std::fs::read_to_string(d.join("limine.old")).unwrap(), "two");
        assert!(!d.join("limine.new").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
