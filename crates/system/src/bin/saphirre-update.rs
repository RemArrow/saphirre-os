//! Move to the newest tested Arch snapshot and update.
use anyhow::{Context, Result, bail};
use saphirre_system::{channel, require_root, run, snapshot, write_atomic};
use std::{fs, path::Path, process::Command};

const CHANNEL_CONF: &str = "/etc/saphirre/channel";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("saphirre-update: install tested updates\n\n  --check      only show whether there is an update\n  --noconfirm  don't ask before installing");
        return Ok(());
    }
    let list = fs::read_to_string(channel::MIRRORLIST).context("reading the mirror list")?;
    let current = channel::current(&list).context("the mirror list has no snapshot date")?;
    let url = fs::read_to_string(CHANNEL_CONF).context("reading the update channel")?;
    let latest = run("curl", &["-fsSL", "--proto", "=https,http", "--max-time", "20", url.trim()])
        .context("could not reach the update channel")
        .and_then(|t| channel::parse_date(&t))?;
    // Same-length digits, so text order is date order. Never move backwards.
    let newer = latest > current;
    if args.iter().any(|a| a == "--check") {
        println!("{}", if newer { format!("Update available: {current} to {latest}") } else { format!("Up to date ({current})") });
        return Ok(());
    }
    require_root()?;
    if snapshot::booted().is_some() {
        bail!("you are running a snapshot; restore it and restart before updating");
    }
    if newer {
        println!("Moving from {current} to {latest}");
        write_atomic(Path::new(channel::MIRRORLIST), channel::mirrorlist(&latest).as_bytes())?;
    }
    let mut pacman = Command::new("pacman");
    pacman.arg("-Syu");
    if args.iter().any(|a| a == "--noconfirm") {
        pacman.arg("--noconfirm");
    }
    if !pacman.status()?.success() {
        // Leave the old date in place so the next run tries again from the start.
        write_atomic(Path::new(channel::MIRRORLIST), list.as_bytes())?;
        bail!("the update did not finish; nothing was changed to the new snapshot date");
    }
    Ok(())
}
