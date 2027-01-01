// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a program can't have without asking a person: each question is a window, and each gets exactly one answer, also
//! when the program is gone meanwhile, or when the window doesn't work.
use crate::values::{Options, clean, flag};
use crate::{access, account, answer, chooser, launcher, mail, screenshot, unknown, usb, wallpaper, wants_answer};
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Async;
use async_lock::{Semaphore, SemaphoreGuardArc};
use futures_lite::FutureExt;
use futures_lite::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use saphirre_kde::menu;
use saphirre_kde::text::{Texts, fill};
use saphirre_portal::{Ask, Reply, WINDOW};
use std::collections::HashMap;
use std::env;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zbus::zvariant::{DynamicDeserialize, OwnedObjectPath, Structure, Value};
use zbus::{Connection, Message};

/// What we ask ourselves, with all properties
pub const PARTS: [(&str, &[(&str, u32)]); 8] = [
    ("org.freedesktop.impl.portal.Access", &[]),
    ("org.freedesktop.impl.portal.Account", &[]),
    ("org.freedesktop.impl.portal.AppChooser", &[]),
    ("org.freedesktop.impl.portal.DynamicLauncher", &[("version", 1), ("SupportedLauncherTypes", 3)]),
    ("org.freedesktop.impl.portal.Email", &[]),
    ("org.freedesktop.impl.portal.Screenshot", &[("version", 2)]),
    ("org.freedesktop.impl.portal.Usb", &[("version", 1)]),
    ("org.freedesktop.impl.portal.Wallpaper", &[]),
];
/// KDE's program, whose translations we use
pub const KDE: &str = "xdg-desktop-portal-kde";
/// So many windows of one program can be open. More questions wait, so that nobody drowns in them.
const AT_ONCE: usize = 3;

pub const DONE: u32 = 0;
pub const CANCELLED: u32 = 1;
pub const ERROR: u32 = 2;

/// The number, and what else there is to say
pub type Answer = (u32, HashMap<&'static str, Value<'static>>);

/// How to say it
#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    Number,
    Results,
    /// The front half keeps this for good, and never asks again after a no. So a no has to come from a person.
    ForGood,
}

struct Window {
    lines: BufReader<Async<UnixStream>>,
    child: Option<Child>,
}

impl Window {
    async fn open(ask: &Ask) -> Result<Self> {
        let program = env::current_exe()?.with_file_name(WINDOW);
        let (ours, theirs) = UnixStream::pair()?;
        let child = Command::new(&program).stdin(OwnedFd::from(theirs)).spawn().with_context(|| program.display().to_string())?;
        let mut window = Self { lines: BufReader::new(Async::new(ours)?), child: Some(child) };
        let mut line = serde_json::to_vec(ask)?;
        line.push(b'\n');
        window.lines.get_mut().write_all(&line).await?;
        Ok(window)
    }

    async fn reply(&mut self) -> Result<Reply> {
        let mut line = String::new();
        self.lines.read_line(&mut line).await?;
        serde_json::from_str(&line).context("the window is gone without an answer")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // That closes it. Going by itself, it could take a second or two, and would be in the first pictures of a recording.
        let _ = self.lines.get_ref().get_ref().shutdown(Shutdown::Both);
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            std::thread::spawn(move || child.wait());
        }
    }
}

/// The program that asks, and the words for it
pub struct Who {
    pub id: String,
    /// The same as the ID if it has no entry in the menu, and empty if nobody knows who it is.
    pub name: String,
    pub words: Texts,
}

impl Who {
    pub async fn find(id: &str) -> Self {
        let id = clean(id);
        blocking::unblock(move || {
            let entry = menu::entry(&id);
            let name = entry.and_then(|e| ["X-GNOME-FullName", "Name"].iter().map(|key| clean(&e.text(key))).find(|name| !name.is_empty()));
            Self { name: name.unwrap_or_else(|| id.clone()), words: Texts::load(KDE), id }
        }).await
    }

    /// The first text has the name in it. The other one is for a program that nobody knows.
    pub fn question(&self, named: [&str; 2], unknown: [&str; 2]) -> String {
        if self.name.is_empty() { self.words.get(unknown[0], unknown[1]) } else { fill(&self.words.get(named[0], named[1]), &[&self.name]) }
    }

    /// The start of a question, which always shows who asks
    pub fn ask(&self, parent: String, options: &Options) -> Ask {
        let program = if self.id.is_empty() { self.words.get("@info:usagetip", "Only allow if you know which application made the request.") } else { self.id.clone() };
        Ask { program, parent, modal: flag(options, "modal") != Some(false), ..Ask::default() }
    }
}

/// Questions by the name of their request, and what gets to them
type Waiting<T> = Arc<Mutex<Vec<(String, Sender<T>)>>>;

#[derive(Clone)]
pub struct Questions {
    bus: Connection,
    /// Those without an answer. When somebody closes one, its end goes from here.
    open: Waiting<()>,
    turns: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
    /// For questions that can change while somebody thinks about them: their name, and what gets to the window
    news: Waiting<Vec<u8>>,
}

