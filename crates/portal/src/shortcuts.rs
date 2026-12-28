// SPDX-FileCopyrightText: 2022 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Keys that work for a program although another window is in front. The program says what they are for, and a person picks
//! the keys. The compositor has the list, which people can change in the settings: what a program finds there it may have
//! without another question, and nothing else.
use crate::questions::{Answer, CANCELLED, DONE, ERROR, KDE, Questions, Shape, Who};
use crate::values::{Options, clean, text};
use crate::{PATH, SESSION, answer, properties, unknown};
use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use futures_lite::{FutureExt, StreamExt, stream};
use saphirre_kde::key_names::{KeyNames, Steps};
use saphirre_kde::keys::{self, Action, Known, Move};
use saphirre_kde::plain::plain;
use saphirre_kde::text::{Texts, fill};
use saphirre_portal::{Ask, Reply, Shortcuts as Shown, What};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};
use zbus::{Connection, Message};

pub const NAME: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
pub const VERSION: u32 = 2;

const TAKEN: &str = "The shortcut is already assigned to the action <interface>%1</interface> of <application>%2</application>. Re-enter it here to override that action.";
const USUAL: &str = "The shortcut is already assigned to the <interface>%1</interface> standard action.";
const SEVERAL: &str = "The shortcut is assigned to multiple actions (<interface>%1</interface>)";
/// Shows a page of the settings.
const OPENS_SETTINGS: &str = "plasma-open-settings";

/// What a program sends: the request, the session, the shortcuts, its window, and options
type Bind = (OwnedObjectPath, OwnedObjectPath, Vec<(String, Options)>, String, Options);

/// A shortcut that a program wants
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    id: String,
    text: String,
    trigger: String,
}

/// In the order of their names, each once, and only those that say what they are for
fn wanted(all: Vec<(String, Options)>) -> Vec<Wanted> {
    let all = all.into_iter().rev().map(|(id, o)| (id.clone(), Wanted { id, text: text(&o, "description").unwrap_or_default(), trigger: text(&o, "preferred_trigger").unwrap_or_default() }));
    // The first one of several counts, which is the last one here.
    all.collect::<BTreeMap<_, _>>().into_values().filter(|w| !w.id.is_empty() && !clean(&w.text).is_empty()).collect()
}

/// One that a program has: what it's for, and its keys
struct Shortcut {
    text: String,
    keys: Vec<Steps>,
}

/// What a person has to decide about
struct Open {
    /// Who asks, and what the service calls it if it has other keys already
    program: String,
    others: String,
    asked: Vec<Wanted>,
}

/// What a question gets to hear
enum Step {
    Ask(Open),
    Over(Answer),
}

struct Session {
    program: String,
    /// The program for the service, and its name for people
    component: String,
    name: String,
    all: BTreeMap<String, Shortcut>,
    /// Those that work because this session wants them
    bound: BTreeSet<String>,
    questions: Vec<Sender<Step>>,
    /// Listens for as long as the session is there.
    _news: zbus::Task<()>,
}

impl Session {
    fn action(&self, id: &str, text: &str) -> Action { [self.component.clone(), id.into(), self.name.clone(), clean(text)] }

    /// The way that programs read it
    fn describe(&self) -> Vec<(String, HashMap<&'static str, Value<'static>>)> {
        let (names, between) = (KeyNames::load(), Texts::load(KDE).get("", ", "));
        self.all.iter().map(|(id, s)| {
            let keys = s.keys.iter().map(|k| names.say(k)).collect::<Vec<_>>().join(&between);
            (id.clone(), HashMap::from([("description", s.text.clone().into()), ("trigger_description", keys.into())]))
        }).collect()
    }

    fn results(&self) -> Answer { (DONE, HashMap::from([("shortcuts", self.describe().into())])) }
}

enum Job {
    Create(Message, String, String),
    List(Message, String),
    Bind(String, Vec<Wanted>, Sender<Step>),
    /// A person has seen this question about these, and has said something.
    Decided { session: String, all: Vec<Wanted>, asked: Vec<Wanted>, reply: Box<Reply>, question: Sender<Step> },
    /// Shows the program in the settings, with what lets the window come to the front.
    Configure(String, String),
    Close(Message, String),
    Forget,
    /// Somebody presses keys, or lets them go.
    Moved(String, String, Move, i64),
    Changed(String, (String, String, Vec<Steps>)),
    /// The compositor has started again.
    Forgotten(String),
}

