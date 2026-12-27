// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor knows about a window, printed by KDE's program and ours. The compositor is made up. Only for
//! tests/services/compare.sh, which sets everything up.
//!
//! Different on purpose: a window can be on more than one desktop, and in more than one activity. KDE's prints nothing then.
//! Whole numbers from 100000 on are `1e+05` there.
use anyhow::{Result, ensure};
use saphirre_kde::testing::{Random, World, limit};
use std::collections::HashMap;
use std::process::Output;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::blocking::connection;
use zbus::zvariant::Value;
use zbus::{DBusError, interface};

const PROGRAMS: [&str; 2] = ["/work/kwin-helpers/bin/kwindowprop", "/work/target/release/saphirre-kwindowprop"];

type Facts = HashMap<String, Value<'static>>;

#[derive(Clone)]
enum Answer {
    Window(Facts),
    Escape,
    NotAWindow,
    /// Somebody thinks about it for a while.
    Slow,
}

#[derive(DBusError, Debug)]
#[zbus(prefix = "org.kde.KWin.Error")]
enum Refusal {
    UserCancel(String),
    InvalidWindow(String),
}

struct Kwin(Arc<Mutex<Answer>>);

#[interface(name = "org.kde.KWin")]
impl Kwin {
    #[zbus(name = "queryWindowInfo")]
    fn query(&self) -> Result<Facts, Refusal> {
        let answer = self.0.lock().expect("answer").clone();
        match answer {
            Answer::Window(facts) => Ok(facts),
            Answer::Escape => Err(Refusal::UserCancel("User cancelled the query".into())),
            Answer::NotAWindow => Err(Refusal::InvalidWindow("Tried to query information about an unmanaged window".into())),
            Answer::Slow => {
                // Longer than Qt usually waits for an answer.
                std::thread::sleep(Duration::from_secs(27));
                Ok(Facts::from([("caption".into(), "slow".into())]))
            }
        }
    }
}

fn window(random: &mut Random) -> Facts {
    let mut facts = Facts::new();
    for name in ["resourceClass", "resourceName", "desktopFile", "role", "caption", "clientMachine", "uuid"] {
        facts.insert(name.into(), random.one(&["", "konsole", "a: b", "two\nlines", "Grüße — 🔋", "100%1", " x "]).into());
    }
    for name in ["localhost", "minimized", "fullscreen", "keepAbove", "noBorder", "hasTransientParent"] {
        facts.insert(name.into(), (random.below(2) == 0).into());
    }
    for name in ["type", "layer", "pid", "decorationPolicy", "maximizeHorizontal"] {
        facts.insert(name.into(), (random.below(40_000) as i32 - 1).into());
    }
    for name in ["x", "y", "width", "height"] {
        facts.insert(name.into(), ((random.below(80_000) as f64 - 40_000.) / random.one(&[1., 2., 3., 8., 1.25, 1.7])).into());
    }
    // The compositor sends none of these yet.
    let bits = random.below(1 << 16) << 48 | random.below(1 << 16);
    let others: [Value; 5] = [(bits as i16).into(), (bits as u16).into(), ((bits >> 32) as u32).into(), (bits as i64).into(), bits.into()];
    facts.extend(others.into_iter().enumerate().map(|(i, value)| (format!("other{i}"), value)));
    for name in ["desktops", "activities"] {
        facts.insert(name.into(), if random.below(3) == 0 { Vec::<String>::new() } else { vec![format!("id-{}", random.below(9))] }.into());
    }
    facts
}

/// The numbers, bits and words are the same, whatever the program does with them.
fn run(world: &World, program: &str) -> Result<(Option<i32>, String, String)> {
    let Output { status, stdout, stderr } = world.command(program).env("LANG", "C.UTF-8").output()?;
    Ok((status.code(), String::from_utf8(stdout)?, String::from_utf8(stderr)?))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_answers() -> Result<()> {
    limit(Duration::from_mins(10));
    let world = World::new("UTC")?;
    let both = || Ok::<_, anyhow::Error>([run(&world, PROGRAMS[0])?, run(&world, PROGRAMS[1])?]);
    let [kde, ours] = both()?;
    ensure!(kde == ours && kde.0 == Some(1) && kde.2.contains("ServiceUnknown"), "without a compositor: {kde:?}\n{ours:?}");
    let answer = Arc::new(Mutex::new(Answer::Escape));
    let _kwin = connection::Builder::address(&*world.session.address)?.serve_at("/KWin", Kwin(answer.clone()))?.name("org.kde.KWin")?.build()?;
    let mut random = Random(0x1dea);
    let windows = (0..200).map(|_| Answer::Window(window(&mut random)));
    let mut lines = 0;
    for (i, one) in [Answer::Escape, Answer::NotAWindow, Answer::Slow, Answer::Window(Facts::new())].into_iter().chain(windows).enumerate() {
        *answer.lock().expect("answer") = one;
        let [kde, ours] = both()?;
        ensure!(kde == ours, "{i}:\n{kde:?}\n{ours:?}");
        lines += ours.1.lines().count();
    }
    println!("204 answers with {lines} lines are the same");
    *answer.lock().expect("answer") = Answer::Window(Facts::from([("desktops".into(), vec!["one", "two"].into()), ("x".into(), 100_000f64.into())]));
    let [kde, ours] = both()?;
    ensure!(kde.1 == "desktops: \nx: 1e+05\n" && ours.1 == "desktops: one, two\nx: 100000\n", "{kde:?}\n{ours:?}");
    for program in PROGRAMS {
        let mut times: Vec<_> = (0..20).map(|_| {
            let start = Instant::now();
            run(&world, program).map(|_| start.elapsed())
        }).collect::<Result<_>>()?;
        times.sort();
        println!("{program}: {:.1?}", times[10]);
    }
    Ok(())
}
