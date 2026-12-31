// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The way that it is for people: ours has the names, and the panel gets everything from it. In the lists of that panel
//! must be the same as in those of a panel that has the names itself, and programs must hear the same. In which order they
//! hear about jobs and about "Do not disturb" after a change of the settings is left open (see `Pair::same`).
use super::notices::{ASIDE, BODIES, Pair, choices, hints, home};
use super::*;

const ON: [&str; 3] = [SERVICE, NOTICES, SERVICE];
const SERVER: [&str; 3] = [SERVICE, "/JobViewServer", "org.kde.JobViewServerV2"];

/// By title, because the panel next to ours has other numbers
fn by_title(rows: Rows) -> Rows {
    rows.into_values().map(|mut row| {
        if let Some(row) = row.as_object_mut() {
            row.remove("notificationId");
            // The panel next to ours has never heard of the numbers that ours gives it, and thinks that something is new.
            if row.get("updated") == row.get("created") {
                row.remove("updated");
            }
            // What both have cleaned is cleaned once more here, so that a page around it makes no difference.
            if let Some(body) = row.get_mut("body") {
                *body = texts::page(body.as_str().unwrap_or_default()).into();
            }
        }
        (row["summary"].as_str().unwrap_or_default().to_owned(), row)
    }).collect()
}

fn look(pair: &mut Pair) -> Result<Rows> {
    let without: Vec<_> = ASIDE.iter().copied().filter(|n| !["image", "decoration"].contains(n)).collect();
    let mut last = Vec::new();
    eventually("the same lists", || {
        let (theirs, mine) = (by_title(pair.kde.rows()?), by_title(pair.ours.rows()?));
        last = differences(&theirs, &mine, &without);
        Ok(last.is_empty().then_some(theirs))
    }).map_err(|e| e.context(last.join("\n")))
}

/// Both hear the same in the end. What the panel says takes a moment.
fn hear(pair: &mut Pair, theirs: Vec<Vec<String>>, mut mine: Vec<Vec<String>>) -> Result<Vec<String>> {
    let start = Instant::now();
    // Ours answers at once, and what the panel says comes later.
    let answers_first = |all: &[Vec<String>]| -> Vec<Vec<String>> { all.iter().map(|all| all.iter().filter(|l| l.starts_with("yes") || l.starts_with("no")).chain(all.iter().filter(|l| l.starts_with("Signal"))).chain(all.iter().filter(|l| l.starts_with("MethodCall"))).cloned().collect()).collect() };
    loop {
        let said = pair.same(answers_first(&theirs), answers_first(&mine));
        if said.is_ok() || start.elapsed() > Duration::from_secs(4) {
            return said;
        }
        thread::sleep(Duration::from_millis(5));
        for (all, more) in mine.iter_mut().zip(pair.ours.heard()?) {
            all.extend(more);
        }
    }
}

fn say(pair: &mut Pair, who: usize, to: [&str; 3], method: &str, what: &(impl Serialize + DynamicType)) -> Result<Vec<String>> {
    let (theirs, mine) = (pair.kde.say(who, to, method, what)?, pair.ours.say(who, to, method, what)?);
    hear(pair, theirs, mine).with_context(|| format!("{who} says {method}"))
}

fn leave(pair: &mut Pair, who: usize) -> Result<Vec<String>> {
    for side in [&mut pair.kde, &mut pair.ours] {
        side.programs.remove(who).bus.close()?;
    }
    thread::sleep(Duration::from_millis(60));
    let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
    pair.is_leaving = true;
    let said = hear(pair, theirs, mine).with_context(|| format!("{who} leaves"));
    pair.is_leaving = false;
    said
}