/// The door to everything here. Jobs are done one after the other, and nobody else waits for them.
#[derive(Clone)]
pub struct Shortcuts {
    bus: Connection,
    jobs: Sender<Job>,
    open: Arc<Mutex<BTreeSet<String>>>,
}

impl Shortcuts {
    pub fn new(bus: &Connection) -> (Self, Work) {
        let (jobs, all) = async_channel::unbounded();
        let me = Self { bus: bus.clone(), jobs, open: Arc::default() };
        (me.clone(), Work { door: me, jobs: all, sessions: BTreeMap::new() })
    }

    fn open(&self) -> MutexGuard<'_, BTreeSet<String>> { self.open.lock().unwrap_or_else(PoisonError::into_inner) }

    pub fn has(&self, path: &str) -> bool { self.open().contains(path) }

    fn add(&self, job: Job) { drop(self.jobs.try_send(job)); }

    pub async fn call(&self, questions: &Questions, call: &Message) -> Result<()> {
        let (header, body) = (call.header(), call.body());
        match header.member().map(|m| m.as_str()) {
            Some("CreateSession") => {
                let Ok((_, session, program, _)) = body.deserialize::<(ObjectPath, ObjectPath, String, Options)>() else { return unknown(&self.bus, call).await };
                let is_new = self.open().insert(session.to_string());
                if !is_new {
                    return answer(&self.bus, call, &(ERROR, Options::new())).await;
                }
                self.add(Job::Create(call.clone(), session.to_string(), program));
            }
            Some("ListShortcuts") => {
                let Ok((_, session)) = body.deserialize::<(ObjectPath, ObjectPath)>() else { return unknown(&self.bus, call).await };
                self.add(Job::List(call.clone(), session.to_string()));
            }
            Some("BindShortcuts") if questions.begin(call, Shape::Results, |questions, what| self.clone().bind(questions, what)) => {}
            Some("ConfigureShortcuts") => {
                let Ok((session, _, options)) = body.deserialize::<(ObjectPath, &str, Options)>() else { return unknown(&self.bus, call).await };
                self.add(Job::Configure(session.to_string(), text(&options, "activation_token").unwrap_or_default()));
                return answer(&self.bus, call, &()).await;
            }
            _ => return unknown(&self.bus, call).await,
        }
        Ok(())
    }

    /// The same for a session
    pub async fn call_object(&self, call: &Message, path: &str) -> Result<()> {
        let header = call.header();
        if header.interface().is_some_and(|i| i == SESSION) && header.member().is_some_and(|m| m == "Close") {
            self.open().remove(path);
            self.add(Job::Close(call.clone(), path.into()));
            return Ok(());
        }
        properties(&self.bus, call, SESSION, &[("version", 2)]).await
    }

    /// Whoever passes on the wishes of programs is gone, and so are all sessions.
    pub fn forget(&self) {
        self.open().clear();
        self.add(Job::Forget);
    }

    /// It has its place among the jobs at once, not only when somebody waits for the answer.
    fn bind(self, questions: Questions, (_, session, all, parent, options): Bind) -> impl Future<Output = Result<Answer>> + Send + use<> {
        let (session, all) = (session.to_string(), wanted(all));
        let (question, steps) = async_channel::unbounded();
        self.add(Job::Bind(session.clone(), all.clone(), question));
        async move {
            let open = match steps.recv().await? {
                Step::Over(answer) => return Ok(answer),
                Step::Ask(open) => open,
            };
            let who = Who::find(&open.program).await;
            let window = async { questions.ask(ask(&who, &open, parent, &options)).await.map(Ok) };
            // The session can end while the window is open.
            let over = async { Ok(Err(steps.recv().await?)) };
            let reply = match over.or(window).await? {
                Ok(reply) => reply,
                Err(step) => return over_with(step),
            };
            let (question, steps) = async_channel::unbounded();
            self.add(Job::Decided { session, all, asked: open.asked, reply: Box::new(reply), question });
            over_with(steps.recv().await?)
        }
    }
}

fn over_with(step: Step) -> Result<Answer> { if let Step::Over(answer) = step { Ok(answer) } else { bail!("asked twice") } }

