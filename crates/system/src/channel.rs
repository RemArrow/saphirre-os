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
/// Package files try normal mirrors first to keep load off Arch's archive.
pub fn mirrorlist(date: &str) -> String {
    format!(
        "# Managed by saphirre-update. Snapshot: {date}\n\
         CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n\
         CacheServer = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n\
         Server = https://archive.archlinux.org/repos/{date}/$repo/os/$arch\n"
    )
}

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
    fn mirrorlist_round_trips() {
        assert_eq!(current(&mirrorlist("2026/12/16")).unwrap(), "2026/12/16");
    }
}
