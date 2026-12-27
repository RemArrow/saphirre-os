// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kstart` with made-up programs, and those that are asked over the bus to show themselves.
use super::{Case, HANDED, OURS, Seen, Stage, What, compare, describe, open, words};
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::ffi::OsString;
use std::fs::{self, File};
use std::path::Path;
use std::thread;
use std::time::Duration;

fn make(r: &mut Random, folder: &str) -> (&'static str, Case) {
    let mut arguments = Vec::new();
    let mut files = Vec::new();
    if r.below(3) > 0 {
        files = open::programs(r);
        let name = r.one(&["a", "b", "d", "org.test.C", "org.test.Shows", "org.test.Shows", "org.test.dash-ed", "org.test.Broken", "\u{fc} x"]);
        arguments.extend(words(&["--application", name]));
        if r.below(2) == 0 {
            let own = format!("file://{folder}/home/a%20b.txt");
            arguments.extend(words(&["--url", r.one(&["https://example.org/a%20b", "foo:x", "file:///usr/bin", "mailto:a@b", "", &own])]));
        }
    } else {
        arguments.extend(words(&["--"]));
        arguments.push(r.one(&["true", "/usr/bin/true", "gone", "/usr/bin/../bin/true", "/usr/bin", "env", "./true", "", "a b"]).into());
        for _ in 0..r.below(4) {
            arguments.push(r.one(&["a b", "", "$HOME", "$$", "%u", "'\"", "\u{fc}\n", "-x", "--application", "~"]).into());
        }
    }
    let variables = if r.below(4) == 0 { vec![("XDG_ACTIVATION_TOKEN".into(), OsString::from("token"))] } else { Vec::new() };
    ("kstart", Case { files, arguments, variables, ..Case::default() })
}

fn settle(case: &Case, seen: &mut [Seen; 2]) {
    open::settle(case, seen);
    let [theirs, mine] = seen;
    // Without such an entry KDE's never ends, and doesn't say which one it was.
    if theirs.code.is_none() && theirs.complaints == ["No such service \"\""] && mine.code == Some(1) && mine.complaints.iter().all(|c| c.starts_with("No such service \"")) {
        *theirs = mine.clone();
    }
    // KDE's says this as a remark for programmers.
    mine.complaints.retain(|c| !c.starts_with("Could not find an executable named: "));
}

#[test]
#[ignore = "needs KDE's programs"]
fn same_starts() -> Result<()> { compare(150, 30, make, settle) }

/// What the comparison can't show, because KDE's would wait for an answer
#[test]
#[ignore = "needs KDE's programs"]
fn left_to_kde() -> Result<()> {
    let stage = Stage::new()?;
    for (name, arguments, variables) in [
        ("kioclient", &["cat", "a"] as &[&str], &[] as &[(&str, &str)]),
        ("kioclient", &["move", "a", "b"], &[]),
        ("kioclient", &["--commands"], &[]),
        ("kioclient", &[], &[]),
        ("kde-open", &["--author"], &[]),
        ("kde-open", &["gone:x"], &[]),
        ("kstart", &["true"], &[("QT_QPA_PLATFORM", "xcb")]),
        ("kstart", &["--platform", "xcb", "true"], &[]),
        ("kstart", &["true"], &[("_KDE_APPLICATIONS_AS_FORKING", "1")]),
        ("kstart", &["true"], &[("_KDE_APPLICATIONS_AS_SCOPE", "1")]),
        ("kstart", &["true"], &[("DBUS_SESSION_BUS_ADDRESS", "unix:path=/gone")]),
        ("ktrash6", &["--restore", "trash:/77-a"], &[]),
    ] {
        let case = Case { arguments: words(arguments), variables: variables.iter().map(|(k, v)| ((*k).to_owned(), v.into())).collect(), ..Case::default() };
        let seen = stage.run(OURS, name, &case)?;
        ensure!(seen.code == Some(HANDED) && seen.said.is_empty() && seen.out.is_empty(), "{name} {arguments:?} {variables:?}: {:?} {:?} {:?}", seen.code, seen.complaints, seen.said);
    }
    Ok(())
}

/// In a real compositor, where a token lets a new window come to the front
#[test]
#[ignore = "needs KDE's programs"]
fn on_wayland() -> Result<()> {
    // There it takes longer.
    let (stage, other) = (Stage { patience: Duration::from_secs(20), ..Stage::new()? }, World::new("UTC")?);
    let log = other.folder.join("log");
    let out = File::create(&log)?;
    let options = ["--virtual", "--no-lockscreen", "--no-global-shortcuts", "--socket", "wayland-test"];
    let mut compositor = other.command("/usr/bin/kwin_wayland").args(options).env_remove("QT_QPA_PLATFORM").stdout(out.try_clone()?).stderr(out).spawn()?;
    let result = (|| {
        let socket = Path::new("/tmp/wayland-test");
        for _ in 0..200 {
            if socket.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        ensure!(socket.exists(), "no compositor: {}", fs::read_to_string(&log)?);
        let entry = |more: &str| What::File(format!("[Desktop Entry]\nType=Application\nName=A\nExec=true %U\nMimeType=text/plain;x-scheme-handler/https;\nStartupNotify=true\n{more}").into());
        let files = vec![
            ("more/applications/a.desktop".into(), entry(""), 0),
            ("more/applications/org.test.Shows.desktop".into(), entry("DBusActivatable=true\n"), 0),
            ("home/org.test.Shows.desktop".into(), entry("DBusActivatable=true\n"), 0o755),
            ("home/a.txt".into(), What::File(b"text\n".into()), 0),
        ];
        for (name, arguments) in [
            ("kstart", &["true", "a"] as &[&str]),
            ("kstart", &["--application", "a"]),
            ("kstart", &["--application", "org.test.Shows"]),
            ("kstart", &["--application", "org.test.Shows", "--url", "https://h.org"]),
            ("kde-open", &["a.txt"]),
            ("kde-open", &["https://h.org"]),
            ("kioclient", &["exec", "org.test.Shows.desktop"]),
        ] {
            for (token, platform) in [("", ""), ("", "wayland"), ("some token", ""), ("some token", "wayland")] {
                // The style of the desktop crashes without its files, which are in none of our folders.
                let mut variables = vec![("WAYLAND_DISPLAY".into(), "wayland-test".into()), ("QT_QPA_PLATFORM".into(), platform.into()), ("QT_STYLE_OVERRIDE".into(), "fusion".into())];
                if !token.is_empty() {
                    variables.push(("XDG_ACTIVATION_TOKEN".into(), token.into()));
                }
                let case = Case { files: files.clone(), arguments: words(arguments), variables, ..Case::default() };
                let mut seen = stage.both(name, &case)?.context("ours has left it to KDE's")?;
                super::settle_lists(&mut seen);
                // KDE's forgets the token when it asks a program to show itself.
                if seen[0].said.last().is_some_and(|l| l.contains("org.freedesktop.Application.Activate")) {
                    seen[0].said.iter_mut().for_each(|l| *l = l.replace("{\"activation-token\": <\"\">}", &format!("{{\"activation-token\": <\"{token}\">}}")));
                }
                // Qt asks there whether it could take pictures of the screen.
                seen[0].said.retain(|l| !l.starts_with("org.freedesktop.portal.Desktop "));
                settle(&case, &mut seen);
                ensure!(seen[0] == seen[1] && seen[1].said.len() == 1 && seen[1].said[0].contains("some token") != token.is_empty(), "{name}{}", describe(&case, &seen));
            }
        }
        Ok(())
    })();
    compositor.kill()?;
    compositor.wait()?;
    result
}
