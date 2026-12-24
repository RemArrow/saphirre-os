//! Which tested state this system follows: a day of Arch's archive, together with Saphirre's own packages for that day.
use crate::run;
use anyhow::{Context, Result, bail};
use std::fmt;

/// Where Arch's packages come from.
pub const MIRRORLIST: &str = "/etc/pacman.d/saphirre-mirrorlist";
/// Where Saphirre's own come from.
pub const PACKAGES: &str = "/etc/pacman.d/saphirre-packages";
const SERVER: &str = "https://github.com/RemArrow/saphirre-os/releases/download";

/// Written as 2026/12/16. When our own packages are published again for the same day, 2026/12/16-2 follows. Nothing that
/// was published ever changes, so a system that goes back to an old snapshot finds exactly what it had.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    // Digits always have the same places, so text order is date order.
    date: String,
    revision: u32,
}

impl Stamp {
    /// Checked strictly, because it ends up in addresses that decide which packages get installed.
    pub fn parse(text: &str) -> Result<Stamp> {
        let text = text.trim();
        let good = || {
            let (date, revision) = text.split_once('-').map_or((text, None), |(d, r)| (d, Some(r)));
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
            let parts: Vec<&str> = date.split('/').collect();
            let [y, m, d] = parts[..] else { return None };
            if [y.len(), m.len(), d.len()] != [4, 2, 2] || ![y, m, d].iter().all(|s| digits(s)) {
                return None;
            }
            let in_range = (1..=12).contains(&m.parse::<u32>().ok()?) && (1..=31).contains(&d.parse::<u32>().ok()?);
            let revision = match revision {
                None => 1,
                Some(r) if digits(r) && !r.starts_with('0') && r.len() < 4 && r != "1" => r.parse().ok()?,
                Some(_) => return None,
            };
            in_range.then(|| Stamp { date: date.into(), revision })
        };
        match good() {
            Some(stamp) => Ok(stamp),
            None => bail!("not a snapshot date: {text:?}"),
        }
    }

    /// The name of the release that holds our packages.
    pub fn release(&self) -> String { format!("packages-{}", self.to_string().replace('/', ".")) }
}

impl fmt::Display for Stamp {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.revision == 1 { f.write_str(&self.date) } else { write!(f, "{}-{}", self.date, self.revision) }
    }
}

/// Package lists come only from the dated archive, so versions stay pinned.
/// Package files try a normal mirror first to keep load off Arch's archive. Not a cache
/// network such as fastly: those can keep a package but lose its signature.
pub fn mirrorlist(stamp: &Stamp) -> String {
    format!(
        "# Managed by saphirre-update. Snapshot: {stamp}\n\
         CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n\
         Server = https://archive.archlinux.org/repos/{}/$repo/os/$arch\n",
        stamp.date
    )
}

/// Our own packages for `stamp`, from the same server as before.
pub fn packages(before: &str, stamp: &Stamp) -> String {
    let server = server(before).and_then(|s| s.rsplit_once("/packages-")).map_or(SERVER, |(server, _)| server);
    format!("# Managed by saphirre-update.\nServer = {server}/{}\n", stamp.release())
}

fn server(list: &str) -> Option<&str> { list.lines().find_map(|l| l.trim().strip_prefix("Server")?.trim_start().strip_prefix('=')).map(str::trim) }

/// Whether the packages that `list` (see [`packages`]) points to are there.
pub fn reachable(list: &str) -> bool {
    server(list).is_some_and(|s| run("curl", &["-fsSL", "--proto", "=https,http", "--max-time", "20", "-o", "/dev/null", &format!("{s}/saphirre.db.sig")]).is_ok())
}

/// pacman's configuration without our own packages, for when their server can't be reached.
pub fn without_ours(pacman_conf: &str) -> String {
    let mut ours = false;
    let keep = |line: &&str| {
        if line.trim_start().starts_with('[') {
            ours = line.trim() == "[saphirre]";
        }
        !ours
    };
    pacman_conf.lines().filter(keep).map(|l| format!("{l}\n")).collect()
}

/// pacman's configuration without the mirrors, so that every file comes from the archive.
pub fn archive_only(pacman_conf: &str, mirrorlist: &str) -> (String, String) {
    let list = mirrorlist.lines().filter(|l| !l.trim_start().starts_with("CacheServer")).map(|l| format!("{l}\n")).collect();
    (pacman_conf.replace(MIRRORLIST, ARCHIVE_LIST), list)
}

pub const OTHER_CONF: &str = "/run/saphirre-pacman.conf";
pub const ARCHIVE_LIST: &str = "/run/saphirre-archive.list";

pub fn current(mirrorlist: &str) -> Result<Stamp> {
    let line = mirrorlist.lines().find_map(|l| l.split("Snapshot: ").nth(1)).context("the mirror list has no snapshot date")?;
    Stamp::parse(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(text: &str) -> Stamp { Stamp::parse(text).unwrap() }

    #[test]
    fn stamps_are_checked() {
        for good in ["2026/12/16", "2026/12/16-2", "2026/12/16-120"] {
            assert_eq!(stamp(&format!("{good}\n")).to_string(), good);
        }
        for bad in ["", "2026-12-16", "2026/13/01", "2026/12/00", "../../../x", "2026/12/161", "<html>4567", "2026/12/16-", "2026/12/16-1", "2026/12/16-02",
            "2026/12/16-2/..", "2026/12/16-1000", "+026/12/16", "2026/12/16/1"] {
            assert!(Stamp::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn later_ones_are_greater() {
        let order = ["2026/12/16", "2026/12/16-2", "2026/12/16-10", "2026/12/17", "2027/01/02"].map(stamp);
        assert!(order.is_sorted() && order[0] < order[1]);
    }

    #[test]
    fn ours_stay_on_their_server() {
        let first = packages("", &stamp("2026/12/16"));
        assert!(first.ends_with("Server = https://github.com/RemArrow/saphirre-os/releases/download/packages-2026.12.16\n"));
        assert!(packages(&first, &stamp("2026/12/23-2")).ends_with("/saphirre-os/releases/download/packages-2026.12.23-2\n"));
        assert!(packages("Server=http://10.0.2.2:80/packages-2026.12.16", &stamp("2027/01/01")).ends_with("= http://10.0.2.2:80/packages-2027.01.01\n"));
    }

    #[test]
    fn pacman_can_do_without_ours() {
        let conf = "[options]\nColor\n[core]\nInclude = a\n# Ours.\n[saphirre]\nSigLevel = Required\nInclude = b\n\n[mine]\nServer = x\n";
        assert_eq!(without_ours(conf), "[options]\nColor\n[core]\nInclude = a\n# Ours.\n[mine]\nServer = x\n");
    }

    #[test]
    fn the_archive_can_be_used_alone() {
        let (conf, list) = archive_only(&format!("[core]\nInclude = {MIRRORLIST}\n[mine]\nServer = x\n"), &mirrorlist(&stamp("2026/12/16-3")));
        assert_eq!(conf, format!("[core]\nInclude = {ARCHIVE_LIST}\n[mine]\nServer = x\n"));
        assert!(!list.contains("CacheServer") && list.contains("Server = https://archive.archlinux.org/repos/2026/12/16/$repo"));
    }

    #[test]
    fn mirrorlist_round_trips() {
        assert_eq!(current(&mirrorlist(&stamp("2026/12/16-3"))).unwrap(), stamp("2026/12/16-3"));
        assert!(current("Server = x").is_err());
    }
}
