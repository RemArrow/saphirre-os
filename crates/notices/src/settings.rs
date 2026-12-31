// SPDX-FileCopyrightText: 2019 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! What people have chosen in the settings: which programs may show something, which ones stay in the history, and which
//! ones may show something although nobody wants to be disturbed.
use crate::notice::{Notice, Urgency};
use jiff::civil;
use jiff::tz::TimeZone;
use saphirre_kde::config::{Config, INSIDE};
use std::collections::BTreeSet;

pub const FILE: &str = "plasmanotifyrc";
/// The name for all programs that nobody can choose anything for
const OTHER: &str = "@other";

/// Programs by their entries in the menu, and by the names of their own files about notifications
#[derive(Default)]
struct Who {
    entries: BTreeSet<String>,
    services: BTreeSet<String>,
}

impl Who {
    fn has(&self, entry: &str, service: &str) -> bool { !entry.is_empty() && self.entries.contains(entry) || !service.is_empty() && self.services.contains(service) }
}

pub struct Settings {
    config: Config,
    no_popups: Who,
    no_history: Who,
    always: Who,
    critical_always: bool,
    low_popups: bool,
    low_history: bool,
    /// Whether jobs are shown like notifications. Otherwise programs show them themselves.
    pub shows_jobs: bool,
    /// Nobody is disturbed until then, in milliseconds since 1970.
    until: Option<i64>,
}

/// Year, month, day, hour, minute, seconds with parts, and maybe the time zone
fn time(text: &str) -> Option<i64> {
    let parts: Vec<_> = text.split(',').collect();
    let number = |n: usize| parts.get(n)?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let small = |n: usize| number(n).map(|v| v as i8);
    let seconds = number(5).filter(|s| (0. ..60.).contains(s))?;
    let date = civil::date(1970, 1, 1).with().year(number(0)? as i16).month(small(1)?).day(small(2)?).build().ok()?;
    let nanoseconds = (seconds.fract() * 1000.).round().min(999.) as i32 * 1_000_000;
    let time = civil::Time::new(small(3)?, small(4)?, seconds as i8, nanoseconds).ok()?;
    let zone = match parts.get(6) {
        Some(name) if parts.len() == 7 => TimeZone::get(name).ok()?,
        _ => TimeZone::system(),
    };
    Some(date.to_datetime(time).to_zoned(zone).ok()?.timestamp().as_millisecond())
}

impl Settings {
    pub fn load() -> Self {
        let config = Config::open(FILE);
        let who = |fits: &dyn Fn(&str) -> bool| {
            let of = |group: &str| config.inside(group).into_iter().filter(|name| fits(&format!("{group}{INSIDE}{name}"))).collect();
            Who { entries: of("Applications"), services: of("Services") }
        };
        let pops_up = |group: &str| config.get(group, "ShowPopups", true);
        let is = |group: &str, key: &str, other: bool| config.get(group, key, other);
        Self {
            no_popups: who(&|g| !pops_up(g)),
            no_history: who(&|g| !is(g, "ShowInHistory", true)),
            always: who(&|g| pops_up(g) && is(g, "ShowPopupsInDndMode", false)),
            critical_always: is("Notifications", "CriticalInDndMode", true),
            low_popups: is("Notifications", "LowPriorityPopups", true),
            low_history: is("Notifications", "LowPriorityHistory", false),
            shows_jobs: is("Jobs", "InNotifications", true),
            until: config.text("DoNotDisturb", "Until").and_then(|t| time(&t)),
            config,
        }
    }

    /// Where D-Bus says that somebody changed something
    pub fn bus_path(&self) -> String { self.config.bus_path() }

    /// How long people don't want to be disturbed, in milliseconds
    pub fn quiet_for(&self, now: i64) -> Option<u64> { self.until.and_then(|u| u.checked_sub(now)).and_then(|left| u64::try_from(left).ok()).filter(|left| *left > 0) }

    /// Whether it pops up now
    pub fn pops_up(&self, notice: &Notice, is_quiet: bool) -> bool {
        let entry = known(notice);
        // KDE's lists forget the settings for those that came while nobody wanted to be disturbed, also in the popups.
        if notice.is_expired || notice.is_dismissed || !notice.in_quiet && self.no_popups.has(entry, &notice.service) {
            return false;
        }
        if is_quiet && self.always.has(entry, &notice.service) || notice.is_feedback {
            return true;
        }
        match notice.urgency {
            Urgency::Critical => !is_quiet || self.critical_always,
            Urgency::Normal => !is_quiet,
            Urgency::Low => !is_quiet && self.low_popups,
        }
    }

    /// Whether the history has it. What came while nobody wanted to be disturbed is always there.
    pub fn is_remembered(&self, notice: &Notice) -> bool {
        let is_kept = notice.is_feedback || notice.urgency != Urgency::Low || self.low_history;
        notice.in_quiet || !self.no_history.has(known(notice), &notice.service) && is_kept
    }

    pub fn shows_job(&self, entry: &str) -> bool { self.shows_jobs && !self.no_popups.has(entry, "") }

    pub fn remembers_job(&self, entry: &str) -> bool { self.shows_jobs && !self.no_history.has(entry, "") }
}

fn known(notice: &Notice) -> &str { if notice.entry.is_empty() && !notice.is_configurable() { OTHER } else { &notice.entry } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let day = |text: &str| time(text);
        assert_eq!(day("2026,12,28,19,51,18.107,Europe/Vienna"), Some(1_798_483_878_107));
        assert_eq!(day("2026,12,28,19,51,18.107,Etc/UTC"), Some(1_798_487_478_107));
        assert_eq!(day("2026,12,28,19,51,59.9999,Etc/UTC"), Some(1_798_487_519_999));
        for wrong in ["", "1,2,3", "2026,13,1,0,0,0", "2026,2,30,0,0,0", "2026,2,3,25,0,0", "x,y,z,a,b,c", "2026,2,3,1,0,-1", "2026,1,1,1,1,1,Nowhere", "99999999,1,1,0,0,0", "NaN,1,1,0,0,0"] {
            assert_eq!(day(wrong), None, "{wrong}");
        }
    }
}
