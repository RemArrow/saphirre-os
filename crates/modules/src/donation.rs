// SPDX-FileCopyrightText: 2023 Nate Graham <nate@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! KDE asks for a donation once a year, in December. Saphirre stands on their work, so it does that, too.
use anyhow::{Context, Result};
use jiff::Zoned;
use jiff::civil::Date;
use saphirre_kde::config::Config;
use saphirre_kde::notify::{self, Answer, Event, Words};
use saphirre_kde::text::Texts;
use std::process::{Command, Stdio};
use std::thread;
use zbus::Connection;

const NAME: &str = "donationmessage";
/// The panel's file, where KDE keeps it, too
const FILE: &str = "plasmashellstaterc";
const SINCE: [&str; 2] = ["General", "SystemInstallDate"];
const LAST: [&str; 2] = ["ShowDonationMessage", "yearLastSuppressedOrDonated"];
const ADDRESS: &str = "https://kde.org/donate/?app=plasma-donation-request-notification";
/// Nobody knows after a day whether they like it.
const DAYS: i32 = 14;
const MONTH: i8 = 12;

/// Whether to ask now. Nothing for `since` means that this is the first day.
fn is_time(today: Date, since: Option<&str>, last: Option<i32>) -> bool {
    let Some(since) = since.and_then(|s| s.parse::<Date>().ok()) else { return false };
    (today - since).get_days() >= DAYS && last != Some(today.year().into()) && today.month() == MONTH
}

pub async fn run(bus: Connection) -> Result<()> {
    let mut state = Config::state(FILE);
    let today = Zoned::now().date();
    let since: String = state.get(SINCE[0], SINCE[1], String::new());
    if since.is_empty() {
        state.set(SINCE[0], SINCE[1], &today.to_string());
        return state.save();
    }
    if !is_time(today, Some(&since), Some(state.get(LAST[0], LAST[1], 0))) {
        return Ok(());
    }
    let texts = Texts::load("kded_donationmessage");
    let donate = texts.get("@action:button Make a donation now; translate this in as short a form as possible", "Donate…");
    let words = Words {
        title: texts.get("@title of a system notification", "Donate to KDE"),
        text: texts.get("@info body text of a system notification", "KDE needs your help! Donations fund development and infrastructure important for KDE's continued existence."),
        buttons: vec![donate.clone(), texts.get("@action:button don't donate this year; translate this in as short a form as possible", "No Thanks")],
        click: Some(donate),
        stays: true,
        ..Words::default()
    };
    match notify::ask(&bus, &Event::new(NAME, "ShowDonationMessage"), words).await? {
        // Nobody has decided anything, so it comes again after the next login.
        Answer::Gone => return Ok(()),
        Answer::Click(token) | Answer::Button(1, token) => {
            let mut child = Command::new("kde-open").arg(ADDRESS).stdin(Stdio::null()).envs(token.map(|t| ("XDG_ACTIVATION_TOKEN", t))).spawn().context("can't run kde-open")?;
            thread::spawn(move || child.wait());
        }
        Answer::Button(..) | Answer::Closed => {}
    }
    state.set(LAST[0], LAST[1], &i32::from(Zoned::now().year()));
    state.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_a_year() {
        let ask = |today: &str, since, last| is_time(today.parse().unwrap(), since, last);
        assert!(ask("2026-12-25", Some("2026-12-11"), Some(0)));
        assert!(ask("2026-12-01", Some("2020-02-29"), Some(2025)));
        assert!(!ask("2026-12-25", Some("2026-12-12"), Some(0)), "not even two weeks");
        assert!(!ask("2026-11-30", Some("2025-12-11"), Some(0)) && !ask("2027-01-01", Some("2025-12-11"), Some(0)));
        assert!(!ask("2026-12-25", Some("2025-12-11"), Some(2026)));
        assert!(!ask("2026-12-25", Some("2027-12-11"), None) && !ask("2026-12-25", Some("yesterday"), None) && !ask("2026-12-25", None, None));
    }
}