/// News that say everything there is, so only the last ones wait for a window. There can be many before there is one.
/// They get in with `force_send`.
pub fn last_news() -> (Sender<Vec<u8>>, Receiver<Vec<u8>>) { async_channel::bounded(1) }

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> { what.lock().unwrap_or_else(PoisonError::into_inner) }

impl Questions {
    pub fn new(bus: &Connection) -> Self { Self { bus: bus.clone(), open: Arc::default(), turns: Arc::default(), news: Arc::default() } }

    pub fn bus(&self) -> &Connection { &self.bus }

    /// Shows the window, and closes it when nobody waits for this any more.
    pub async fn ask(&self, ask: Ask) -> Result<Reply> {
        let _turn = self.turn(&ask.program).await;
        Window::open(&ask).await?.reply().await
    }

    /// Waits until this program can have one more window, which is as long as somebody has what comes back.
    pub async fn turn(&self, program: &str) -> SemaphoreGuardArc {
        let turns = locked(&self.turns).entry(program.into()).or_insert_with(|| Arc::new(Semaphore::new(AT_ONCE))).clone();
        turns.acquire_arc().await
    }

    /// What `tell` says about this question from now on
    pub fn news(&self, request: &str) -> Receiver<Vec<u8>> {
        let (sender, news) = last_news();
        locked(&self.news).push((request.into(), sender));
        news
    }

    /// The same as `ask`, for a window that hears about changes
    pub async fn ask_with_news(&self, ask: Ask, news: Receiver<Vec<u8>>) -> Result<Reply> {
        let _turn = self.turn(&ask.program).await;
        self.show(ask, news).await
    }

    /// The same, for somebody whose turn it is
    pub async fn show(&self, ask: Ask, news: Receiver<Vec<u8>>) -> Result<Reply> {
        let mut window = Window::open(&ask).await?;
        let mut writer = Async::new(window.lines.get_ref().get_ref().try_clone()?)?;
        let tells = async {
            while let Ok(line) = news.recv().await {
                // Without the window, there is no answer either.
                let _ = writer.write_all(&line).await;
            }
            std::future::pending().await
        };
        window.reply().or(tells).await
    }

    /// Other programs can open this now.
    fn tell(&self, request: &str, choices: &[String]) {
        let mut line = serde_json::to_vec(choices).unwrap_or_default();
        line.push(b'\n');
        let mut news = locked(&self.news);
        news.retain(|(_, window)| !window.is_closed());
        news.iter().filter(|(r, _)| r == request).for_each(|(_, window)| drop(window.force_send(line.clone())));
    }

    /// Nobody wants an answer any more. Says whether there is such a question.
    pub fn close(&self, request: &str) -> bool {
        let mut open = locked(&self.open);
        let (closed, others): (Vec<_>, Vec<_>) = open.drain(..).filter(|(_, end)| !end.is_closed()).partition(|(r, _)| r == request);
        *open = others;
        !closed.is_empty()
    }

    /// Whoever asks for programs is gone.
    pub fn forget(&self) { locked(&self.open).clear(); }

    pub async fn call(&self, call: &Message) -> Result<()> {
        let header = call.header();
        let part = header.interface().and_then(|i| i.strip_prefix("org.freedesktop.impl.portal.")).unwrap_or_default();
        let has_begun = match (part, header.member().map_or("", |m| m)) {
            ("Access", "AccessDialog") => self.begin(call, Shape::ForGood, access::ask),
            ("Account", "GetUserInformation") => self.begin(call, Shape::Results, account::ask),
            ("AppChooser", "ChooseApplication") => self.begin(call, Shape::Results, chooser::ask),
            ("AppChooser", "UpdateChoices") => match call.body().deserialize::<(OwnedObjectPath, Vec<String>)>() {
                Ok((request, choices)) => {
                    self.tell(request.as_str(), &choices);
                    return answer(&self.bus, call, &()).await;
                }
                Err(_) => false,
            },
            ("DynamicLauncher", "PrepareInstall") => self.begin(call, Shape::Results, launcher::ask),
            ("DynamicLauncher", "RequestInstallToken") => match call.body().deserialize::<(&str, Options)>() {
                Ok((id, _)) => return answer(&self.bus, call, &if launcher::needs_no_question(id) { DONE } else { ERROR }).await,
                Err(_) => false,
            },
            ("Email", "ComposeEmail") => self.begin(call, Shape::Results, mail::ask),
            ("Screenshot", "Screenshot") => self.begin(call, Shape::Results, screenshot::ask),
            ("Screenshot", "PickColor") => self.begin(call, Shape::Results, screenshot::pick),
            ("Usb", "AcquireDevices") => self.begin(call, Shape::Results, usb::ask),
            ("Wallpaper", "SetWallpaperURI") => self.begin(call, Shape::Number, wallpaper::ask),
            _ => false,
        };
        if has_begun { Ok(()) } else { unknown(&self.bus, call).await }
    }

