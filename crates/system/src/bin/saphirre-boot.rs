//! Rebuild the boot menu. Runs after every pacman transaction.
use anyhow::Result;
use saphirre_system::{boot, is_installed, require_root, run, snapshot};

fn main() -> Result<()> {
    let force = std::env::args().any(|a| a == "--force");
    if !force && !is_installed() {
        return Ok(());
    }
    require_root()?;
    // Between a restore and the restart, /boot belongs to the other system.
    if snapshot::booted().is_some() || (!force && !snapshot::running_is_current()) {
        return Ok(());
    }
    let _lock = snapshot::lock()?;
    boot::refresh_loader()?;
    boot::write_menu(std::path::Path::new("/"), &snapshot::list()?)?;
    // Kernels and everything else pacman just wrote there.
    run("sync", &["-f", boot::ESP])?;
    Ok(())
}
