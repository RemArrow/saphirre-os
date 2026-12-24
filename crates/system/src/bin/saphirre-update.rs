//! Move to the newest tested Arch snapshot and update.
use anyhow::{Context, Result, bail};
use saphirre_system::{channel, packages, require_root, run, snapshot, write_atomic};
use std::{fs, path::Path};

const CHANNEL_CONF: &str = "/etc/saphirre/channel";
const LISTS: &str = "/var/lib/pacman/sync";
const OLD_LISTS: &str = "/var/lib/pacman/sync-before-update";

/// Keeps pacman's package lists, together with their times: it skips a list that is older than the one it has.
fn keep_package_lists() -> Result<()> {
    let _ = fs::remove_dir_all(OLD_LISTS); // left behind by a power cut
    fs::create_dir_all(LISTS)?;
    run("cp", &["-a", LISTS, OLD_LISTS]).map(drop).context("keeping the package lists")
}

fn restore_package_lists() -> Result<()> {
    fs::remove_dir_all(LISTS)?;
    fs::rename(OLD_LISTS, LISTS).context("going back to the old package lists")
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("saphirre-update: install tested updates\n\n  --check      only show whether there is an update\n  --noconfirm  don't ask before installing");
        return Ok(());
    }
    let list = fs::read_to_string(channel::MIRRORLIST).context("reading the mirror list")?;
    let current = channel::current(&list)?;
    let url = fs::read_to_string(CHANNEL_CONF).context("reading the update channel")?;
    let latest = run("curl", &["-fsSL", "--proto", "=https,http", "--max-time", "20", url.trim()])
        .context("could not reach the update channel")
        .and_then(|t| channel::Stamp::parse(&t))?;
    // Never move backwards.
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
    let noconfirm = args.iter().any(|a| a == "--noconfirm");
    let ours = fs::read_to_string(channel::PACKAGES).unwrap_or_default();
    if !newer {
        // Left behind by a power cut in the middle of the lines below.
        if channel::packages(&ours, &current) != ours {
            write_atomic(Path::new(channel::PACKAGES), channel::packages(&ours, &current).as_bytes())?;
        }
        return packages::update_and_add(&[], noconfirm, false);
    }
    let new = channel::packages(&ours, &latest);
    if !channel::reachable(&new) {
        bail!("Saphirre's own packages for {latest} can't be reached. Nothing was changed; try again later");
    }
    println!("Moving from {current} to {latest}");
    // Before the date changes, so that going back also goes back to the old date.
    let s = snapshot::create(&format!("before update to {latest}"), true)?;
    println!("Saved snapshot {}", s.id);
    keep_package_lists()?;
    write_atomic(Path::new(channel::PACKAGES), new.as_bytes())?;
    write_atomic(Path::new(channel::MIRRORLIST), channel::mirrorlist(&latest).as_bytes())?;
    if let Err(e) = packages::update_and_add(&[], noconfirm, true) {
        write_atomic(Path::new(channel::MIRRORLIST), list.as_bytes())?;
        write_atomic(Path::new(channel::PACKAGES), ours.as_bytes())?;
        restore_package_lists()?;
        return Err(e.context("the update did not finish"));
    }
    let _ = fs::remove_dir_all(OLD_LISTS);
    Ok(())
}