    /// The answer comes later. From now on, the question can be closed. Says no if the call has other things in it.
    pub fn begin<W, F>(&self, call: &Message, shape: Shape, ask: impl FnOnce(Self, W) -> F) -> bool
    where
        W: for<'a> DynamicDeserialize<'a>,
        F: Future<Output = Result<Answer>> + Send + 'static,
    {
        let body = call.body();
        let Ok(what) = body.deserialize::<W>() else { return false };
        // Always the first
        let handle = body.deserialize::<Structure>().ok().and_then(|all| if let Some(Value::ObjectPath(p)) = all.fields().first() { Some(p.to_string()) } else { None });
        let Some(handle) = handle else { return false };
        let (end, closed) = async_channel::bounded(1);
        locked(&self.open).push((handle, end));
        let (work, all, bus, call) = (ask(self.clone(), what), self.clone(), self.bus.clone(), call.clone());
        self.bus.executor().spawn(async move {
            let over = async move {
                let _: Result<(), _> = closed.recv().await;
                None
            };
            let result = over.or(async { Some(work.await) }).await;
            // This one is over, and maybe nobody ever closes another one.
            locked(&all.open).retain(|(_, end)| !end.is_closed());
            locked(&all.news).retain(|(_, window)| !window.is_closed());
            if let Some(Err(e)) = &result {
                eprintln!("a question goes wrong: {e:#}");
            }
            let is_answered = matches!(result, Some(Ok(_)));
            let (number, results) = result.map_or_else(|| (CANCELLED, HashMap::new()), |r| r.unwrap_or_else(|_| (ERROR, HashMap::new())));
            let said = match shape {
                Shape::Number => answer(&bus, &call, &number).await,
                Shape::ForGood if !is_answered => failed(&bus, &call).await,
                _ => answer(&bus, &call, &(number, results)).await,
            };
            if let Err(e) = said {
                eprintln!("an answer is lost: {e:#}");
            }
        }, "question").detach();
        true
    }
}

async fn failed(bus: &Connection, call: &Message) -> Result<()> {
    if wants_answer(call) {
        bus.reply_error(&call.header(), "org.freedesktop.DBus.Error.Failed", &"Nobody has answered").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_io::Timer;
    use saphirre_kde::service;
    use saphirre_kde::testing::{World, limit};
    use std::time::{Duration, Instant};

    const HANDLE: &str = "/org/freedesktop/portal/desktop/request/1_2/a";

    fn call(part: &str, method: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Message {
        Message::method_call("/org/freedesktop/portal/desktop", method).unwrap().interface(format!("org.freedesktop.impl.portal.{part}")).unwrap().build(body).unwrap()
    }

    #[test]
    fn more_questions_wait() {
        limit(Duration::from_mins(1));
        let world = World::new("UTC").unwrap();
        service::run(async {
            let questions = Questions::new(&zbus::connection::Builder::address(&*world.session.address)?.internal_executor(false).build().await?);
            let is_free = |program: &'static str| {
                let questions = questions.clone();
                async move { async { Some(questions.turn(program).await) }.or(async { Timer::after(Duration::from_millis(50)).await; None }).await }
            };
            let mut turns = Vec::new();
            for _ in 0..AT_ONCE {
                turns.extend(is_free("org.example.A").await);
            }
            assert_eq!(turns.len(), AT_ONCE);
            assert!(is_free("org.example.A").await.is_none());
            assert!(is_free("org.example.B").await.is_some());
            turns.pop();
            assert!(is_free("org.example.A").await.is_some());
            Ok(())
        }).unwrap();
    }

    /// There is no window next to a test, so each question goes wrong.
    #[test]
    fn nothing_is_left() {
        limit(Duration::from_mins(1));
        let world = World::new("UTC").unwrap();
        service::run(async {
            let bus = zbus::connection::Builder::address(&*world.session.address)?.internal_executor(false).build().await?;
            let questions = Questions::new(&bus);
            let handle = OwnedObjectPath::try_from(HANDLE)?;
            let programs = call("AppChooser", "ChooseApplication", &(&handle, "org.example.A", "", vec!["a"], Options::new()));
            assert!(questions.begin(&programs, Shape::Results, chooser::ask));
            // The front half says this right after its question.
            questions.tell(HANDLE, &["b".into()]);
            // It can say more long before there is a window. Only the last counts.
            let last = questions.news(HANDLE);
            for n in 0..1000 {
                questions.tell(HANDLE, &[n.to_string()]);
            }
            assert_eq!((last.len(), last.recv().await?), (1, b"[\"999\"]\n".to_vec()));
            drop(last);
            assert_eq!(locked(&questions.news).iter().filter(|(_, window)| !window.is_closed()).map(|(_, window)| window.len()).collect::<Vec<_>>(), [1]);
            let access = call("Access", "AccessDialog", &(&handle, "org.example.A", "", "", "", "", Options::new()));
            service::drive(&bus, async {
                for _ in 0..5 {
                    questions.call(&access).await?;
                    questions.call(&programs).await?;
                }
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(5) && !(locked(&questions.open).is_empty() && locked(&questions.news).is_empty()) {
                    Timer::after(Duration::from_millis(10)).await;
                }
                assert_eq!([locked(&questions.open).len(), locked(&questions.news).len()], [0, 0]);
                Ok(())
            }).await
        }).unwrap();
    }
}
