// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notifications: several programs say things, close them and answer, somebody watches, and people click, change their
//! settings and don't want to be disturbed.
use super::*;

const ENTRIES: [&str; 8] = ["org.test.Mail", "org.test.Mail.desktop", "old.Mail", "org.test.Hidden", "org.test.Gnome", "test-game", "Nobody", ""];
const EVENTS: [&str; 5] = ["testmail", "testgame", "plasma_workspace", "nobody", ""];
pub const BODIES: [&str; 11] = ["", "Hello", "Hello  you", "<b>Bold</b> &amp; more", "a\nb\n\nc", "<img src='http://a.b/c.png'/>x", "<a href=\"http://a.b\">link</a>", "a < b", "<script>x</script>", "Grüße 🙂", "<i>open"];
/// What only one of them says, or says otherwise with the same meaning
pub const ASIDE: [&str; 13] =
    ["type", "read", "closable", "dismissable", "decoration", "display", "groupChildrenCount", "expandedGroupChildrenCount", "isGroup", "isGroupExpanded", "isInGroup", "image", "hints"];

/// What KDE's list says about jobs, although it is always the same. The text is put together in the panel.
const NO_JOB_HAS: [&str; 14] = [
    "actionLabels", "actionNames", "body", "configurable", "dismissed", "expired", "hasDefaultAction", "hasDetails", "hasReplyAction", "resident", "transient", "urgency", "urls", "userActionFeedback",
];

type Hints = Vec<(&'static str, Value<'static>)>;

fn picture(random: &mut Random) -> Value<'static> {
    let has_alpha = random.below(2) == 0;
    let channels = if has_alpha { 4 } else { 3 };
    let (width, height) = (1 + random.below(9) as i32, 1 + random.below(9) as i32);
    let stride = width * channels + if random.below(3) == 0 { 4 } else { 0 };
    let mut bytes: Vec<u8> = (0..stride * height).map(|_| random.below(256) as u8).collect();
    // The last line may end with its last point.
    bytes.truncate((stride * (height - 1) + width * channels) as usize + random.below(2) as usize * 100);
    Value::from(zbus::zvariant::Structure::from((width, height, stride, has_alpha, 8i32, channels, bytes)))
}

/// If it takes the place of another one, it says something about its picture. Otherwise, KDE's shows the old one.
pub fn hints(random: &mut Random, is_second: bool) -> Hints {
    let mut all: Hints = Vec::new();
    let is = |random: &mut Random| random.below(3) == 0;
    if is(random) {
        all.push(("urgency", random.one(&[Value::U8(0), Value::U8(1), Value::U8(2), Value::U8(2), Value::U8(7), Value::I32(2), Value::U32(0), Value::from("2")])));
    }
    if is(random) {
        all.push(("desktop-entry", random.one(&ENTRIES).into()));
    }
    if is(random) {
        all.push(("x-kde-appname", random.one(&EVENTS).into()));
        all.push(("x-kde-eventId", random.one(&["one", "two", ""]).into()));
    }
    for key in ["resident", "transient", "x-kde-user-action-feedback", "suppress-sound"] {
        if random.below(5) == 0 {
            all.push((key, random.one(&[Value::Bool(true), Value::Bool(false), Value::I32(1), Value::from("true"), Value::from("false"), Value::U8(1)])));
        }
    }
    for key in ["category", "x-kde-origin-name", "x-kde-display-appname", "x-kde-reply-placeholder-text", "x-kde-reply-submit-button-text", "x-kde-reply-submit-button-icon-name"] {
        if random.below(6) == 0 {
            all.push((key, random.one(&["a", "email.arrived", "<b>x</b>", ""]).into()));
        }
    }
    if random.below(5) == 0 {
        all.push(("x-kde-urls", Value::from(random.one(&[vec!["file:///tmp/a"], vec!["file:///tmp/a%20b", "http://a.b/c"], vec![]]))));
    }
    if random.below(4) == 0 {
        let key = random.one(&["image-data", "image_data", "icon_data"]);
        all.push((key, picture(random)));
    }
    if random.below(4) == 0 || is_second {
        let key = random.one(&["image-path", "image_path"]);
        all.push((key, random.one(&["mail-read", "/run/one.png", "file:///run/one.png", "/run/none.png", "http://a.b/c.png", ""]).into()));
    }
    all
}

