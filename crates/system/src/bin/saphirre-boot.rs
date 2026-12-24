//! Rebuild the boot menu. Runs after every pacman transaction.
use anyhow::Result;
use saphirre_system::{boot, is_installed, require_root, snapshot};

fn main() -> Result<()> {
    let force = std::env::args().any(|a| a == "--force");
    if !force && !is_installed() {
        return Ok(());
    }
    require_root()?;
    if snapshot::booted().is_some() {
        return Ok(());
    }
    boot::refresh_loader()?;
    boot::write_menu(&snapshot::list()?)
}