fn ask(who: &Who, open: &Open, parent: String, options: &Options) -> Ask {
    let count = open.asked.len() as u64;
    let text = if who.name.is_empty() {
        let [one, many] = ["An unidentifiable application wants to register the following shortcut.", "An unidentifiable application wants to register the following %1 shortcuts."];
        who.words.count("@info", one, many, count)
    } else {
        who.words.count("@info %2 is the name of the application", "%2 wants to register the following shortcut:", "%2 wants to register the following %1 shortcuts:", count)
    };
    let word = |context, text| who.words.get(context, text);
    Ask {
        title: word("@title:window", "Global Shortcuts Requested"),
        text: fill(&text, &[&count.to_string(), &who.name]),
        icon: "preferences-desktop-keyboard-shortcut".into(),
        what: What::Shortcuts(Shown {
            all: open.asked.iter().map(|w| (clean(&w.text), w.trigger.clone())).collect(),
            program: open.others.clone(),
            others: word("@action:button", "See Other Shortcuts…"),
            others_hint: word("@info:tooltip", "View other shortcuts registered by this application"),
            taken: plain(&word("@info:tooltip", TAKEN).replace("interface>", "b>").replace("application>", "b>")),
            usual: plain(&word("@info:tooltip", USUAL).replace("interface>", "b>")),
            several: plain(&word("@info:tooltip %1 is a list of actions", SEVERAL).replace("interface>", "b>")),
        }),
        ..who.ask(parent, options)
    }
}

/// Does the jobs.
pub struct Work {
    door: Shortcuts,
    jobs: Receiver<Job>,
    sessions: BTreeMap<String, Session>,
}

impl Work {
    pub async fn run(mut self) -> Result<()> {
        loop {
            let job = self.jobs.recv().await?;
            if let Err(e) = self.work_on(job).await {
                eprintln!("shortcuts of a program go wrong: {e:#}");
            }
        }
    }

    async fn work_on(&mut self, job: Job) -> Result<()> {
        let bus = self.door.bus.clone();
        match job {
            Job::Create(call, path, program) => {
                let session = Session::new(&self.door, &path, program).await;
                let number = if session.is_ok() { DONE } else { ERROR };
                match session {
                    Ok(session) => drop(self.sessions.insert(path, session)),
                    Err(_) => drop(self.door.open().remove(&path)),
                }
                answer(&bus, &call, &(number, Options::new())).await
            }
            Job::List(call, path) => answer(&bus, &call, &self.sessions.get(&path).map_or_else(nothing, Session::results)).await,
            Job::Bind(path, all, question) => {
                let step = self.begin(&path, all, &question).await;
                let (step, problem) = step.map_or_else(|e| (Step::Over(nothing()), Err(e)), |s| (s, Ok(())));
                let _ = question.try_send(step);
                problem
            }
            // Nobody waits for the answer any more, so nobody has agreed.
            Job::Decided { question, .. } if question.is_closed() => Ok(()),
            Job::Decided { session, all, asked, reply, question } => {
                let result = self.decide(&session, &all, &asked, &reply).await;
                let (answer, problem) = result.map_or_else(|e| (nothing(), Err(e)), |a| (a, Ok(())));
                let _ = question.try_send(Step::Over(answer));
                problem
            }
            Job::Configure(path, token) => self.sessions.get(&path).map_or(Ok(()), |s| show(&s.component, token)),
            Job::Close(call, path) => {
                bus.emit_signal(None::<&str>, &*path, SESSION, "Closed", &()).await?;
                answer(&bus, &call, &()).await?;
                self.end(&path).await
            }
            Job::Forget => {
                while let Some(path) = self.sessions.keys().next().cloned() {
                    self.end(&path).await?;
                }
                Ok(())
            }
            Job::Moved(path, id, how, time) => {
                let member = match how {
                    Move::Down => "Activated",
                    Move::Up => "Deactivated",
                    Move::Held => return Ok(()),
                };
                if self.sessions.contains_key(&path) {
                    let nothing = HashMap::<&str, Value>::new();
                    bus.emit_signal(None::<&str>, PATH, NAME, member, &(ObjectPath::try_from(path)?, id, time.cast_unsigned(), nothing)).await?;
                }
                Ok(())
            }
            Job::Changed(path, (program, id, keys)) => {
                let Some(session) = self.sessions.get_mut(&path).filter(|s| s.component == program) else { return Ok(()) };
                let Some(shortcut) = session.all.get_mut(&id) else { return Ok(()) };
                shortcut.keys = keys;
                Ok(bus.emit_signal(None::<&str>, PATH, NAME, "ShortcutsChanged", &(ObjectPath::try_from(path)?, session.describe())).await?)
            }
            Job::Forgotten(path) => {
                let Some(session) = self.sessions.get(&path) else { return Ok(()) };
                for (id, s) in session.all.iter().filter(|(id, _)| session.bound.contains(*id)) {
                    keys::offer(&bus, &session.action(id, &s.text), &s.keys, None).await?;
                }
                Ok(())
            }
        }
    }