/// A menu with a few programs, what they say about their notifications, and what people have chosen
pub fn home(world: &World) -> Result<()> {
    let menu = "home/.local/share/applications";
    world.write(&format!("{menu}/org.test.Mail.desktop"), "[Desktop Entry]\nType=Application\nName=Mail\nName[de]=Post\nIcon=mail\nExec=true\nX-Flatpak-RenamedFrom=old.Mail.desktop;\n")?;
    world.write(&format!("{menu}/org.test.Hidden.desktop"), "[Desktop Entry]\nType=Application\nName=Hidden\nIcon=hide\nExec=true\nNoDisplay=true\n")?;
    world.write(&format!("{menu}/org.test.Gnome.desktop"), "[Desktop Entry]\nType=Application\nName=Gnome\nIcon=foot\nExec=true\nOnlyShowIn=GNOME;\n")?;
    world.write(&format!("{menu}/test-game.desktop"), "[Desktop Entry]\nType=Application\nName=Game\nIcon=game\nExec=true\n")?;
    let events = "home/.local/share/knotifications6";
    world.write(&format!("{events}/testmail.notifyrc"), "[Global]\nName=Mail\nIconName=mail-events\nDesktopEntry=org.test.Mail\n[Event/one]\nName=One\nAction=Popup\n")?;
    world.write(&format!("{events}/testgame.notifyrc"), "[Global]\nName=Game\nComment=x\n")?;
    // A picture with one point
    let png = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    Ok(fs::write("/run/one.png", png)?)
}

pub fn choices(random: &mut Random, now: i64) -> String {
    let mut out = String::new();
    let yes = |random: &mut Random| random.one(&["true", "false"]);
    out += &format!("[Notifications]\nCriticalInDndMode={}\nLowPriorityPopups={}\nLowPriorityHistory={}\n", yes(random), yes(random), yes(random));
    for (kind, names) in [("Applications", ["org.test.Mail", "org.test.Hidden", "test-game", "@other"]), ("Services", ["testmail", "testgame", "plasma_workspace", "nobody"])] {
        for name in names {
            if random.below(2) == 0 {
                out += &format!("[{kind}][{name}]\nSeen=true\n");
                for key in ["ShowPopups", "ShowPopupsInDndMode", "ShowInHistory"] {
                    if random.below(2) == 0 {
                        out += &format!("{key}={}\n", yes(random));
                    }
                }
            }
        }
    }
    if random.below(3) == 0 {
        let until = jiff::Timestamp::from_second(now + random.below(400) as i64 - 100).unwrap_or_default().to_zoned(jiff::tz::TimeZone::get("Europe/Vienna").expect("zone"));
        out += &format!("[DoNotDisturb]\nUntil={}\n", until.strftime("%Y,%-m,%-d,%-H,%-M,%-S.0"));
    }
    out
}

/// What the two may say otherwise, on purpose: watchers get the text without what isn't allowed in it.
pub fn same(kde: &mut Side, line: &str) -> Result<String> {
    let Some((start, body)) = line.split_once("NotificationWatcher Notify ") else { return Ok(line.into()) };
    let mut body: Json = serde_json::from_str(body)?;
    let text = body[5].as_str().unwrap_or_default().to_owned();
    let clean: String = kde.eye.call(["test.Panel", "/Panel", ""], "Clean", &text)?.1.body().deserialize()?;
    body[5] = texts::page(&clean).into();
    Ok(format!("{start}{body}"))
}

pub struct Pair {
    pub kde: Side,
    pub ours: Side,
    pub now: i64,
    /// Which of its jobs ends first when a program ends is left to chance in KDE's. In ours, it's the oldest.
    pub is_leaving: bool,
    /// Which program has sent each notification last, and `GONE` if it has left
    pub senders: BTreeMap<u32, usize>,
}

const GONE: usize = usize::MAX;

impl Pair {
    pub fn new(prepare: &dyn Fn(&World) -> Result<()>) -> Result<Self> { Ok(Self { kde: Side::new(false, prepare)?, ours: Side::new(true, prepare)?, now: 1_800_000_000, is_leaving: false, senders: BTreeMap::new() }) }

    pub fn join(&mut self) -> Result<()> {
        for side in [&mut self.kde, &mut self.ours] {
            side.programs.push(Program::new(&side.world)?);
        }
        Ok(())
    }

