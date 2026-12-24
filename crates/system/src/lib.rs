//! Shared code for Saphirre's system tools.
pub mod boot;
pub mod bundle;
pub mod channel;
pub mod snapshot;

use anyhow::{Context, Result, bail};
use std::path::Path;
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
    use std::io::Write;
    let tmp = path.with_extension("new");
    let mut f = std::fs::File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}
