//! Move to the newest tested Arch snapshot and update.
use anyhow::{Context, Result, bail};
use saphirre_system::{channel, require_root, run, snapshot, write_atomic};
use std::{fs, path::Path, process::Command};

const CHANNEL_CONF: &str = "/etc/saphirre/channel";
const SYNC_DB: &str = "/var/lib/pacman/sync";

/// pacman skips a package list that is older than the one it has, so after going
/// back to an earlier date the newer lists have to go.
fn forget_package_lists() {
    if let Ok(entries) = fs::read_dir(SYNC_DB) {
        for e in entries.flatten() {
            let _ = fs::remove_file(e.path());
        }
    }
}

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
    if Path::new("/var/lib/pacman/db.lck").exists() {
        bail!("another program is installing or updating packages; try again when it is done");
    }
    let mut pacman = Command::new("pacman");
    pacman.arg("-Syu");
    if args.iter().any(|a| a == "--noconfirm") {
        pacman.arg("--noconfirm");
    }
    if newer {
        println!("Moving from {current} to {latest}");
        // Before the date changes, so that going back also goes back to the old date.
        let s = snapshot::create(&format!("before update to {latest}"), true)?;
        println!("Saved snapshot {}", s.id);
        pacman.env(snapshot::DONE_ENV, "1");
        write_atomic(Path::new(channel::MIRRORLIST), channel::mirrorlist(&latest).as_bytes())?;
    }
    if !pacman.status().is_ok_and(|s| s.success()) {
        if newer {
            write_atomic(Path::new(channel::MIRRORLIST), list.as_bytes())?;
            forget_package_lists();
        }
        bail!("the update did not finish");
    }
    Ok(())
}
