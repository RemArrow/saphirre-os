use anyhow::{Result, bail};
use saphirre_system::{bundle, packages, require_root, run, snapshot};
use std::collections::HashSet;

const HELP: &str = "\
saphirre-bundle: add or remove whole sets of software

  list            show the bundles and which ones you have
  add NAME...     install bundles
  remove NAME...  remove bundles, except what others still need";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let noconfirm = flag("--noconfirm");
    let names: Vec<String> = args.iter().skip(1).filter(|a| !a.starts_with("--")).cloned().collect();
    let mut have = bundle::added()?;
    if matches!(args.first().map(String::as_str), Some("add" | "remove")) && snapshot::booted().is_some() {
        bail!("you are running a snapshot, so changes to packages would be lost at the next restart");
    }
    match args.first().map(String::as_str) {
        None | Some("list") => {
            for b in bundle::all()? {
                println!("{} {:<12} {}", if have.contains_key(&b.id) { "[x]" } else { "[ ]" }, b.id, b.detail);
            }
        }
        Some("add") => {
            require_root()?;
            let mut wanted: Vec<String> = Vec::new();
            // Used by the installer: also add what this machine needs, such as its graphics driver.
            let guest = flag("--hardware").then(|| std::fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default());
            let guest = guest.and_then(|product| bundle::guest_tools(&product));
            wanted.extend(guest.map(|(package, _)| package.to_string()));
            if flag("--hardware") {
                wanted.extend(bundle::driver_packages(&bundle::display_devices()).iter().map(|s| s.to_string()));
            }
            let bundles = if names.is_empty() && flag("--hardware") { vec![] } else { bundle::check_ids(&names)? };
            let mut installed: HashSet<String> = run("pacman", &["-Qq"])?.lines().map(str::to_string).collect();
            let mut done = |b: &bundle::Bundle| {
                let new = bundle::introduced(b, &installed);
                installed.extend(new.iter().cloned());
                have.entry(b.id.clone()).or_default().extend(new);
                if let Err(e) = bundle::join_groups(b) {
                    eprintln!("warning: {e:#}");
                }
                b.notes.iter().for_each(|n| println!("{n}"));
                bundle::save(&have)
            };
            // What came with the system first: it works without internet, whatever happens to the rest.
            let (here, online): (Vec<_>, Vec<_>) = bundles.iter().partition(|b| b.packages.iter().all(|p| packages::shipped(p).is_some()));
            let ours: Vec<String> = here.iter().flat_map(|b| b.packages.clone()).collect();
            if !ours.is_empty() {
                packages::add_ours(&ours, noconfirm)?;
                here.into_iter().try_for_each(&mut done)?;
            }
            // The others can need both. Ours go last, because they build on what gets downloaded.
            let (ours, theirs): (Vec<_>, Vec<_>) = online.iter().flat_map(|b| b.packages.clone()).partition(|p| packages::shipped(p).is_some());
            wanted.extend(theirs);
            if !wanted.is_empty() {
                packages::update_and_add(&wanted, noconfirm, false)?;
            }
            if !ours.is_empty() {
                packages::add_ours(&ours, noconfirm)?;
            }
            if let Some((_, service)) = guest {
                run("systemctl", &["enable", service])?;
            }
            online.into_iter().try_for_each(&mut done)?;
        }
        Some("remove") => {
            require_root()?;
            let all = bundle::all()?;
            for b in bundle::check_ids(&names)? {
                let gone: Vec<String> = bundle::take_out(&mut have, &b.id, &all)?
                    .into_iter()
                    .filter(|p| run("pacman", &["-Qq", p]).is_ok())
                    .collect();
                // --unneeded: leave anything that other installed software still uses.
                if !gone.is_empty() {
                    packages::pacman(&["-Rsu"], &gone, noconfirm, None)?;
                }
                bundle::save(&have)?;
            }
        }
        Some("help" | "-h" | "--help") => println!("{HELP}"),
        Some(o) => bail!("unknown command {o}\n\n{HELP}"),
    }
    Ok(())
}