    /// A program can have several sessions, and keys work for as long as one of them wants them.
    fn is_elsewhere(&self, path: &str, component: &str, id: &str) -> bool { self.sessions.iter().any(|(p, s)| p != path && s.component == component && s.bound.contains(id)) }

    async fn end(&mut self, path: &str) -> Result<()> {
        let Some(session) = self.sessions.remove(path) else { return Ok(()) };
        for question in &session.questions {
            let _ = question.try_send(Step::Over((CANCELLED, HashMap::new())));
        }
        for id in session.bound.iter().filter(|id| !self.is_elsewhere(path, &session.component, id)) {
            keys::give_up(&self.door.bus, &session.action(id, session.all.get(id).map_or("", |s| &s.text))).await?;
        }
        Ok(())
    }

    /// Only a person can give a program new keys.
    async fn begin(&mut self, path: &str, all: Vec<Wanted>, question: &Sender<Step>) -> Result<Step> {
        let Some(session) = self.sessions.get_mut(path) else { return Ok(Step::Over(nothing())) };
        let known = known(&self.door.bus, &session.component).await?;
        let (others, asked): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|w| known.contains_key(&w.id));
        if asked.is_empty() {
            return Ok(Step::Over(self.take(path, &all, &known, &HashMap::new()).await?));
        }
        session.questions.retain(|q| !q.is_closed());
        session.questions.push(question.clone());
        Ok(Step::Ask(Open { program: session.program.clone(), others: if others.is_empty() { String::new() } else { session.component.clone() }, asked }))
    }

    async fn decide(&mut self, path: &str, all: &[Wanted], asked: &[Wanted], reply: &Reply) -> Result<Answer> {
        ensure!(reply.keys.len() == asked.len() && reply.usual.len() == asked.len(), "the window has other shortcuts");
        let Some(session) = self.sessions.get(path) else { return Ok((CANCELLED, HashMap::new())) };
        let known = known(&self.door.bus, &session.component).await?;
        let real = |keys: &Steps| Some(*keys).filter(|k| k[0] != 0);
        // After a no, they are there without keys. So nobody is asked again, and people can still change their mind in the settings.
        let both = |(w, (keys, usual)): (&Wanted, (&Steps, &Steps))| (w.id.clone(), (real(keys).filter(|_| reply.yes), real(usual)));
        let chosen = asked.iter().zip(reply.keys.iter().zip(&reply.usual)).map(both).collect();
        let results = self.take(path, all, &known, &chosen).await?;
        Ok(if reply.yes || all.len() > asked.len() { results } else { (CANCELLED, HashMap::new()) })
    }

    /// The program has these from now on: with the keys that they have already, or with what somebody has chosen just now, and
    /// what they would usually have. Those that nobody was asked about are left out.
    async fn take(&mut self, path: &str, all: &[Wanted], known: &HashMap<String, Known>, chosen: &HashMap<String, (Option<Steps>, Option<Steps>)>) -> Result<Answer> {
        let bus = self.door.bus.clone();
        let Some(session) = self.sessions.get_mut(path) else { return Ok((CANCELLED, HashMap::new())) };
        let mut before = std::mem::take(&mut session.all);
        for w in all {
            let (keys, usual) = match (known.get(&w.id), chosen.get(&w.id)) {
                (Some(known), _) => (known.keys.clone(), None),
                // Somebody else can have got them since the window has looked.
                (None, Some((Some(keys), usual))) if keys::are_free(&bus, keys).await? => (vec![*keys], *usual),
                (None, Some((_, usual))) => (Vec::new(), *usual),
                (None, None) => continue,
            };
            let keys = keys::offer(&bus, &session.action(&w.id, &w.text), &keys, usual).await?;
            session.bound.insert(w.id.clone());
            session.all.insert(w.id.clone(), Shortcut { text: w.text.clone(), keys });
            before.remove(&w.id);
        }
        // What this session had and doesn't name any more is gone. What is there from another time stays in the settings.
        let gone: Vec<String> = before.into_keys().filter(|id| session.bound.remove(id)).collect();
        let component = session.component.clone();
        for id in gone.iter().filter(|id| !self.is_elsewhere(path, &component, id)) {
            keys::forget(&bus, &component, id).await?;
        }
        Ok(self.sessions.get(path).map_or_else(nothing, Session::results))
    }
}

