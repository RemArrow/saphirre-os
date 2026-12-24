//! Which dated Arch snapshot this system follows.
use anyhow::{Result, bail};

pub const MIRRORLIST: &str = "/etc/pacman.d/saphirre-mirrorlist";

/// A date like 2026/12/16. Checked strictly, because it ends up in a URL that
/// decides which packages get installed.
pub fn parse_date(text: &str) -> Result<String> {
    let t = text.trim();
    let b = t.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'/',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        bail!("not a snapshot date: {t:?}");
    }
    let (m, d): (u32, u32) = (t[5..7].parse()?, t[8..].parse()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        bail!("not a snapshot date: {t:?}");
    }
    Ok(t.to_string())
}

/// Package lists come only from the dated archive, so versions stay pinned.
/// Package files try a normal mirror first to keep load off Arch's archive. Not a cache
/// network such as fastly: those can keep a package but lose its signature.
pub fn mirrorlist(date: &str) -> String {
    format!(
        "# Managed by saphirre-update. Snapshot: {date}\n\
         CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n\
         Server = https://archive.archlinux.org/repos/{date}/$repo/os/$arch\n"
    )
}

/// pacman's configuration without the mirrors, so that every file comes from the archive.
pub fn archive_only(pacman_conf: &str, mirrorlist: &str) -> (String, String) {
    let list = mirrorlist.lines().filter(|l| !l.trim_start().starts_with("CacheServer")).map(|l| format!("{l}\n")).collect();
    (pacman_conf.replace(MIRRORLIST, ARCHIVE_LIST), list)
}

pub const ARCHIVE_CONF: &str = "/run/saphirre-archive.conf";
pub const ARCHIVE_LIST: &str = "/run/saphirre-archive.list";

pub fn current(mirrorlist: &str) -> Option<String> {
    let line = mirrorlist.lines().find_map(|l| l.split("Snapshot: ").nth(1))?;
    parse_date(line).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_checked() {
        assert_eq!(parse_date("2026/12/16\n").unwrap(), "2026/12/16");
        for bad in ["", "2026-12-16", "2026/13/01", "2026/12/00", "../../../x", "2026/12/161", "<html>4567"] {
            assert!(parse_date(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_archive_can_be_used_alone() {
        let (conf, list) = archive_only(&format!("[core]\nInclude = {MIRRORLIST}\n[mine]\nServer = x\n"), &mirrorlist("2026/12/16"));
        assert_eq!(conf, format!("[core]\nInclude = {ARCHIVE_LIST}\n[mine]\nServer = x\n"));
        assert!(!list.contains("CacheServer") && list.contains("Server = https://archive.archlinux.org/repos/2026/12/16/"));
    }

    #[test]
    fn mirrorlist_round_trips() {
        assert_eq!(current(&mirrorlist("2026/12/16")).unwrap(), "2026/12/16");
    }
}
