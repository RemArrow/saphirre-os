// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The small ones: `kde-inhibit`, `kbroadcastnotification`, `kde-systemd-start-condition` and `plasma-open-settings`.
use super::{Case, OURS, Seen, Stage, What, compare, entry_of, words};
use anyhow::{Result, ensure};
use saphirre_kde::testing::Random;

fn make(r: &mut Random, _: &str) -> (&'static str, Case) {
    let mut case = Case::default();
    let text = |r: &mut Random| r.one(&["", "a", "a b", "\u{fc}", "--x", "5", " 7 ", "+3", "-1", "99999999999", "1,,2", "0"]);
    let name = r.one(&["kbroadcastnotification", "kde-inhibit", "kde-systemd-start-condition", "plasma-open-settings"]);
    match name {
        "kbroadcastnotification" => {
            for option in ["application", "summary", "icon", "uids", "timeout"] {
                if r.below(3) == 0 {
                    case.arguments.extend(words(&[&format!("--{option}"), text(r)]));
                }
            }
            if r.below(4) == 0 {
                case.arguments.push("--persistent".into());
            }
            case.arguments.push("--".into());
            for _ in 0..r.below(3) {
                case.arguments.push(text(r).into());
            }
        }
        "kde-inhibit" => {
            for option in ["--power", "--screenSaver", "--nightLight", "--colorCorrect", "--notifications"] {
                if r.below(3) == 0 {
                    case.arguments.push(option.into());
                }
            }
            let command: &[&str] = r.one(&[&["true"], &["false"], &["echo", "a b", "--power", ""], &["sh", "-c", "echo x >&2; exit 3"], &["--", "true"]]);
            case.arguments.extend(words(command));
            if r.below(3) == 0 {
                case.variables.push(("LANG".into(), "de_DE.UTF-8".into()));
            }
        }
        "kde-systemd-start-condition" => {
            let settings = "[G]\nyes=true\nno=false\nodd=maybe\nnumber=0\n[G h]\nyes=no\n";
            case.files.push(("config/testrc".into(), What::File(settings.into()), 0));
            case.files.push(("system/testrc".into(), What::File("[G]\nsystem=false\nno[$i]=true\n".into()), 0));
            case.files.push(("config/kdeglobals".into(), What::File("[G]\nglobal=true\n".into()), 0));
            let mut part = |of: &[&str]| r.one(of).to_owned();
            let condition = [part(&["testrc", "testrc", "testrc", "gonerc", ""]), part(&["G", "G", "G h", "X", ""]), part(&["yes", "no", "odd", "number", "system", "global", "x", ""]), part(&["true", "false", "TRUE", "", "x"])].join(":");
            case.arguments = words(&["--condition", &r.one(&[condition.clone(), condition.clone(), condition + ":x", "a:b".into(), String::new()])]);
            if r.below(3) == 0 {
                case.variables.push(("XDG_CURRENT_DESKTOP".into(), r.one(&["", "GNOME", "x:kde", "kdex"]).into()));
            }
        }
        _ => {
            case.files.push(("more/applications/systemsettings.desktop".into(), What::File(entry_of("org.kde.systemsettings", "/usr/bin/systemsettings")), 0));
            case.files.push(("more/applications/org.kde.systemsettings.desktop".into(), What::File(entry_of("Settings", "systemsettings")), 0));
            case.arguments = words(&[r.one(&["systemsettings://kcm_mouse", "systemsettings://KCM_x/a/b", "systemsettings:kcm_x", "kcm_x", "kcm_x/a", "systemsettings:///kcm_x", "s:/", "a", "/kcm_x/a//b", "s://a/"])]);
        }
    }
    (name, case)
}

fn settle(case: &Case, seen: &mut [Seen; 2]) { super::open::settle(case, seen) }

#[test]
#[ignore = "needs KDE's programs"]
fn same_small_ones() -> Result<()> { compare(120, 80, make, settle) }

/// With KDE's, a command that reads something waits forever.
#[test]
#[ignore = "needs a system of its own"]
fn commands_can_read() -> Result<()> {
    let seen = Stage::new()?.run(OURS, "kde-inhibit", &Case { arguments: words(&["cat"]), input: b"in\0put".into(), ..Case::default() })?;
    ensure!(seen.code == Some(0) && seen.out == b"in\0put");
    Ok(())
}
