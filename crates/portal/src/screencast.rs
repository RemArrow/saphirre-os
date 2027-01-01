// SPDX-FileCopyrightText: 2018 Red Hat Inc
// SPDX-FileCopyrightText: 2018 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Programs that show the screen to others. Nothing is recorded before a person has said what, and nothing for longer than
//! the session of the program: whatever ends that also ends its connection to the compositor, see `recorder`. What somebody
//! has agreed to can be had again without a question, but only exactly that.
use crate::line::End;
use crate::questions::{Answer, CANCELLED, DONE, ERROR, KDE, Questions, Shape, Who, last_news};
use crate::recorder::{MONITOR, Names, Now, Recorder, Screen, VIRTUAL, WINDOW, Wish};
use crate::values::{Options, clean, flag, number};
use crate::{SESSION, answer, properties, sign, unknown};
use anyhow::{Result, ensure};
use async_channel::{Receiver, Sender};
use futures_lite::FutureExt;
use saphirre_kde::notify::{self, Event};
use saphirre_kde::plain::plain;
use saphirre_kde::text::{Texts, fill, html};
use saphirre_portal::restore::{self, Area, Kept};
use saphirre_portal::{Ask, Card, Reply, Share, What};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Message, Task};

pub const NAME: &str = "org.freedesktop.impl.portal.ScreenCast";
pub const NUMBERS: &[(&str, u32)] = &[("version", 6), ("AvailableSourceTypes", MONITOR | WINDOW | VIRTUAL), ("AvailableCursorModes", 7)];

/// What a virtual screen can have, in the order of KDE's
const SIZES: [[i32; 2]; 15] = [
    [1600, 1200], [1280, 1024], [1024, 768], [2560, 1600], [1920, 1200], [1280, 800], [5120, 2880], [3840, 2160], [3200, 1800], [2880, 1620], [2560, 1440], [1920, 1080], [1600, 900], [1368, 768],
    [1280, 720],
];
/// If nobody says something else
const SIZE: (i32, i32) = (1920, 1080);
/// Screens that are parts of a laptop
const INSIDE: [&str; 4] = ["LVDS", "IDP", "EDP", "LCD"];

/// The request, the session, the program, and options
pub type Begin = (OwnedObjectPath, OwnedObjectPath, String, Options);
/// The same with the window of the program
type Start = (OwnedObjectPath, OwnedObjectPath, String, String, Options);

/// What a program wants to have
#[derive(Clone, Debug, Default, PartialEq)]
struct Wanted {
    types: u32,
    multiple: bool,
    pointer: u32,
    /// Whether it wants to have the same again without a question, and for how long. The front half looks after that.
    keeps: u32,
    kept: Option<Kept>,
}

impl Wanted {
    fn read(options: &Options) -> Self {
        Self {
            types: Some(number(options, "types").unwrap_or_default() & (MONITOR | WINDOW | VIRTUAL)).filter(|t| *t != 0).unwrap_or(MONITOR),
            multiple: flag(options, "multiple") == Some(true),
            pointer: number(options, "cursor_mode").filter(|m| [1, 2, 4].contains(m)).unwrap_or_default(),
            keeps: number(options, "persist_mode").unwrap_or_default(),
            kept: options.get("restore_data").and_then(kept),
        }
    }
}

/// What somebody has agreed to before, if it's in the words of KDE's or ours
fn kept(data: &OwnedValue) -> Option<Kept> {
    let Value::Structure(all) = &**data else { return None };
    let [Value::Str(whose), Value::U32(version), Value::Value(content)] = all.fields() else { return None };
    if whose != restore::WHOSE || *version != restore::VERSION {
        return None;
    }
    Kept::read(&Vec::<u8>::try_from(content.try_clone().ok()?).ok()?)
}

struct Session {
    /// There can be another one of the same name later.
    number: u64,
    program: String,
    wanted: Wanted,
    /// When this end is gone, nobody waits any more for what somebody says in a window.
    _open: Sender<()>,
    over: Receiver<()>,
    running: Option<Running>,
}

struct Running {
    /// There can be another session of the same name later.
    number: u64,
    /// Ends all recordings at once.
    end: End,
    /// Waits until they are over.
    task: Task<()>,
}

#[derive(Clone)]
pub struct Screencast {
    bus: Connection,
    sessions: Arc<Mutex<HashMap<String, Session>>>,
}

fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A session that its program doesn't know about yet. If nobody waits for the answer any more, or if it's no, it's gone.
struct Begun {
    all: Screencast,
    path: String,
    number: u64,
}