    /// The program ends, and the others hear what that means.
    pub fn leave(&mut self, who: usize) -> Result<Vec<String>> {
        for side in [&mut self.kde, &mut self.ours] {
            let program = side.programs.remove(who);
            drop(program.all);
            program.bus.close()?;
        }
        for of in self.senders.values_mut().filter(|of| **of != GONE) {
            *of = if *of == who { GONE } else { *of - usize::from(*of > who) };
        }
        thread::sleep(Duration::from_millis(60));
        let (theirs, mine) = (self.kde.heard()?, self.ours.heard()?);
        self.is_leaving = true;
        let said = self.same(theirs, mine).with_context(|| format!("{who} leaves"));
        self.is_leaving = false;
        said
    }

    pub fn wait(&mut self, seconds: i64) -> Result<()> {
        self.now += seconds;
        self.kde.world.set_clock(self.now)?;
        self.ours.world.set_clock(self.now)
    }

    /// Both hear the same, and everybody must hear the same from both.
    pub fn say(&mut self, who: usize, to: [&str; 3], method: &str, what: &(impl Serialize + DynamicType)) -> Result<Vec<String>> {
        let (theirs, mine) = (self.kde.say(who, to, method, what)?, self.ours.say(who, to, method, what)?);
        self.same(theirs, mine).with_context(|| format!("{who} says {method}"))
    }

    pub fn same(&mut self, theirs: Vec<Vec<String>>, mine: Vec<Vec<String>>) -> Result<Vec<String>> {
        let mut clean = |all: Vec<Vec<String>>| all.into_iter().map(|l| l.iter().map(|l| same(&mut self.kde, l)).collect()).collect::<Result<Vec<Vec<String>>>>();
        let (mut theirs, mut mine) = (clean(theirs)?, clean(mine)?);
        // Whether jobs are shown and whether nobody wants to be disturbed have nothing to do with each other, and which
        // one a program hears first is left to chance. With a panel behind ours, the second one comes from there.
        for all in theirs.iter_mut().chain(&mut mine) {
            all.sort_by_key(|l| l.contains(" requiresJobTrackerChanged "));
        }
        for all in theirs.iter_mut().chain(&mut mine).filter(|_| self.is_leaving) {
            let (mut places, others): (Vec<_>, Vec<_>) = std::mem::take(all).into_iter().partition(|l| l.contains(" jobUrlsChanged "));
            let last = places.pop();
            *all = others.into_iter().chain(places.iter().map(|_| "Signal jobUrlsChanged".into())).chain(last).collect();
        }
        ensure!(theirs == mine, "KDE's\n  {}\nours\n  {}", theirs.iter().enumerate().map(|(i, l)| format!("{i}: {}", l.join("\n     "))).collect::<Vec<_>>().join("\n  "), mine.iter().enumerate().map(|(i, l)| format!("{i}: {}", l.join("\n     "))).collect::<Vec<_>>().join("\n  "));
        Ok(theirs.into_iter().flatten().collect())
    }

    pub fn act(&mut self, what: &str, id: u32, text: &str) -> Result<Vec<String>> {
        self.kde.act(what, id, text)?;
        self.ours.act(what, id, text)?;
        let (theirs, mine) = (self.kde.heard()?, self.ours.heard()?);
        self.same(theirs, mine).with_context(|| format!("somebody does {what} with {id}: {text}"))
    }