fn act(pair: &mut Pair, what: &str, title: &str, text: &str) -> Result<Vec<String>> {
    let id = |side: &mut Side| -> Result<u32> { Ok(side.rows()?.values().find(|r| r["summary"] == title).map_or(0, |r| r["notificationId"].as_u64().unwrap_or_default() as u32)) };
    let (theirs, mine) = (id(&mut pair.kde)?, id(&mut pair.ours)?);
    pair.kde.act(what, theirs, text)?;
    pair.ours.act(what, mine, text)?;
    let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
    hear(pair, theirs, mine).with_context(|| format!("somebody does {what} with {title}: {text}"))
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn same_shell() -> Result<()> {
    hurry();
    const WORLDS: u64 = 10;
    const STEPS: usize = 90;
    let (steps, rows, heard) = (AtomicUsize::new(0), AtomicUsize::new(0), Heard::default());
    all_worlds(WORLDS, |world| {
        let mut random = random(400 + world);
        let settings = choices(&mut random, 1_800_000_000);
        let mut pair = Pair::new(&|world| {
            world.write("config/plasmanotifyrc", &settings)?;
            home(world)
        })?;
        pair.ours.start_panel()?;
        for _ in 0..3 {
            pair.join()?;
        }
        // Titles with the numbers that programs know, and jobs with whose they are
        let (mut titles, mut jobs) = (vec![(String::from("nothing"), 0u32)], Vec::<(u32, usize)>::new());
        let mut story = Vec::new();
        for step in 0..STEPS {
            let who = random.below(3) as usize;
            let (title, id) = random.one(&titles);
            let said = match random.below(30) {
                0..=12 => {
                    let replaces = if random.below(3) == 0 { id } else { 0 };
                    let new = format!("{world}-{step}");
                    let buttons: Vec<_> = (0..random.below(5)).flat_map(|_| [random.one(&["default", "a", "b", "settings", "inline-reply"]), random.one(&["Open", "Stop", ""])]).collect();
                    let hints = hints(&mut random, replaces != 0);
                    let short = random.below(10) == 0;
                    let what = (random.one(&["App", "Mail", "test-game", ""]), replaces, random.one(&["", "mail-read", "/run/one.png", "file:///run/one.png"]), &*new, random.one(&BODIES), buttons, hints.iter().map(|(k, v)| (*k, v)).collect::<BTreeMap<_, _>>(), if short { -59_900 } else { random.one(&[-1, 0, 5000]) });
                    story.push(format!("{who} Notify {what:?}"));
                    let said = say(&mut pair, who, ON, "Notify", &what);
                    if let Ok(said) = &said && let Some(id) = said.iter().find_map(|l| l.strip_prefix("yes: [")?.trim_end_matches(']').parse().ok()) {
                        titles.retain(|(_, i)| *i != id);
                        titles.push((new, id));
                    }
                    if short {
                        thread::sleep(Duration::from_millis(250));
                    }
                    said
                }
                13 | 14 => {
                    story.push(format!("{who} CloseNotification {id}"));
                    say(&mut pair, who, ON, "CloseNotification", &id)
                }
                15..=19 => {
                    let what = random.one(&["expire", "close", "invoke", "invoke", "reply"]);
                    let text = random.one(&["", "a", "b", "settings"]);
                    story.push(format!("a person: {what} {title} {text}"));
                    act(&mut pair, what, &title, text)
                }
                20 => {
                    story.push(format!("{who} Inhibit"));
                    say(&mut pair, who, ON, "Inhibit", &(random.one(&["org.test.Mail", "Nobody", ""]), "because", BTreeMap::<&str, Value>::new()))
                }
                21 => {
                    let cookie = 1 + random.below(3) as u32;
                    story.push(format!("{who} UnInhibit {cookie}"));
                    say(&mut pair, who, ON, "UnInhibit", &cookie)
                }
                22 => {
                    story.push(format!("{who} leaves"));
                    let said = leave(&mut pair, who);
                    pair.join()?;
                    jobs.retain(|(_, w)| *w != who);
                    jobs.iter_mut().filter(|(_, w)| *w > who).for_each(|(_, w)| *w -= 1);
                    said
                }
                23 | 24 => {
                    let hints = BTreeMap::from([("title", Value::from(format!("job {world}-{step}"))), ("percent", Value::U32(random.below(100) as u32)), ("immediate", true.into()), ("destUrl", random.one(&["file:///tmp/a", "smb://a/b"]).into()), ("transient", (random.below(2) == 0).into())]);
                    story.push(format!("{who} requestView {hints:?}"));
                    let said = say(&mut pair, who, SERVER, "requestView", &(random.one(&["test-game", "Nobody", ""]), 3, hints));
                    if let Ok(said) = &said && let Some(id) = said.iter().find_map(|l| l.split_once("JobView_")?.1.trim_end_matches("\"]").parse().ok()) {
                        jobs.push((id, who));
                    }
                    said
                }
                25 | 26 if !jobs.is_empty() => {
                    let (job, who) = random.one(&jobs);
                    let is_over = random.below(4) == 0;
                    let news = BTreeMap::from([("processedBytes", Value::U64(random.below(1 << 40))), ("descriptionValue1", Value::from(random.one(&["/a", "/b"]))), ("infoMessage", "x".into()), ("suspended", (random.below(3) == 0).into())]);
                    let error = random.one(&[0u32, 0, 1, 7]);
                    story.push(format!("{who} job {job} is over: {is_over} {error} {news:?}"));
                    let [mut theirs, mut mine] = [Vec::new(), Vec::new()];
                    for (side, all) in [(&mut pair.kde, &mut theirs), (&mut pair.ours, &mut mine)] {
                        let path = format!("/org/kde/notificationmanager/jobs/JobView_{}", if side.is_ours { 1_000_000 + job } else { job });
                        let to = [SERVICE, &*path, "org.kde.JobViewV3"];
                        *all = side.say(who, to, "update", &news)?;
                        if is_over {
                            for (all, more) in all.iter_mut().zip(side.say(who, to, "terminate", &(error, "Broken", BTreeMap::<&str, Value>::new()))?) {
                                all.extend(more);
                            }
                        }
                    }
                    if is_over {
                        jobs.retain(|(j, _)| *j != job);
                    }
                    hear(&mut pair, theirs, mine)
                }
                27 if !jobs.is_empty() => {
                    let titles: Vec<_> = pair.kde.rows()?.values().filter(|r| r["type"] == json!(2) && r["jobState"] != json!(0)).filter_map(|r| r["summary"].as_str().map(str::to_owned)).collect();
                    let what = random.one(&["suspend", "resume", "cancel"]);
                    story.push(format!("a person: {what}"));
                    let said = if titles.is_empty() { Ok(Vec::new()) } else { act(&mut pair, what, &random.one(&titles), "") };
                    if what == "cancel" {
                        thread::sleep(Duration::from_millis(2300));
                        jobs.clear();
                    }
                    let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
                    said.and_then(|said| hear(&mut pair, theirs, mine).map(|more| [said, more].concat()))
                }
                28 => {
                    let text = choices(&mut random, pair.now);
                    story.push(format!("settings {text:?}"));
                    pair.kde.change(&text, &["DoNotDisturb", "Notifications"])?;
                    pair.ours.change(&text, &["DoNotDisturb", "Notifications"])?;
                    thread::sleep(Duration::from_millis(80));
                    pair.kde.rows()?;
                    pair.ours.rows()?;
                    let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
                    hear(&mut pair, theirs, mine)
                }
                _ => {
                    let time = random.one(&[0, 1, 30]);
                    pair.wait(time)?;
                    Ok(Vec::new())
                }
            };
            let about = |story: &[String]| format!("world {world}, step {step}\n{}", story[story.len().saturating_sub(8)..].join("\n"));
            heard.add(&said.with_context(|| about(&story))?);
            steps.fetch_add(1, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(60));
            rows.fetch_add(look(&mut pair).with_context(|| about(&story))?.len(), Ordering::Relaxed);
        }
        Ok(())
    })?;
    eprintln!("same_shell: {steps:?} steps, {rows:?} rows, {:#?}", heard.0);
    Ok(())
}

/// The panel ends and starts again. What is still open must be there, with buttons that work, and nothing twice.
#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn panel_starts_again() -> Result<()> {
    hurry();
    let mut ours = Side::new(true, &home)?;
    ours.programs.push(Program::new(&ours.world)?);
    let none = BTreeMap::<&str, Value>::new;
    let notify = |ours: &mut Side, title: &str, hints: BTreeMap<&str, Value>, timeout: i32| -> Result<u32> { Ok(ours.programs[0].call(ON, "Notify", &("App", 0u32, "", title, "x", vec!["a", "A"], hints, timeout))?.1.body().deserialize()?) };
    let open = notify(&mut ours, "open", none(), 0)?;
    notify(&mut ours, "critical", BTreeMap::from([("urgency", Value::U8(2))]), 5000)?;
    notify(&mut ours, "young", none(), 5000)?;
    let short = notify(&mut ours, "short", none(), -59_000)?;
    let job: zbus::zvariant::OwnedObjectPath = ours.programs[0].call(SERVER, "requestView", &("", 3, BTreeMap::from([("title", Value::from("a job")), ("percent", Value::U32(40)), ("immediate", true.into())])))?.1.body().deserialize()?;
    let cookie: u32 = ours.programs[0].call(ON, "Inhibit", &("test-game", "x", none()))?.1.body().deserialize()?;
    let titles = |ours: &mut Side| -> Result<Vec<String>> { Ok(ours.rows()?.values().map(|r| r["summary"].as_str().unwrap_or_default().to_owned()).collect::<std::collections::BTreeSet<_>>().into_iter().collect()) };
    let expect = |ours: &mut Side, what: &[&str]| -> Result<()> {
        let mut last = Vec::new();
        eventually("the panel shows everything", || {
            last = titles(ours)?;
            Ok((last == what && ours.rows()?.len() == what.len()).then_some(()))
        }).with_context(|| format!("{last:?} and not {what:?}"))
    };
    ours.start_panel()?;
    expect(&mut ours, &["a job", "critical", "open", "short", "young"])?;
    ensure!(ours.rows()?.values().any(|r| r["percentage"] == json!(40)), "how far the job is");
    let is_quiet = |ours: &mut Side| -> Result<bool> {
        let answer = ours.programs[0].call([SERVICE, NOTICES, "org.freedesktop.DBus.Properties"], "Get", &(SERVICE, "Inhibited"))?.1;
        Ok(plain(&answer.body().deserialize::<Value>()?) == true)
    };
    ensure!(is_quiet(&mut ours)?, "somebody doesn't want to be disturbed");
    ours.heard()?;
    // Its time comes while there is no panel.
    ours.end_panel();
    thread::sleep(Duration::from_millis(1100));
    ours.start_panel()?;
    expect(&mut ours, &["a job", "critical", "open", "young"])?;
    let said = ours.heard()?.remove(0);
    ensure!(said.iter().any(|l| l.contains(&format!("NotificationClosed [{short},1]"))), "the program doesn't hear that it's over: {said:?}");
    // The panel's buttons work, and it hears what programs do.
    let id = ours.rows()?.values().find(|r| r["summary"] == "open").and_then(|r| r["notificationId"].as_u64()).context("not there")? as u32;
    ours.act("invoke", id, "a")?;
    let mut all = Vec::new();
    eventually("the program hears of the click", || {
        all.extend(ours.heard()?.remove(0));
        Ok(all.iter().any(|l| l.contains(&format!("ActionInvoked [{open},\"a\"]"))).then_some(()))
    })?;
    ours.programs[0].call([SERVICE, &job, "org.kde.JobViewV3"], "terminate", &(1u32, "", none()))?;
    expect(&mut ours, &["critical", "young"])?;
    ours.programs[0].call(ON, "UnInhibit", &cookie)?;
    eventually("somebody can be disturbed again", || Ok((!is_quiet(&mut ours)?).then_some(())))?;
    // The panel notices that the program goes, as it does without ours.
    ours.programs.clear();
    eventually("the buttons go", || Ok(ours.rows()?.values().all(|r| r["actionNames"] == json!([])).then_some(())))?;
    ensure!(ours.world.running());
    Ok(())
}

