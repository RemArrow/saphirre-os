#[cfg(test)]
mod tests;
pub mod apply;
pub mod apps;
pub mod color;
pub mod design;
pub mod listing;
pub mod model;
pub mod out;
pub mod share;
pub mod style;
pub mod svg;
pub mod theme;
pub mod undo;
pub mod wallpaper;
pub mod window;

use anyhow::Result;
use model::Rice;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

/// Everything KDE needs for one rice, below `data` (/usr/share or ~/.local/share).
pub fn build(rice: &Rice, name: &str, data: &Path) -> Result<()> {
    let out = &mut out::Out::new(data.to_path_buf());
    style::write(rice, name, &fingerprint(rice)?, out)?;
    window::write(rice, name, out)?;
    apps::write(rice, name, out)?;
    theme::write(rice, name, out)
}

/// Changes when the rice or this program changes.
pub fn fingerprint(rice: &Rice) -> Result<String> {
    let mut h = Sha256::new();
    h.update(env!("CARGO_PKG_VERSION"));
    h.update(include_bytes!("style.rs"));
    h.update(include_bytes!("svg.rs"));
    h.update(include_bytes!("window.rs"));
    h.update(fs::read(rice.dir.join("rice.toml"))?);
    if let Some(f) = &rice.m.wallpaper.file { h.update(fs::read(rice.dir.join(f))?); }
    Ok(h.finalize().iter().take(4).map(|b| format!("{b:02x}")).collect())
}
