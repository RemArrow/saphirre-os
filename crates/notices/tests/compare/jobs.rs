// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Jobs: programs say how far they are in the words of all three interfaces, end or die, and people stop them.
use super::notices::Pair;
use super::*;

const SERVER: &str = "/JobViewServer";
const VIEWS: [&str; 2] = ["org.kde.JobViewV2", "org.kde.JobViewV3"];
const PLACES: [&str; 12] = ["file:///tmp/a", "file:///tmp/a/", "file:/tmp/b", "/tmp/c", "/tmp/c d/", "smb://host/share/", "trash:/", "file:///tmp/%C3%A9%20x", "file:///", "FILE:///x", "", "relative"];

fn news(random: &mut Random) -> BTreeMap<&'static str, Value<'static>> {
    let mut all = BTreeMap::new();
    for _ in 0..1 + random.below(4) {
        let number = random.below(5);
        match random.below(9) {
            0 => all.insert("title", random.one(&["Copying", "Moving", "", "<b>x</b>"]).into()),
            1 => all.insert("percent", random.one(&[Value::U32(0), Value::U32(50), Value::U32(100), Value::I32(7), Value::from("8")])),
            2 => all.insert("destUrl", random.one(&PLACES).into()),
            3 => all.insert(random.one(&["speed", "totalBytes", "processedBytes", "totalDirectories", "processedItems"]), Value::U64(number * 1_000_000_007)),
            4 => all.insert(random.one(&["totalFiles", "processedFiles"]), Value::U64(number.min(2))),
            5 => all.insert(random.one(&["descriptionLabel1", "descriptionLabel2"]), random.one(&["Source", "Destination", ""]).into()),
            6 => all.insert(random.one(&["descriptionValue1", "descriptionValue2"]), random.one(&["/home/a/b.txt", "/home/a/", "A device", "file:///home/x y/z", ""]).into()),
            7 => all.insert("suspended", (number > 2).into()),
            _ => all.insert("elapsedTime", Value::U64(number)),
        };
    }
    all
}