/// What KDE's gets wrong, and the same panel gets right with ours in front of it
#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn better_than_kde() -> Result<()> {
    hurry();
    let [mut kde, mut ours] = [Side::new(false, &home)?, Side::new(true, &home)?];
    ours.start_panel()?;
    for side in [&mut kde, &mut ours] {
        let is_ours = side.is_ours;
        side.programs.push(Program::new(&side.world)?);
        let who = if is_ours { "ours" } else { "KDE's" };
        let picture = Value::from(zbus::zvariant::Structure::from((2i32, 2i32, 8i32, true, 8i32, 4i32, vec![255u8; 16])));
        let notify = |side: &mut Side, title: &str, replaces: u32, hints: BTreeMap<&str, Value>| -> Result<u32> { Ok(side.programs[0].call(ON, "Notify", &("App", replaces, "", title, "x", vec!["inline-reply", "A"], hints, 0))?.1.body().deserialize()?) };
        let row = |side: &mut Side, title: &str| -> Result<Json> { eventually(title, || Ok(side.rows()?.into_values().find(|r| r["summary"] == title))) };
        // The old picture doesn't stay.
        let id = notify(side, "with a picture", 0, BTreeMap::from([("image-data", picture)]))?;
        let first = row(side, "with a picture")?;
        notify(side, "without one", id, BTreeMap::new())?;
        let second = row(side, "without one")?;
        let has_picture = |row: &Json| ["image", "decoration"].iter().any(|k| row[*k].as_str().is_some_and(|i| i.starts_with("2x2")));
        ensure!(has_picture(&first) && has_picture(&second) != is_ours, "{who}: {first} {second}");
        // One that comes right after the end of the last one with its number
        side.programs[0].call(ON, "CloseNotification", &id)?;
        notify(side, "again", id, BTreeMap::new())?;
        thread::sleep(Duration::from_millis(300));
        ensure!(side.rows()?.values().any(|r| r["summary"] == "again") == is_ours, "{who}: a new one with the same number");
        // Two wishes, and one of them ends before the program does
        for _ in 0..2 {
            side.programs[0].call(ON, "Inhibit", &("test-game", "x", BTreeMap::<&str, Value>::new()))?;
        }
        side.programs[0].call(ON, "UnInhibit", &1u32)?;
        side.programs.remove(0).bus.close()?;
        thread::sleep(Duration::from_millis(300));
        let is_quiet = |side: &mut Side| -> Result<bool> {
            side.rows()?;
            let answer = side.eye.call([SERVICE, NOTICES, "org.freedesktop.DBus.Properties"], "Get", &(SERVICE, "Inhibited"))?.1;
            Ok(plain(&answer.body().deserialize::<Value>()?) == true)
        };
        // Ours hears it from the panel, which takes a moment.
        if is_ours {
            eventually("ours: nobody is left who doesn't want to be disturbed", || Ok((!is_quiet(side)?).then_some(())))?;
        } else {
            ensure!(is_quiet(side)?, "{who}: the wish of a program that has gone is forgotten after all");
        }
    }
    // An answer comes before the end of its notification, every time.
    ours.programs.push(Program::new(&ours.world)?);
    for n in 0..60 {
        let title = format!("question {n}");
        ours.programs[0].call(ON, "Notify", &("App", 0u32, "", &title, "x", vec!["inline-reply", "A"], BTreeMap::<&str, Value>::new(), 0))?;
        let id = eventually(&title, || Ok(ours.rows()?.values().find(|r| r["summary"] == *title).and_then(|r| r["notificationId"].as_u64())))? as u32;
        ours.act("reply", id, "yes")?;
        let mut all = Vec::new();
        eventually("an answer and the end", || {
            all.extend(ours.heard()?.remove(0));
            Ok((all.len() >= 2).then_some(()))
        }).with_context(|| format!("{all:?}"))?;
        ensure!(all[0].contains("NotificationReplied") && all[1].contains("NotificationClosed"), "{all:?}");
    }
    Ok(())
}