fn nothing() -> Answer { (ERROR, HashMap::new()) }

async fn known(bus: &Connection, component: &str) -> Result<HashMap<String, Known>> { Ok(keys::known(bus, component).await?.into_iter().map(|k| (k.id.clone(), k)).collect()) }

impl Session {
    async fn new(door: &Shortcuts, path: &str, program: String) -> Result<Self> {
        let bus = &door.bus;
        let component = if program.is_empty() { format!("token_{}", path.rsplit('/').next().unwrap_or_default()) } else { program.clone() };
        let name = Some(Who::find(&program).await.name).filter(|n| !n.is_empty()).unwrap_or_else(|| component.clone());
        // Before anybody can press them. The program may be a new one, and its place empty.
        let own = || path.to_owned();
        let (one, two, three) = (own(), own(), own());
        let moves = keys::moves_in_time(bus, &component).await?.map(move |(id, how, time)| Job::Moved(one.clone(), id, how, time));
        let changes = keys::changes(bus).await?.map(move |change| Job::Changed(two.clone(), change));
        let forgotten = keys::forgotten(bus).await?.map(move |()| Job::Forgotten(three.clone()));
        let (mut all, jobs) = (Box::pin(stream::or(moves, stream::or(changes, forgotten))), door.clone());
        let news = bus.executor().spawn(async move {
            while let Some(job) = all.next().await {
                jobs.add(job);
            }
        }, "news about keys");
        // Without the service there is nothing yet, as in a new program.
        let known = keys::known(bus, &component).await.unwrap_or_else(|e| {
            eprintln!("nobody knows the keys of programs: {e}");
            Vec::new()
        });
        let all = known.into_iter().map(|k| (k.id, Shortcut { text: k.text, keys: k.keys })).collect();
        Ok(Self { program, component, name, all, bound: BTreeSet::new(), questions: Vec::new(), _news: news })
    }
}

/// Where people can change the keys of this program
fn show(component: &str, token: String) -> Result<()> {
    let token = Some(token).filter(|t| !t.is_empty()).map(|t| ("XDG_ACTIVATION_TOKEN", t));
    let mut child = Command::new(OPENS_SETTINGS).arg(format!("systemsettings://kcm_keys/{component}")).envs(token).stdin(Stdio::null()).spawn().context(OPENS_SETTINGS)?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_program_wants() {
        let one = |id: &str, text: Option<&str>, trigger: Option<&str>| {
            let options = [("description", text), ("preferred_trigger", trigger)].into_iter().filter_map(|(key, v)| Some((key.to_owned(), Value::from(v?).try_to_owned().unwrap())));
            (id.to_owned(), options.collect::<Options>())
        };
        let found = wanted(vec![one("b", Some("B"), Some("CTRL+b")), one("a", Some("A"), None), one("b", Some("Other"), None), one("", Some("C"), None), one("d", None, None), one("e", Some(" \u{202e}\n"), None)]);
        let want = |id: &str, text: &str, trigger: &str| Wanted { id: id.into(), text: text.into(), trigger: trigger.into() };
        assert_eq!(found, [want("a", "A", ""), want("b", "B", "CTRL+b")]);
        let odd = ("a".to_owned(), Options::from([("description".to_owned(), 7u32.into())]));
        assert!(wanted(vec![odd]).is_empty() && wanted(Vec::new()).is_empty());
    }

    #[test]
    fn question() {
        let open = |others: &str, n: usize| Open { program: "org.a.B".into(), others: others.into(), asked: vec![Wanted { id: "a".into(), text: "<b>Mute</b>\n".into(), trigger: "CTRL+a".into() }; n] };
        let who = |name: &str| Who { id: "org.a.B".into(), name: name.into(), words: Texts::default() };
        let shown = ask(&who("%1 <i>B"), &open("", 2), String::new(), &Options::new());
        assert_eq!(shown.text, "%1 <i>B wants to register the following 2 shortcuts:");
        let What::Shortcuts(all) = shown.what else { panic!("something else") };
        assert_eq!((&*all.all[0].0, &*all.all[1].1, &*all.program), ("<b>Mute</b>", "CTRL+a", ""));
        assert_eq!(all.taken, "The shortcut is already assigned to the action %1 of %2. Re-enter it here to override that action.");
        assert_eq!(ask(&who(""), &open("", 1), String::new(), &Options::new()).text, "An unidentifiable application wants to register the following shortcut.");
    }
}
