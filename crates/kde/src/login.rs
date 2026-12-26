// SPDX-FileCopyrightText: 2019 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What people may do with their session and the computer
use crate::config::Config;
use crate::service::Place;

/// systemd's service for sessions, on the system's bus
pub const LOGIN: Place = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];

/// Whoever looks after the computer can forbid it.
pub fn may_log_out() -> bool {
    let config = Config::open("kdeglobals");
    ["action/logout", "logout"].iter().all(|k| config.get("KDE Action Restrictions", k, true))
}

/// What its answers to `CanPowerOff` and the like mean. Somebody may still have to give a password, or to close a program
/// that has something against it.
pub fn is_possible(answer: &str) -> bool { matches!(answer, "yes" | "challenge" | "inhibited" | "inhibited-blocked" | "challenge-inhibitor-blocked") }

/// A program that wants to finish something first
#[derive(Clone, Debug, PartialEq)]
pub struct Blocker {
    pub who: String,
    pub why: String,
}

/// Those that don't let the computer shut down. Others only want to know, or are about buttons and the lid.
pub fn blockers(all: Vec<(String, String, String, String, u32, u32)>) -> Vec<Blocker> {
    all.into_iter().filter(|(what, _, _, mode, ..)| mode == "block" && what.split(':').any(|w| w == "shutdown")).map(|(_, who, why, ..)| Blocker { who, why }).collect()
}

pub fn describe(all: &[Blocker]) -> String {
    let one = |b: &Blocker| if b.why.is_empty() { b.who.clone() } else { format!("{}: {}", b.who, b.why) };
    match all {
        [] => String::new(),
        [only] => format!("The computer can't shut down yet. {}", one(only)),
        all => format!("The computer can't shut down yet.\n{}", all.iter().map(one).collect::<Vec<_>>().join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocker(who: &str, why: &str) -> Blocker { Blocker { who: who.into(), why: why.into() } }

    #[test]
    fn who_blocks() {
        let one = |what: &str, who: &str, mode: &str| (what.to_owned(), who.to_owned(), "busy".to_owned(), mode.to_owned(), 1000, 1);
        let all = vec![
            one("shutdown", "an update", "block"),
            one("sleep:shutdown:idle", "a backup", "block"),
            one("sleep", "music", "block"),
            one("shutdown:sleep", "a messenger", "delay"),
            one("handle-power-key:handle-lid-switch", "the desktop", "block"),
            one("shutdown", "somebody", "block-weak"),
        ];
        assert_eq!(blockers(all), [blocker("an update", "busy"), blocker("a backup", "busy")]);
    }

    #[test]
    fn words() {
        assert_eq!(describe(&[]), "");
        assert_eq!(describe(&[blocker("Updates", "Installing")]), "The computer can't shut down yet. Updates: Installing");
        assert_eq!(describe(&[blocker("a", ""), blocker("b", "c")]), "The computer can't shut down yet.\na\nb: c");
    }

    #[test]
    fn answers() {
        assert!(["yes", "challenge", "inhibited"].iter().all(|a| is_possible(a)));
        assert!(!["no", "na", ""].iter().any(|a| is_possible(a)));
    }
}