fn say(pair: &mut Pair, random: &mut Random, who: usize, job: u32) -> Result<Vec<String>> {
    let path = format!("/org/kde/notificationmanager/jobs/JobView_{job}");
    let [mut theirs, mut mine] = [Vec::new(), Vec::new()];
    let (what, second) = (random.below(13), random.below(3) > 0);
    let news = news(random);
    let (number, text, place) = (random.below(4), random.one(&["", "It is broken", "<b>x</b>"]), random.one(&PLACES));
    let (unit, error) = (random.one(&["bytes", "files", "dirs", "items", "none"]), random.one(&[0u32, 0, 1, 5]));
    for (side, all) in [(&mut pair.kde, &mut theirs), (&mut pair.ours, &mut mine)] {
        let path = if side.is_ours { format!("/org/kde/notificationmanager/jobs/JobView_{}", 1_000_000 + job) } else { path.clone() };
        let [v2, v3] = VIEWS.map(|v| [SERVICE, &*path, v]);
        *all = match what {
            0..=4 => side.say(who, v3, "update", &news),
            5 if second => side.say(who, v3, "terminate", &(error, text, BTreeMap::<&str, Value>::new())),
            5 => side.say(who, v2, "terminate", &text),
            6 => side.say(who, v2, "setSuspended", &second),
            7 => side.say(who, v2, if second { "setTotalAmount" } else { "setProcessedAmount" }, &(number, unit)),
            8 => side.say(who, v2, "setPercent", &(number as u32 * 20)),
            9 if second => side.say(who, v2, "setSpeed", &number),
            9 => side.say(who, v2, "setInfoMessage", &text),
            10 if second => side.say(who, v2, "setDescriptionField", &(number as u32, "Destination", "/home/a/c.txt")),
            10 => side.say(who, v2, "clearDescriptionField", &(number as u32)),
            11 if second => side.say(who, v2, "setError", &error),
            11 => side.say(who, v2, "None", &1u32),
            _ => side.say(who, v2, "setDestUrl", &Value::from(place)),
        }?;
    }
    pair.same(theirs, mine).with_context(|| format!("{who} says {what} {second} to {job}: {news:?} {number} {text:?} {place:?} {unit} {error}"))
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn same_jobs() -> Result<()> {
    hurry();
    const WORLDS: u64 = 6;
    const ROUNDS: u32 = 40;
    let (steps, heard) = (AtomicUsize::new(0), Heard::default());
    all_worlds(WORLDS, |world| {
        let mut random = random(200 + world);
        let settings = format!("[Jobs]\nInNotifications={}\n[Applications][test-game]\nSeen=true\nShowPopups={}\nShowInHistory={}\n", world != 1, random.below(2) == 0, random.below(2) == 0);
        let mut pair = Pair::new(&|world| {
            world.write("config/plasmanotifyrc", &settings)?;
            notices::home(world)
        })?;
        for _ in 0..3 {
            pair.join()?;
        }
        // Whose they are
        let mut jobs: Vec<(u32, usize)> = Vec::new();
        for round in 1..=ROUNDS {
            let who = random.below(3) as usize;
            let mut said = Vec::new();
            if random.below(4) == 0 {
                let what = (random.one(&["org.test.Mail", "test-game", "Nobody", "", "org.test.Mail.desktop"]), random.one(&["mail", ""]), random.below(4) as i32);
                said.extend(pair.say(who, [SERVICE, SERVER, "org.kde.JobViewServer"], "requestView", &what)?);
            } else {
                let mut hints = news(&mut random);
                for (key, values) in [("application-display-name", ["A name", ""]), ("application-icon-name", ["an-icon", ""])] {
                    if random.below(3) == 0 {
                        hints.insert(key, random.one(&values).into());
                    }
                }
                for key in ["immediate", "transient"] {
                    if random.below(3) == 0 {
                        hints.insert(key, true.into());
                    }
                }
                let what = (random.one(&["org.test.Mail", "test-game", "Nobody", "", "org.test.Hidden"]), random.below(4) as i32, hints);
                said.extend(pair.say(who, [SERVICE, SERVER, "org.kde.JobViewServerV2"], "requestView", &what).with_context(|| format!("{what:?}"))?);
            }
            jobs.push((round, who));
            // Still too short to be seen, but not by much
            if random.below(3) == 0 {
                thread::sleep(Duration::from_millis(150));
            }
            // At first quickly, before anybody sees it, and then all of them
            for quick in 0..random.below(4) {
                said.extend(say(&mut pair, &mut random, if quick == 3 { 0 } else { who }, round).with_context(|| format!("world {world}, round {round}"))?);
            }
            thread::sleep(Duration::from_millis(620));
            let mut seen = pair.look().with_context(|| format!("world {world}, round {round}, at first"))?;
            let mut story = Vec::new();
            for _ in 0..random.below(12) {
                let (job, who) = random.one(&jobs);
                let what = random.below(12);
                story.push(format!("{what} with job {job} of {who}"));
                match what {
                    0 => said.extend(pair.say(who, [SERVICE, SERVER, "org.kde.kuiserver"], random.one(&["requiresJobTracker", "registeredJobContacts", "emitJobUrlsChanged"]), &())?),
                    1 => said.extend(pair.say(who, [SERVICE, SERVER, "org.kde.kuiserver"], "registerService", &("a", "b"))?),
                    2 | 3 => said.extend(pair.act(random.one(&["suspend", "resume"]), job, "")?),
                    // Nobody can stop what is over already. KDE's lists would forget it then.
                    4 if random.below(3) == 0 && seen.get(&format!("job {job}")).is_some_and(|j| j["jobState"] != json!(0)) => {
                        said.extend(pair.act("cancel", job, "")?);
                        // KDE's gives them two seconds.
                        if random.below(2) == 0 {
                            said.extend(say(&mut pair, &mut random, who, job)?);
                        }
                        thread::sleep(Duration::from_millis(2300));
                        let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
                        said.extend(pair.same(theirs, mine).with_context(|| format!("world {world}, round {round}: {story:?}"))?);
                    }
                    5 if random.below(3) == 0 => {
                        said.extend(pair.leave(who)?);
                        pair.join()?;
                        // The last one is new, and the others have moved.
                        jobs.retain(|(_, w)| *w != who);
                        jobs.iter_mut().filter(|(_, w)| *w > who).for_each(|(_, w)| *w -= 1);
                        if jobs.is_empty() {
                            break;
                        }
                    }
                    _ => said.extend(say(&mut pair, &mut random, who, job).with_context(|| format!("world {world}, round {round}"))?),
                }
                steps.fetch_add(1, Ordering::Relaxed);
                seen = pair.look().with_context(|| format!("world {world}, round {round}: {story:?}"))?;
            }
            if random.below(5) == 0 {
                pair.kde.change(&settings, &["Jobs"])?;
                pair.ours.change(&settings, &["Jobs"])?;
                thread::sleep(Duration::from_millis(80));
                let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
                said.extend(pair.same(theirs, mine)?);
            }
            heard.add(&said);
        }
        Ok(())
    })?;
    eprintln!("same_jobs: {steps:?} steps with {} jobs, {:#?}", WORLDS * u64::from(ROUNDS), heard.0);
    Ok(())
}
