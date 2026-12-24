//! Running pacman so that one stalled download doesn't throw the rest away.
use crate::{channel, run, snapshot};
use anyhow::{Context, Result, bail};
use std::fs;
use std::process::Command;
use std::time::Duration;

/// Runs `step` until it works, at most `tries` times, waiting in between.
pub fn retry(tries: u32, wait: Duration, mut step: impl FnMut() -> Result<()>) -> Result<()> {
    for left in (0..tries).rev() {
        match step() {
            Ok(()) => return Ok(()),
            Err(e) if left == 0 => return Err(e),
            Err(_) => {
                println!("Some downloads stopped. Trying again; finished files are kept.");
                std::thread::sleep(wait);
            }
        }
    }
    bail!("nothing to try")
}

pub fn pacman(args: &[&str], packages: &[String], noconfirm: bool, env: Option<&str>) -> Result<()> {
    let mut c = Command::new("pacman");
    c.args(args).args(packages);
    if noconfirm {
        c.arg("--noconfirm");
    }
    if let Some(name) = env {
        c.env(name, "1");
    }
    if !c.status().context("could not start pacman")?.success() {
        bail!("pacman did not finish");
    }
    Ok(())
}

/// Saphirre's own optional packages come with the system, so they need no internet.
const SHIPPED: &str = "/usr/share/saphirre/packages";

/// The name in a file name like saphirre-pip-1.0-1-any.pkg.tar.zst.
fn package_name(file: &str) -> Option<&str> {
    let mut parts = file.strip_suffix(".pkg.tar.zst")?.rsplitn(4, '-');
    parts.nth(3)
}

/// The file of `package`, if it came with the system.
pub fn shipped(package: &str) -> Option<String> {
    let found = fs::read_dir(SHIPPED).ok()?.flatten().find(|e| e.file_name().to_str().and_then(package_name) == Some(package))?;
    Some(found.path().to_string_lossy().into_owned())
}

/// Installs optional packages of ours: the newest from our server, or else the ones that came with the system.
pub fn add_ours(packages: &[String], noconfirm: bool) -> Result<()> {
    let listed = |p: &String| run("pacman", &["-Si", &format!("saphirre/{p}")]).is_ok();
    if packages.iter().all(listed) && fs::read_to_string(channel::PACKAGES).is_ok_and(|l| channel::reachable(&l)) {
        let names: Vec<String> = packages.iter().map(|p| format!("saphirre/{p}")).collect();
        return pacman(&["-S", "--needed"], &names, noconfirm, None);
    }
    let files: Vec<String> = packages.iter().filter_map(|p| shipped(p)).collect();
    pacman(&["-U", "--needed"], &files, noconfirm, None)
}

/// Update everything and add `packages`. Downloads first, and repeats that when a server
/// stalls: pacman gives up on all files as soon as one of them does. Nothing is
/// installed before every file is here. `new_date`: the snapshot date was just moved, and a snapshot of the system made.
pub fn update_and_add(packages: &[String], noconfirm: bool, new_date: bool) -> Result<()> {
    let mut conf = fs::read_to_string("/etc/pacman.conf").context("reading pacman.conf")?;
    // A missing server would stop everything else, too. Without a new date there is nothing new on it that has to come along.
    let mut args: Vec<&str> = vec![];
    if fs::read_to_string(channel::PACKAGES).is_ok_and(|l| !channel::reachable(&l)) {
        if new_date {
            // The compositor is built for one version of Qt. With the wrong one there is no desktop.
            bail!("Saphirre's own packages can't be reached");
        }
        println!("Saphirre's own packages can't be reached right now. Going on with the others.");
        conf = channel::without_ours(&conf);
        fs::write(channel::OTHER_CONF, &conf)?;
        args = vec!["--config", channel::OTHER_CONF];
    }
    let mut tries = 0;
    retry(8, Duration::from_secs(3), || {
        tries += 1;
        if tries == 4 {
            // Maybe the mirror itself is the problem. The archive has everything.
            let (conf, list) = channel::archive_only(&conf, &fs::read_to_string(channel::MIRRORLIST)?);
            fs::write(channel::ARCHIVE_LIST, list)?;
            fs::write(channel::OTHER_CONF, conf)?;
            args = vec!["--config", channel::OTHER_CONF];
        }
        pacman(&[&args[..], &["-Syuw", "--needed"]].concat(), packages, true, None)
    })
    .context("the downloads did not finish")?;
    pacman(&[&args[..], &["-Su", "--needed"]].concat(), packages, noconfirm, new_date.then_some(snapshot::DONE_ENV))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_name_in_a_file_name() {
        assert_eq!(package_name("saphirre-pip-1.0-1-any.pkg.tar.zst"), Some("saphirre-pip"));
        assert_eq!(package_name("saphirre-pip-1.0-1-any.pkg.tar.zst.sig"), None);
        assert_eq!(package_name("pip.pkg.tar.zst"), None);
    }

    #[test]
    fn retries_until_it_works_but_not_forever() {
        let run = |works_at: u32| {
            let mut n = 0;
            let r = retry(3, Duration::ZERO, || {
                n += 1;
                if n >= works_at { Ok(()) } else { bail!("stalled") }
            });
            (r.is_ok(), n)
        };
        assert_eq!(run(1), (true, 1));
        assert_eq!(run(3), (true, 3));
        assert_eq!(run(9), (false, 3));
    }
}
