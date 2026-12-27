// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kquitapp6` and `plasma_waitforname`. KDE's kquitapp6 crashes without the name of a program and when a name or a path
//! can't exist. Ours says that nothing is there. It also doesn't ask first what a program can do.
use super::*;
use std::process::Output;

/// Programs that answer in different ways
fn pretend(world: &World) -> Result<Connection> {
    let bus = world.session.connect()?;
    for name in ["good", "angry", "empty", "mute"] {
        bus.request_name(format!("org.kde.{name}"))?;
    }
    let all = MessageIterator::from(&bus);
    let mine = bus.clone();
    thread::spawn(move || {
        for message in all.flatten().filter(|m| m.message_type() == Type::MethodCall) {
            let header = message.header();
            let to = header.destination().map(ToString::to_string).unwrap_or_default();
            let quit = "<interface name='org.qtproject.Qt.QCoreApplication'><method name='quit'/></interface>";
            let _ = match (&*to, header.member().map_or("", |m| m.as_str())) {
                ("org.kde.empty", _) => mine.reply_error(&header, "org.freedesktop.DBus.Error.UnknownObject", &"No such object path"),
                (_, "Introspect") => mine.reply(&header, &format!("<node>{}</node>", if to.ends_with("mute") { "" } else { quit })),
                ("org.kde.angry", _) => mine.reply_error(&header, "org.example.No", &"not \"now\",\n\tü \\ please"),
                ("org.kde.mute", _) => mine.reply_error(&header, "org.freedesktop.DBus.Error.UnknownMethod", &"No such method"),
                _ => mine.reply(&header, &()),
            };
        }
    });
    Ok(bus)
}

#[test]
#[ignore = "needs KDE's program"]
fn quitting() -> Result<()> {
    let stage = Stage::new()?;
    let _bus = pretend(&stage.world)?;
    let calls: [&[&str]; 22] = [
        &["good"], &["good", "more"], &["angry"], &["angry", "more words"], &["empty"], &["mute"], &["nothing"], &["nothing", "x"], &["--service", "org.kde.good"], &["--service=org.kde.good", "other"],
        &["--service", "org.kde.angry", "other"], &["--service", "org.nothing.at.all", "other"], &["--path", "/Other", "good"], &["--path=/", "good"], &["--service", "org.freedesktop.DBus", "x"], &[], &["-h"], &["--help-all"], &["-v"], &["--version", "x"], &["--foo", "good"], &["--service"],
    ];
    let mut bad = 0;
    for call in calls {
        let case = Case { arguments: words(call), ..Case::default() };
        let [mut theirs, mine] = stage.both("kquitapp6", &case)?;
        theirs.said.retain(|s| !s.contains("Introspect"));
        if theirs != mine {
            bad += 1;
            println!("kquitapp6{}", describe(&case, &[theirs, mine]));
        }
    }
    for call in [&["--service", "bad name", "x"] as &[&str], &["--path", "bad", "good"], &["--service", "org.kde.nothing"], &[""]] {
        let seen = stage.run(OURS, "kquitapp6", &Case { arguments: words(call), ..Case::default() })?;
        ensure!(seen.code == Some(1) && seen.complaints.len() == 1 && seen.complaints[0].contains("could not be found"), "{call:?}: {:?}", seen.complaints);
    }
    println!("{} calls: {bad} differ", calls.len());
    ensure!(bad == 0);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Then {
    Nothing,
    Comes,
    Goes,
    Terminate,
}

fn wait(stage: &Stage, program: &str, words_: &[&str], name: &str, then: Then) -> Result<(Output, bool)> {
    let bus = stage.world.session.connect()?;
    if then == Then::Goes {
        bus.request_name(name)?;
    }
    let start = Instant::now();
    let child = stage.command(program, "plasma_waitforname", &Case { arguments: words(words_), ..Case::default() }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    thread::sleep(Duration::from_millis(400));
    match then {
        Then::Nothing => {}
        Then::Comes => bus.request_name(name)?,
        Then::Goes => _ = bus.release_name(name)?,
        Then::Terminate => _ = Command::new("kill").arg(child.id().to_string()).status()?,
    }
    let output = child.wait_with_output()?;
    // Qt's clock can be a little early.
    Ok((output, start.elapsed() > Duration::from_millis(390) && then != Then::Nothing || start.elapsed() > Duration::from_millis(900)))
}

#[test]
#[ignore = "needs KDE's program"]
fn waiting() -> Result<()> {
    let stage = Stage::new()?;
    let (usual, name) = ("org.freedesktop.Notifications", "org.example.name");
    let calls: [(&[&str], &str, Then); 20] = [
        (&[name], name, Then::Comes), (&[], usual, Then::Comes), (&["--unregistered", name], name, Then::Goes), (&["--unregistered"], usual, Then::Goes), (&[name, "--timeout", "1"], name, Then::Nothing),
        (&[name, "--timeout", "1", "--unregistered"], name, Then::Nothing), (&["org.freedesktop.DBus", "--unregistered", "--timeout=1"], name, Then::Nothing), (&["org.freedesktop.DBus"], name, Then::Nothing),
        (&["--timeout", "x", name], name, Then::Comes), (&["--timeout", " +1 ", name], name, Then::Nothing), (&["--timeout", "0", name], name, Then::Terminate), (&["--timeout=-1", name], name, Then::Terminate),
        (&[name], name, Then::Terminate), (&["bad", "--timeout", "1"], name, Then::Comes), (&[name, "other", "--timeout=1"], "other.name", Then::Comes), (&["-v"], name, Then::Nothing), (&["-h"], name, Then::Nothing),
        (&["--help-all"], name, Then::Nothing), (&["--foo", name], name, Then::Nothing), (&["--timeout"], name, Then::Nothing),
    ];
    let mut bad = 0;
    for (call, name, then) in calls {
        let [theirs, mine] = [&*format!("/usr/bin/{}", "plasma_waitforname"), OURS].map(|program| wait(&stage, program, call, name, then));
        let (theirs, mine) = (theirs?, mine?);
        if theirs != mine {
            bad += 1;
            println!("{call:?} {then:?}: KDE {theirs:?}\nours {mine:?}");
        }
    }
    println!("{} calls: {bad} differ", calls.len());
    ensure!(bad == 0);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn programs_cost() -> Result<()> {
    cost("kquitapp6", &Case { arguments: words(&["nothing"]), ..Case::default() })?;
    cost("plasma_waitforname", &Case { arguments: words(&["org.freedesktop.DBus"]), ..Case::default() })
}