    /// The lists have the same in them.
    pub fn look(&mut self) -> Result<Rows> {
        let mut last = Vec::new();
        eventually("the same lists", || {
            let (mut theirs, mine) = (self.kde.rows()?, self.ours.rows()?);
            // KDE's only watches a program that has sent a new notification with buttons. One that has only changed a
            // notification can end, and its buttons stay there, although nobody is left who listens. Ours takes them away.
            for id in self.senders.iter().filter(|(_, of)| **of == GONE).map(|(id, _)| *id) {
                let key = format!("notice {id}");
                if let (Some(Json::Object(a)), Some(Json::Object(b))) = (theirs.get_mut(&key), mine.get(&key)) && b.get("actionNames") == Some(&json!([])) && b.get("hasDefaultAction") == Some(&json!(false)) && b.get("hasReplyAction") == Some(&json!(false)) {
                    for name in ["actionNames", "actionLabels", "hasDefaultAction", "hasReplyAction", "defaultActionLabel", "replyActionLabel", "configureActionLabel", "configurable"] {
                        if let Some(value) = b.get(name) {
                            a.insert(name.into(), value.clone());
                        }
                    }
                }
            }
            for (_, row) in theirs.iter_mut().filter(|(key, _)| key.starts_with("job")) {
                row.as_object_mut().context("no row")?.retain(|name, _| !NO_JOB_HAS.contains(&&**name));
            }
            last = differences(&theirs, &mine, &ASIDE);
            if let Some(key) = last.first().and_then(|d| theirs.keys().find(|k| d.starts_with(&format!("{k} ")))) {
                last.push(format!("KDE's {}\nours  {}", theirs[key], mine.get(key).unwrap_or(&Json::Null)));
            }
            Ok(last.is_empty().then_some(theirs))
        }).map_err(|e| {
            let is_quiet = |side: &mut Side| side.eye.call([SERVICE, NOTICES, "org.freedesktop.DBus.Properties"], "Get", &(SERVICE, "Inhibited")).ok().and_then(|a| told(&a.1));
            e.context(fs::read_to_string(self.ours.world.folder.join("config/plasmanotifyrc")).unwrap_or_default()).context(format!("quiet: KDE's {:?}, ours {:?}, at {}", is_quiet(&mut self.kde), is_quiet(&mut self.ours), self.now)).context(last.join("\n"))
        })
    }
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn same_server() -> Result<()> {
    hurry();
    const WORLDS: u64 = 12;
    const STEPS: usize = 120;
    let (steps, rows, heard) = (AtomicUsize::new(0), AtomicUsize::new(0), Heard::default());
    all_worlds(WORLDS, |world| {
        let mut random = random(100 + world);
        let settings = choices(&mut random, 1_800_000_000);
        let mut pair = Pair::new(&|world| {
            world.write("config/plasmanotifyrc", &settings)?;
            home(world)
        })?;
        for _ in 0..3 {
            pair.join()?;
        }
        let (mut ids, mut wishes) = (vec![0u32], Vec::<(u32, usize)>::new());
        let mut story = Vec::new();
        for step in 0..STEPS {
            let who = random.below(pair.kde.programs.len() as u64) as usize;
            let id = random.one(&ids);
            let on = [SERVICE, NOTICES, SERVICE];
            let manager = [SERVICE, NOTICES, "org.kde.NotificationManager"];
            let properties = [SERVICE, NOTICES, "org.freedesktop.DBus.Properties"];
            let said = match random.below(40) {
                0..=17 => {
                    let replaces = match random.below(6) {
                        0 | 1 => id,
                        2 if random.below(4) == 0 => 5000 + random.below(5) as u32,
                        _ => 0,
                    };
                    let buttons: Vec<_> = (0..random.below(5)).flat_map(|_| [random.one(&["default", "a", "b", "settings", "inline-reply", ""]), random.one(&["Open", "Stop", ""])]).collect();
                    let short = random.below(12) == 0;
                    let hints = hints(&mut random, replaces != 0);
                    let what = (random.one(&["App", "Mail", "test-game", ""]), replaces, random.one(&["", "mail-read", "/run/one.png", "file:///run/one.png", "/run/none.png"]), random.one(&["Title", "Another", ""]), random.one(&BODIES), buttons, hints.iter().map(|(k, v)| (*k, v)).collect::<BTreeMap<_, _>>(), if short { -59_900 } else { random.one(&[-1, 0, 5000]) });
                    story.push(format!("{who} Notify {what:?}"));
                    let mut said = pair.say(who, on, "Notify", &what);
                    // Some send the same twice.
                    if random.below(8) == 0 {
                        said = said.and_then(|first| Ok([first, pair.say(who, on, "Notify", &what)?].concat()));
                    }
                    if let Ok(said) = &said && let Some(id) = said.iter().find_map(|l| l.strip_prefix("yes: [")?.trim_end_matches(']').parse().ok()) {
                        ids.push(id);
                        pair.senders.insert(id, who);
                    }
                    if short {
                        // Until it is over
                        thread::sleep(Duration::from_millis(220));
                    }
                    said
                }
                18..=20 => {
                    let id = if random.below(8) == 0 { 7000 } else { id };
                    story.push(format!("{who} CloseNotification {id}"));
                    pair.say(who, on, "CloseNotification", &id)
                }
                21..=26 => {
                    let what = random.one(&["expire", "close", "invoke", "invoke", "invoke", "reply"]);
                    // Nobody can do "settings" with KDE's list, only open the settings, which would start a program.
                    let text = random.one(&["", "a", "b", "nothing"]);
                    story.push(format!("a person: {what} {id} {text}"));
                    // Who has ended can't be answered. See `Pair::look`.
                    if ["invoke", "reply"].contains(&what) && pair.senders.get(&id) == Some(&GONE) {
                        Ok(Vec::new())
                    } else {
                        pair.act(what, id, text)
                    }
                }
                27 => {
                    let said = pair.say(who, on, "Inhibit", &(random.one(&ENTRIES), "because", BTreeMap::<&str, Value>::new()));
                    wishes.extend(said.iter().flatten().find_map(|l| l.strip_prefix("yes: [")?.trim_end_matches(']').parse::<u32>().ok()).map(|cookie| (cookie, who)));
                    said
                }
                28 => {
                    let cookie = random.below(5) as u32;
                    // KDE's forgets a program as soon as one of its wishes ends. See better_than_kde.
                    let is_only = wishes.iter().find(|(c, _)| *c == cookie).is_none_or(|(_, of)| wishes.iter().filter(|(_, w)| w == of).count() == 1);
                    if is_only {
                        wishes.retain(|(c, _)| *c != cookie);
                        pair.say(who, on, "UnInhibit", &cookie)
                    } else {
                        Ok(Vec::new())
                    }
                }
                29 => pair.say(who, manager, "RegisterWatcher", &()),
                30 => pair.say(who, manager, "UnRegisterWatcher", &()),
                31 => pair.say(who, manager, "InvokeAction", &(id, "x")),
                32 => pair.say(who, on, "GetCapabilities", &()),
                33 => {
                    let what = (random.one(&[SERVICE, "", "org.none", "org.kde.NotificationManager", "org.freedesktop.DBus.Peer"]), random.one(&["Inhibited", "None"]));
                    let is_set = random.below(3) == 0;
                    let said = if is_set { pair.say(who, properties, "Set", &(what.0, what.1, Value::from(true))) } else { pair.say(who, properties, "Get", &what) };
                    said.with_context(|| format!("{what:?} {is_set}"))
                }
                34 => {
                    let what = random.one(&[SERVICE, "", "org.none", "org.kde.NotificationManager", "org.freedesktop.DBus.Peer"]);
                    pair.say(who, properties, "GetAll", &what).with_context(|| what)
                }
                35 => pair.say(who, [SERVICE, random.one(&[NOTICES, "/org", "/", "/none"]), random.one(&[SERVICE, "org.none", "", "org.kde.NotificationManager"])], random.one(&["CloseNotification", "None", "Notify"]), &"x"),
                36 => {
                    story.push(format!("{who} leaves"));
                    wishes.retain(|(_, w)| *w != who);
                    wishes.iter_mut().filter(|(_, w)| *w > who).for_each(|(_, w)| *w -= 1);
                    let said = pair.leave(who);
                    pair.join()?;
                    said
                }
                37 => {
                    let text = choices(&mut random, pair.now);
                    story.push(format!("settings {text:?}"));
                    pair.kde.change(&text, &["DoNotDisturb", "Notifications"])?;
                    pair.ours.change(&text, &["DoNotDisturb", "Notifications"])?;
                    thread::sleep(Duration::from_millis(80));
                    // KDE's test program only looks when it's asked.
                    pair.kde.rows()?;
                    let (theirs, mine) = (pair.kde.heard()?, pair.ours.heard()?);
                    pair.same(theirs, mine)
                }
                _ => {
                    let time = random.one(&[0, 1, 30]);
                    pair.wait(time)?;
                    Ok(Vec::new())
                }
            };
            let said = said.with_context(|| format!("world {world}, step {step}\n{}", story[story.len().saturating_sub(8)..].join("\n")))?;
            steps.fetch_add(1, Ordering::Relaxed);
            heard.add(&said);
            // KDE's forgets a closed one after a moment. Until then, it loses what comes with the same number.
            thread::sleep(Duration::from_millis(60));
            let seen = pair.look().with_context(|| format!("world {world}, step {step}\n{}", story[story.len().saturating_sub(8)..].join("\n")))?;
            rows.fetch_add(seen.len(), Ordering::Relaxed);
        }
        Ok(())
    })?;
    eprintln!("same_server: {steps:?} steps, {rows:?} rows, {:#?}", heard.0);
    Ok(())
}
