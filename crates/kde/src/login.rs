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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        assert!(["yes", "challenge", "inhibited"].iter().all(|a| is_possible(a)));
        assert!(!["no", "na", ""].iter().any(|a| is_possible(a)));
    }
}