impl Begun {
    /// From now on it stays, unless somebody has closed it meanwhile.
    fn stays(mut self) -> bool {
        let is_there = self.all.sessions().get(&self.path).is_some_and(|s| s.number == self.number);
        // No session is called that, so nothing goes with this.
        self.path.clear();
        is_there
    }
}

impl Drop for Begun {
    fn drop(&mut self) {
        let mut sessions = self.all.sessions();
        if sessions.get(&self.path).is_some_and(|s| s.number == self.number) {
            sessions.remove(&self.path);
        }
    }
}

fn nothing() -> Answer { (ERROR, HashMap::new()) }

impl Screencast {
    pub fn new(bus: &Connection) -> Self { Self { bus: bus.clone(), sessions: Arc::default() } }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Session>> { self.sessions.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn has(&self, path: &str) -> bool { self.sessions().contains_key(path) }

    /// `is_taken` says that somebody else has a session of this name.
    pub async fn call(&self, questions: &Questions, call: &Message, is_taken: impl Fn(&str) -> bool) -> Result<()> {
        let (header, body) = (call.header(), call.body());
        match header.member().map(|m| m.as_str()) {
            Some("CreateSession") if questions.begin(call, Shape::Results, |_, (_, path, program, _): Begin| self.clone().create(is_taken(path.as_str()), &path, program, works())) => Ok(()),
            Some("SelectSources") => {
                let Ok((_, path, _, options)) = body.deserialize::<(ObjectPath, ObjectPath, String, Options)>() else { return unknown(&self.bus, call).await };
                let is_there = self.sessions().get_mut(path.as_str()).map(|s| s.wanted = Wanted::read(&options)).is_some();
                answer(&self.bus, call, &(if is_there { DONE } else { ERROR }, Options::new())).await
            }
            Some("Start") if questions.begin(call, Shape::Results, |questions, (_, path, _, parent, options): Start| self.clone().start(questions, path, parent, options)) => Ok(()),
            _ => unknown(&self.bus, call).await,
        }
    }

    /// The same for a session
    pub async fn call_object(&self, call: &Message, path: &str) -> Result<()> {
        let header = call.header();
        if header.interface().is_some_and(|i| i == SESSION) && header.member().is_some_and(|m| m == "Close") {
            self.end(path, None).await?;
            return answer(&self.bus, call, &()).await;
        }
        properties(&self.bus, call, SESSION, &[("version", 2)]).await
    }

    /// Whoever passes on the wishes of programs is gone, and so are all sessions.
    pub fn forget(&self) { self.sessions().clear(); }

    /// First of all, nothing is recorded any more. With a number, this is only about the session with that recording.
    async fn end(&self, path: &str, number: Option<u64>) -> Result<()> {
        let session = {
            let mut sessions = self.sessions();
            let is_other = number.is_some_and(|n| sessions.get(path).and_then(|s| s.running.as_ref()).is_none_or(|r| r.number != n));
            if is_other { None } else { sessions.remove(path) }
        };
        let Some(session) = session else { return Ok(()) };
        if let Some(Running { end, task, .. }) = session.running {
            drop(end);
            // It may be the one that calls this.
            task.detach();
        }
        Ok(self.bus.emit_signal(None::<&str>, path, SESSION, "Closed", &()).await?)
    }

    /// The session is there at once, so that it can also be closed at once.
    fn create<W>(self, is_taken: bool, path: &ObjectPath, program: String, works: W) -> impl Future<Output = Result<Answer>> + Send + use<W>
    where
        W: Future<Output = bool> + Send,
    {
        let begun = (!is_taken && !self.has(path.as_str())).then(|| {
            let ((open, over), number) = (async_channel::bounded(1), next());
            self.sessions().insert(path.to_string(), Session { number, program: program.clone(), wanted: Wanted::read(&Options::new()), _open: open, over, running: None });
            Begun { all: self.clone(), path: path.to_string(), number }
        });
        async move {
            let Some(begun) = begun else { return Ok(nothing()) };
            if works.await {
                return Ok((if begun.stays() { DONE } else { CANCELLED }, HashMap::new()));
            }
            drop(begun);
            let who = Who::find(&program).await;
            let text = "The application <application>%1</application> tried to start a screen sharing session but screen sharing is not available on this system. Please ensure you are running a Wayland session with a compatible window manager such as KWin.";
            let text = plain(&who.words.get("@info", text).replace("application>", "b>"));
            self.complain(who.words.get("@title:window", "Screen Sharing Not Available"), fill(&text, &[&who.name]));
            Ok(nothing())
        }
    }

    /// Tells people why they don't get what they have just asked for.
    fn complain(&self, title: String, text: String) {
        let bus = self.bus.clone();
        self.bus.executor().spawn(async move {
            // It's a text of the compositor, and messages can have formatting.
            let words = notify::Words { title, text: html(&text), icon: "dialog-error".into(), ..notify::Words::default() };
            if let Err(e) = notify::ask(&bus, &Event::new(KDE, "screencastfailure"), words).await {
                eprintln!("nobody hears that a recording has failed: {e:#}");
            }
        }, "message").detach();
    }

    async fn start(self, questions: Questions, path: OwnedObjectPath, parent: String, options: Options) -> Result<Answer> {
        let found = self.sessions().get(path.as_str()).map(|s| (s.program.clone(), s.wanted.clone(), s.over.clone()));
        let Some((program, wanted, over)) = found else { return Ok(nothing()) };
        let over = async {
            let _: Result<(), _> = over.recv().await;
            Ok((CANCELLED, HashMap::new()))
        };
        over.or(self.record(&questions, path.as_str(), program, wanted, parent, options)).await
    }

    /// Whoever drops this also ends what has begun to be recorded.
    async fn record(&self, questions: &Questions, path: &str, program: String, wanted: Wanted, parent: String, options: Options) -> Result<Answer> {
        let mut recorder = Recorder::new().await?;
        if recorder.now().screens.is_empty() {
            return Ok(nothing());
        }
        let who = Who::find(&program).await;
        let again = wanted.kept.as_ref().and_then(|kept| find(kept, &program, &recorder.now()));
        let (wishes, keeps) = match again {
            Some(wishes) => (wishes, true),
            None => match choose(questions, &who, &wanted, &mut recorder, parent, &options).await? {
                Some(chosen) => chosen,
                None => return Ok((CANCELLED, HashMap::new())),
            },
        };
        // It has the titles of windows in it, so this is about the moment of the yes.
        let kept = keeps.then(|| keep(&wishes, &program, &recorder.now()));
        let text = if who.name.is_empty() { who.words.get("", "Virtual Output") } else { fill(&who.words.get("%1 is the application name", "Virtual Output (shared with %1)"), &[&who.name]) };
        let streams = match recorder.record(&wishes, wanted.pointer, &Names { id: format!("virtual-xdp-kde-{}", who.id), text }).await? {
            Ok(streams) => streams,
            Err(why) => {
                self.complain(who.words.get("", "Failed to start screencasting"), why);
                return Ok(nothing());
            }
        };
        let mut results = HashMap::from([("streams", Value::from(streams))]);
        if let Some(kept) = kept {
            results.insert("persist_mode", wanted.keeps.into());
            if wanted.keeps != 0 {
                results.insert("restore_data", (restore::WHOSE, restore::VERSION, Value::from(kept.write())).into());
            }
        }
        let (end, sign) = (recorder.end()?, words(&who, matches!(wishes[0], Wish::Window(_))));
        // From here on there is no waiting: the answer and the recordings belong together.
        let mut sessions = self.sessions();
        let Some(session) = sessions.get_mut(path) else { return Ok((CANCELLED, HashMap::new())) };
        let (me, path, number) = (self.clone(), path.to_owned(), next());
        let task = self.bus.executor().spawn(async move {
            let sign = async {
                if let Err(e) = sign::show(sign).await {
                    eprintln!("nobody sees that a program records the screen: {e:#}");
                    std::future::pending::<()>().await;
                }
            };
            recorder.watch().or(sign).await;
            if let Err(e) = me.end(&path, Some(number)).await {
                eprintln!("nobody hears that a recording is over: {e:#}");
            }
        }, "recording");
        session.running = Some(Running { number, end, task });
        Ok((DONE, results))
    }
}

/// Whether the compositor can record anything
async fn works() -> bool { Recorder::new().await.is_ok_and(|r| r.works()) }

/// What people see in the panel meanwhile. It takes signs in a name for formatting, even for pictures from somewhere.
fn words(who: &Who, is_window: bool) -> sign::Words {
    let text = fill(&who.words.get("@info:tooltip %1 the app that receives the screencast", "Sharing contents to %1"), &[&who.name]);
    sign::Words {
        id: KDE.into(),
        title: who.words.get("SNI title that indicates there's a process seeing our windows or screens", "Screen casting"),
        text: if text.contains('<') { html(&text) } else { text },
        icon: "media-record",
        mark: if is_window { "window" } else { "monitor" },
        end: who.words.get("@action:inmenu stops screen/window sharing", "End"),
        program: who.id.clone(),
        quiet: sign::is_quiet().then(|| who.words.get("Do not disturb mode is enabled because...", "Screen sharing in progress")),
    }
}

/// Which screen this is, wherever it is plugged in
fn mark(screen: &Screen) -> String { if screen.maker.is_empty() && screen.model.is_empty() { screen.name.clone() } else { format!("{}\n{}", screen.maker, screen.model) } }

fn place(screen: &Screen) -> String { format!("{}x{}", screen.area.x, screen.area.y) }

/// What there is to know the next time
fn keep(wishes: &[Wish], program: &str, now: &Now) -> Kept {
    let mut kept = Kept { program: Some(program.into()), ..Kept::default() };
    let mut marks = Vec::new();
    for wish in wishes {
        match wish {
            Wish::Screen(name) => {
                for screen in now.screens.iter().filter(|s| s.name == *name) {
                    kept.outputs.push(place(screen));
                    marks.push(mark(screen));
                }
            }
            Wish::Workspace => {
                kept.outputs.push(restore::WORKSPACE.into());
                marks.extend(now.screens.iter().map(mark));
            }
            Wish::Region(area) => {
                kept.outputs.push(restore::REGION.into());
                kept.region = Some(*area);
                marks.extend(now.screens.iter().filter(|s| s.area.touches(area)).map(mark));
            }
            Wish::Virtual(width, height) => {
                kept.outputs.push(restore::VIRTUAL.into());
                kept.size = Some((*width, *height));
            }
            Wish::Window(id) => kept.windows.extend(now.windows.iter().find(|w| w.id == *id).map(|w| (w.program.clone(), w.title.clone()))),
        }
    }
    marks.sort();
    kept.screens = Some(marks);
    kept
}

/// The same again, if all of it is there, and if it's clear what it is. Everything else is a question.
fn find(kept: &Kept, program: &str, now: &Now) -> Option<Vec<Wish>> {
    let mut wishes = Vec::new();
    for output in &kept.outputs {
        wishes.push(match &**output {
            restore::WORKSPACE => Wish::Workspace,
            restore::REGION => Wish::Region(kept.region?),
            restore::VIRTUAL => kept.size.map_or(Wish::Virtual(SIZE.0, SIZE.1), |(w, h)| Wish::Virtual(w, h)),
            other => Wish::Screen(now.screens.iter().find(|s| place(s) == *other)?.name.clone()),
        });
    }
    for (program, title) in &kept.windows {
        let same: Vec<_> = now.windows.iter().filter(|w| w.program == *program && w.title == *title).map(|w| Wish::Window(w.id.clone())).collect();
        // One of several with the same title could be another one.
        if same.len() != kept.windows.iter().filter(|(p, t)| p == program && t == title).count() {
            return None;
        }
        wishes.push(same.into_iter().find(|w| !wishes.contains(w))?);
    }
    let is_twice = wishes.iter().enumerate().any(|(i, w)| wishes[..i].contains(w));
    let is_same = kept.program.as_ref().is_none_or(|p| p == program) && (kept.screens.is_none() || kept.screens == keep(&wishes, program, now).screens);
    (!wishes.is_empty() && !is_twice && is_same && wishes.iter().all(|w| now.has(w))).then_some(wishes)
}

fn title(screen: &Screen, words: &Texts) -> String {
    if INSIDE.iter().any(|start| screen.name.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start))) {
        words.get("", "Laptop screen")
    } else if screen.maker.is_empty() {
        screen.name.clone()
    } else {
        [&*screen.maker, &screen.model, &format!("({})", screen.name)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

/// Everything that a program of this kind can have, with what it means
fn cards(types: u32, now: &Now, words: &Texts) -> Vec<(Card, Wish)> {
    let mut all = Vec::new();
    let screens = &now.screens;
    let mut more = |id: &str, name: &str, text: &str, icon: &str, wish: Wish| all.push((Card { id: id.into(), name: words.get("", name), more: words.get("@info", text), icon: icon.into(), ..Card::default() }, wish));
    if types & (MONITOR | VIRTUAL) != 0 {
        if types & MONITOR != 0 {
            if screens.len() > 1 {
                more(restore::WORKSPACE, "Share full Workspace", "Share the entire workspace across all screens", "preferences-desktop-display-randr-symbolic", Wish::Workspace);
            }
            more(restore::REGION, "Share region", "Crops a specific area of your screens", "transform-crop-symbolic", Wish::Region(Area::default()));
        }
        more(restore::VIRTUAL, "Share virtual screen", "Create a virtual screen, then share", "window-duplicate-symbolic", Wish::Virtual(SIZE.0, SIZE.1));
    }
    if types & MONITOR != 0 {
        let share = words.get("@title %1 refers to a screen name", "Share “%1”");
        let cards = screens.iter().map(|s| {
            let icon = if INSIDE.iter().any(|start| s.name.to_ascii_uppercase().starts_with(start)) { "computer-laptop-symbolic" } else { "monitor-symbolic" };
            let label = clean(&title(s, words));
            (Card { id: format!("screen {}", s.name), name: fill(&share, &[&label]), label, icon: icon.into(), screen: s.name.clone(), on: vec![s.name.clone()], ..Card::default() }, Wish::Screen(s.name.clone()))
        }).collect::<Vec<_>>();
        all.splice(0..0, cards);
    }
    if types & WINDOW != 0 {
        all.extend(now.windows.iter().map(|w| {
            let on = screens.iter().filter(|s| s.area.touches(&w.area)).map(|s| s.name.clone()).collect();
            (Card { id: format!("window {}", w.id), name: clean(&w.title), icon: w.icon.clone(), window: w.id.clone(), on, ..Card::default() }, Wish::Window(w.id.clone()))
        }));
    }
    all
}

/// What somebody has chosen, if it can be had: the window only knows what there was a moment ago.
fn chosen(reply: &Reply, multiple: bool, now: &[(Card, Wish)]) -> Result<Vec<Wish>> {
    ensure!(!reply.shared.is_empty() && (multiple || reply.shared.len() == 1), "the window says yes to {} things", reply.shared.len());
    let mut wishes = Vec::new();
    for id in &reply.shared {
        let Some((_, wish)) = now.iter().find(|(card, _)| card.id == *id) else { anyhow::bail!("{id} is gone") };
        let wish = match wish {
            Wish::Region(_) => Wish::Region(Area { x: reply.area[0], y: reply.area[1], width: reply.area[2], height: reply.area[3] }),
            Wish::Virtual(..) => {
                ensure!(SIZES.contains(&reply.size), "an odd size: {:?}", reply.size);
                Wish::Virtual(reply.size[0], reply.size[1])
            }
            other => other.clone(),
        };
        ensure!(!wishes.contains(&wish), "{id} twice");
        wishes.push(wish);
    }
    Ok(wishes)
}

fn only_cards(all: Vec<(Card, Wish)>) -> Vec<Card> { all.into_iter().map(|(card, _)| card).collect() }

/// Asks a person what this program may see. Nothing if nobody agrees.
async fn choose(questions: &Questions, who: &Who, wanted: &Wanted, recorder: &mut Recorder, parent: String, options: &Options) -> Result<Option<(Vec<Wish>, bool)>> {
    // With many questions, that can take long. The window has what is there when it opens, not what was there before.
    let changes = async {
        loop {
            recorder.next().await?;
        }
    };
    let _turn = async { anyhow::Ok(questions.turn(&who.id).await) }.or(changes).await?;
    let mut shown = only_cards(cards(wanted.types, &recorder.now(), &who.words));
    let (news, changes) = last_news();
    let window = questions.show(ask(who, wanted, shown.clone(), parent, options), changes);
    let follow = async {
        loop {
            recorder.next().await?;
            let now = only_cards(cards(wanted.types, &recorder.now(), &who.words));
            if now != shown {
                let mut line = serde_json::to_vec(&now)?;
                line.push(b'\n');
                let _ = news.force_send(line);
                shown = now;
            }
        }
    };
    let reply = window.or(follow).await?;
    if !reply.yes {
        return Ok(None);
    }
    let wishes = chosen(&reply, wanted.multiple, &cards(wanted.types, &recorder.now(), &who.words))?;
    ensure!(wishes.iter().all(|w| recorder.now().has(w)), "something is gone: {wishes:?}");
    // Without a wish for it, nobody was asked about the next time either.
    Ok(Some((wishes, reply.remembers || wanted.keeps == 0)))
}

fn question(who: &Who, wanted: &Wanted, cards: usize) -> String {
    let [named, unknown] = match (wanted.types, cards, wanted.multiple) {
        (MONITOR, 1, _) => ["Share this screen with %1?", "Share this screen with an unidentifiable application?"],
        (MONITOR, _, true) => ["Choose screens to share with %1:", "Choose screens to share with an unidentifiable application:"],
        (MONITOR, _, false) => ["Choose a screen to share with %1:", "Choose a screen to share with an unidentifiable application:"],
        (WINDOW, 1, _) => ["Share this window with %1?", "Share this window with an unidentifiable application?"],
        (WINDOW, _, true) => ["Choose windows to share with %1:", "Choose windows to share with an unidentifiable application:"],
        (WINDOW, _, false) => ["Choose a window to share with %1:", "Choose a window to share with an unidentifiable application:"],
        (VIRTUAL, ..) => ["Create a new virtual display to share with %1:", "Create a new virtual display to share with an unidentifiable application:"],
        _ => ["Choose what to share with %1:", "Choose what to share with an unidentifiable application:"],
    };
    who.question(["", named], ["", unknown])
}

fn ask(who: &Who, wanted: &Wanted, cards: Vec<Card>, parent: String, options: &Options) -> Ask {
    let word = |context, text| who.words.get(context, text);
    let help = |all: &[(&'static str, &'static str, &'static str)]| all.iter().map(|(what, kind, how)| (word("", what), word(kind, how))).collect();
    let cancel = ("Cancel:", "Keyboard action", "Escape");
    Ask {
        title: word("@title:window", "Screen Sharing Requested"),
        text: question(who, wanted, cards.len()),
        icon: "video-display".into(),
        yes: word("", "Share"),
        program: if who.id.is_empty() { word("@info:usagetip", "Only share anything if you know which application made the request.") } else { who.id.clone() },
        what: What::Share(Share {
            cards,
            multiple: wanted.multiple,
            windows: word("@label separator line label between screen selection and window selection", "Windows"),
            remember: if wanted.keeps == 0 { String::new() } else { word("@option:check", "Allow the application to do this without asking next time") },
            size: word("@label:listbox size of a screen, width($1) x height($2", "Resolution:"),
            sizes: SIZES.map(|[w, h]| (fill(&word("size of a screen, width($1) x height($2)", "%1 × %2"), &[&w.to_string(), &h.to_string()]), [w, h])).into(),
            help: [
                help(&[("Create selection:", "Mouse action", "Left-click and drag"), cancel]),
                help(&[("Start streaming:", "Mouse action", "Release left-click"), ("Clear selection:", "Mouse action", "Right-click"), cancel]),
            ],
        }),
        ..who.ask(parent, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::Window;
    use saphirre_kde::service;
    use saphirre_kde::testing::{World, limit};
    use std::future::{pending, ready};
    use std::time::Duration;

    fn screen(name: &str, model: &str, x: i32) -> Screen { Screen { name: name.into(), maker: "Maker".into(), model: model.into(), area: Area { x, y: 0, width: 1000, height: 800 } } }

    fn window(id: &str, program: &str, title: &str) -> Window { Window { id: id.into(), program: program.into(), title: title.into(), area: Area { x: 900, y: 0, width: 200, height: 200 }, ..Window::default() } }

    fn now() -> Now { Now { screens: vec![screen("eDP-1", "Small", 0), screen("DP-1", "Large", 1000)], windows: vec![window("1", "org.a", "One"), window("2", "org.a", "Two"), window("3", "org.b", "One")] } }

    fn options(all: &[(&str, Value)]) -> Options { all.iter().map(|(k, v)| ((*k).into(), v.try_to_owned().expect("value"))).collect() }

    #[test]
    fn odd_wishes_are_the_smallest_ones() {
        let usual = Wanted { types: MONITOR, ..Wanted::default() };
        assert_eq!(Wanted::read(&Options::new()), usual);
        let odd = options(&[("types", "7".into()), ("multiple", 1u32.into()), ("cursor_mode", 3u32.into()), ("persist_mode", "2".into()), ("restore_data", "KDE".into())]);
        assert_eq!(Wanted::read(&odd), usual);
        assert_eq!(Wanted::read(&options(&[("types", 8u32.into()), ("cursor_mode", 8u32.into())])), usual);
        let all = options(&[("types", 0xffu32.into()), ("multiple", true.into()), ("cursor_mode", 4u32.into()), ("persist_mode", 1u32.into())]);
        assert_eq!(Wanted::read(&all), Wanted { types: 7, multiple: true, pointer: 4, keeps: 1, kept: None });
    }

    /// The compositor can take its time, and nobody has to wait for it.
    #[test]
    fn a_session_without_an_answer_is_gone() {
        limit(Duration::from_mins(1));
        let world = World::new("UTC").unwrap();
        service::run(async {
            let bus = zbus::connection::Builder::address(&*world.session.address)?.internal_executor(false).build().await?;
            let (all, questions) = (Screencast::new(&bus), Questions::new(&bus));
            let (request, path) = (OwnedObjectPath::try_from("/request")?, OwnedObjectPath::try_from("/session")?);
            let name = || "org.example.A".to_owned();
            service::drive(&bus, async {
                // The program takes its question back.
                let call = Message::method_call("/", "CreateSession")?.build(&(&request, &path, name(), Options::new()))?;
                assert!(questions.begin(&call, Shape::Results, |_, (_, path, program, _): Begin| all.clone().create(false, &path, program, pending())));
                assert!(all.has("/session"));
                assert!(questions.close("/request"));
                while all.has("/session") {
                    async_io::Timer::after(Duration::from_millis(5)).await;
                }
                // Somebody closes it meanwhile, and then there is another one of this name. What the first one finds isn't about that.
                for finds in [true, false] {
                    let (say, hears) = async_channel::bounded(1);
                    let first = all.clone().create(false, &path, name(), async move { hears.recv().await == Ok(true) });
                    all.end("/session", None).await?;
                    let second = all.clone().create(false, &path, name(), ready(true));
                    say.send(finds).await?;
                    assert_eq!(first.await?.0, if finds { CANCELLED } else { ERROR });
                    assert!(all.has("/session"));
                    assert_eq!(second.await?.0, DONE);
                    // It's still taken.
                    assert_eq!(all.clone().create(false, &path, name(), ready(true)).await?.0, ERROR);
                    assert!(all.has("/session"));
                    all.end("/session", None).await?;
                }
                assert_eq!(all.clone().create(false, &path, name(), ready(false)).await?.0, ERROR);
                assert!(!all.has("/session"));
                Ok(())
            }).await
        }).unwrap();
    }

    #[test]
    fn only_our_words_are_read() {
        let content = Kept { outputs: vec!["0x0".into()], ..Kept::default() }.write();
        let data = |whose: &str, version: u32, content: Vec<u8>| Value::from((whose, version, Value::from(content))).try_into().expect("data");
        assert_eq!(kept(&data("KDE", 1, content.clone())).map(|k| k.outputs), Some(vec!["0x0".to_owned()]));
        for data in [data("GNOME", 1, content.clone()), data("KDE", 2, content.clone()), data("KDE", 0, content.clone()), data("KDE", 1, content[..content.len() - 1].into()), data("KDE", 1, Vec::new())] {
            assert_eq!(kept(&data), None);
        }
    }

    #[test]
    fn the_same_comes_again_without_a_question() {
        let now = now();
        let area = Area { x: 10, y: 10, width: 100, height: 50 };
        let all = [
            vec![Wish::Screen("DP-1".into())], vec![Wish::Screen("DP-1".into()), Wish::Screen("eDP-1".into())], vec![Wish::Workspace], vec![Wish::Region(area)], vec![Wish::Virtual(1280, 720)],
            vec![Wish::Window("2".into())], vec![Wish::Screen("eDP-1".into()), Wish::Window("1".into()), Wish::Window("3".into())],
        ];
        for wishes in all {
            let kept = Kept::read(&keep(&wishes, "org.me", &now).write()).expect("readable");
            assert_eq!(find(&kept, "org.me", &now), Some(wishes.clone()));
            // Another program has got hold of it.
            assert_eq!(find(&kept, "org.other", &now), None);
        }
        assert_eq!(find(&Kept::default(), "org.me", &now), None);
    }

    #[test]
    fn anything_else_is_a_question() {
        let first = now();
        let kept = |wish: Wish| keep(&[wish], "org.me", &first);
        let changed = |how: &dyn Fn(&mut Now)| { let mut now = now(); how(&mut now); now };
        let is_asked = |kept: &Kept, now: &Now| find(kept, "org.me", now).is_none();
        // Another screen in the same place, or the same one gone
        let screen_kept = kept(Wish::Screen("DP-1".into()));
        assert!(is_asked(&screen_kept, &changed(&|n| n.screens[1].model = "Other".into())));
        assert!(is_asked(&screen_kept, &changed(&|n| drop(n.screens.pop()))));
        assert!(!is_asked(&screen_kept, &changed(&|n| n.screens[1].name = "HDMI-A-1".into())));
        // One more screen that nobody has agreed to
        assert!(is_asked(&kept(Wish::Workspace), &changed(&|n| n.screens.push(screen("DP-2", "New", 2000)))));
        let area = Area { x: 900, y: 0, width: 200, height: 100 };
        assert!(is_asked(&kept(Wish::Region(area)), &changed(&|n| n.screens[1].model = "Other".into())));
        assert!(is_asked(&kept(Wish::Region(area)), &changed(&|n| drop(n.screens.pop()))));
        // A window that is gone, has another title, belongs to another program, or could be one of two
        let window_kept = kept(Wish::Window("1".into()));
        assert!(is_asked(&window_kept, &changed(&|n| drop(n.windows.remove(0)))));
        assert!(is_asked(&window_kept, &changed(&|n| n.windows[0].title = "One!".into())));
        assert!(is_asked(&window_kept, &changed(&|n| n.windows[0].program = "org.c".into())));
        assert!(is_asked(&window_kept, &changed(&|n| n.windows[1].title = "One".into())));
        // One of several is gone.
        let both = keep(&[Wish::Window("1".into()), Wish::Screen("eDP-1".into())], "org.me", &first);
        assert!(is_asked(&both, &changed(&|n| drop(n.windows.remove(0)))));
        // Somebody has made it up.
        let twice = Kept { outputs: vec!["0x0".into(), "0x0".into()], ..Kept::default() };
        assert!(is_asked(&twice, &first));
        assert!(is_asked(&Kept { outputs: vec![restore::REGION.into()], ..Kept::default() }, &first));
        for (region, size) in [((0, 0, 0, 0), (0, 0)), ((-5, 0, 10, 10), (-1, 5)), ((0, 0, i32::MAX, i32::MAX), (i32::MAX, 1))] {
            let region = Area { x: region.0, y: region.1, width: region.2, height: region.3 };
            assert!(is_asked(&Kept { outputs: vec![restore::REGION.into()], region: Some(region), ..Kept::default() }, &first));
            assert!(is_asked(&Kept { outputs: vec![restore::VIRTUAL.into()], size: Some(size), ..Kept::default() }, &first));
        }
    }

    #[test]
    fn a_window_cant_say_yes_to_what_it_didnt_show() {
        let words = Texts::load("nothing");
        let all = cards(MONITOR, &now(), &words);
        let reply = |shared: &[&str]| Reply { yes: true, shared: shared.iter().map(|s| (*s).to_owned()).collect(), size: [1280, 720], area: [1, 2, 3, 4], ..Reply::default() };
        assert_eq!(chosen(&reply(&["screen DP-1"]), false, &all).ok(), Some(vec![Wish::Screen("DP-1".into())]));
        assert_eq!(chosen(&reply(&[restore::REGION]), false, &all).ok(), Some(vec![Wish::Region(Area { x: 1, y: 2, width: 3, height: 4 })]));
        assert_eq!(chosen(&reply(&[restore::VIRTUAL]), false, &all).ok(), Some(vec![Wish::Virtual(1280, 720)]));
        assert_eq!(chosen(&reply(&["screen DP-1", "screen eDP-1"]), true, &all).map(|w| w.len()).ok(), Some(2));
        for (shared, multiple) in [(&[][..], true), (&["screen DP-1", "screen eDP-1"], false), (&["window 1"], false), (&["screen DP-9"], false), (&["screen DP-1", "screen DP-1"], true)] {
            assert!(chosen(&reply(shared), multiple, &all).is_err(), "{shared:?}");
        }
        assert!(chosen(&Reply { size: [1, 1], ..reply(&[restore::VIRTUAL]) }, false, &all).is_err());
    }

    #[test]
    fn everything_has_a_card() {
        let ids = |types| only_cards(cards(types, &now(), &Texts::load("nothing"))).into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(MONITOR), ["screen eDP-1", "screen DP-1", restore::WORKSPACE, restore::REGION, restore::VIRTUAL]);
        assert_eq!(ids(VIRTUAL), [restore::VIRTUAL]);
        assert_eq!(ids(WINDOW), ["window 1", "window 2", "window 3"]);
        let all = only_cards(cards(7, &now(), &Texts::load("nothing")));
        assert_eq!((all.len(), &*all[0].name, &*all[1].name), (8, "Share “Laptop screen”", "Share “Maker Large (DP-1)”"));
        assert_eq!(all[5].on, ["eDP-1", "DP-1"]);
        let one = Now { screens: vec![screen("DP-1", "Large", 0)], ..Now::default() };
        assert!(cards(7, &one, &Texts::load("nothing")).iter().all(|c| c.1 != Wish::Workspace));
    }
}
