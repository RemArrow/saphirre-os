use anyhow::{Result, bail};
use saphirre_system::{bundle, require_root, run};
use std::collections::HashSet;
use std::process::Command;

const HELP: &str = "\
saphirre-bundle: add or remove whole sets of software

  list            show the bundles and which ones you have
  add NAME...     install bundles
  remove NAME...  remove bundles, except what others still need";

fn pacman(args: &[&str], packages: &[String], noconfirm: bool) -> Result<()> {
    if packages.is_empty() {
        return Ok(());
    }
    let mut c = Command::new("pacman");
    c.args(args);
    if noconfirm {
        c.arg("--noconfirm");
    }
    if !c.args(packages).status()?.success() {
        bail!("pacman did not finish");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let noconfirm = flag("--noconfirm");
    let names: Vec<String> = args.iter().skip(1).filter(|a| !a.starts_with("--")).cloned().collect();
    let mut have = bundle::added()?;
    match args.first().map(String::as_str) {
        None | Some("list") => {
            for b in bundle::all()? {
                println!("{} {:<12} {}", if have.contains_key(&b.id) { "[x]" } else { "[ ]" }, b.id, b.detail);
            }
        }
        Some("add") => {
            require_root()?;
            let mut packages: Vec<String> = Vec::new();
            // Used by the installer: also add the graphics driver this machine needs.
            if flag("--hardware") {
                packages.extend(bundle::driver_packages(&bundle::display_devices()).iter().map(|s| s.to_string()));
            }
            let bundles = if names.is_empty() && flag("--hardware") { vec![] } else { bundle::check_ids(&names)? };
            packages.extend(bundles.iter().flat_map(|b| b.packages.clone()));
            let mut installed: HashSet<String> = run("pacman", &["-Qq"])?.lines().map(str::to_string).collect();
            pacman(&["-Syu", "--needed"], &packages, noconfirm)?;
            for b in &bundles {
                let new = bundle::introduced(b, &installed);
                installed.extend(new.iter().cloned());
                have.entry(b.id.clone()).or_default().extend(new);
                b.notes.iter().for_each(|n| println!("{n}"));
            }
            bundle::save(&have)?;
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
                pacman(&["-Rsu"], &gone, noconfirm)?;
                bundle::save(&have)?;
            }
        }
        Some("help" | "-h" | "--help") => println!("{HELP}"),
        Some(o) => bail!("unknown command {o}\n\n{HELP}"),
    }
    Ok(())
}
