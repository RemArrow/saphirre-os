//! Running pacman so that one stalled download doesn't throw the rest away.
use crate::channel;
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

/// Update everything and add `packages`. Downloads first, and repeats that when a server
/// stalls: pacman gives up on all files as soon as one of them does. Nothing is
/// installed before every file is here.
pub fn update_and_add(packages: &[String], noconfirm: bool, env: Option<&str>) -> Result<()> {
    let mut tries = 0;
    retry(8, Duration::from_secs(3), || {
        tries += 1;
        if tries <= 3 {
            return pacman(&["-Syuw", "--needed"], packages, true, None);
        }
        // Maybe the mirror itself is the problem. The archive has everything.
        let (conf, list) = channel::archive_only(&fs::read_to_string("/etc/pacman.conf")?, &fs::read_to_string(channel::MIRRORLIST)?);
        fs::write(channel::ARCHIVE_LIST, list)?;
        fs::write(channel::ARCHIVE_CONF, conf)?;
        pacman(&["--config", channel::ARCHIVE_CONF, "-Syuw", "--needed"], packages, true, None)
    })
    .context("the downloads did not finish")?;
    pacman(&["-Su", "--needed"], packages, noconfirm, env)
}

#[cfg(test)]
mod tests {
    use super::*;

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
