// SPDX-FileCopyrightText: 2008 Dmitry Suzdalev <dimsuz@gmail.com>
// SPDX-FileCopyrightText: 2018-2020 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2020 Shah Bhushan <bshah@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only AND GPL-3.0-or-later

//! Everything that others call, and what happens then. One message after the other, so that nobody hears of something
//! before what came first.
use crate::hint::{self, Hint, Hints};
use crate::ids::Ids;
use crate::interfaces::{self, NOTICES, OWN, SERVER};
use crate::job::{self, Job, State, View};
use crate::limits::{self, Rate};
use crate::notice::{Mark, Notice, Row, Words};
use crate::panel::{self, Answer, Link, Order, Parcel, Said, Waiting, Written};
use crate::programs::Programs;
use crate::sender::Sender;
use crate::settings::Settings;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::message::Flags;
use zbus::zvariant::{DynamicType, OwnedObjectPath, Type};
use zbus::{Connection, Message};

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const KUISERVER: &str = "org.kde.kuiserver";
const SECOND: &str = "org.kde.JobViewServerV2";
const VIEWS: [&str; 2] = ["org.kde.JobViewV2", "org.kde.JobViewV3"];
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Programs ask what they can use, and some look at the name. Popups and history are still Plasma's.
const CAPABILITIES: [&str; 13] =
    ["body", "body-hyperlinks", "body-markup", "body-images", "icon-static", "actions", "persistence", "inline-reply", "sound", "x-kde-urls", "x-kde-origin-name", "x-kde-display-appname", "inhibitions"];
const ABOUT: (&str, &str, &str, &str) = ("Plasma", "KDE", "6.8.4", "1.2");
/// The panel counts its jobs from 1. A program that doesn't look who says that people want its job to stop must not take
/// that of somebody else for its own.
const FIRST_JOB: u32 = 1_000_001;

/// Why a notification is over
const EXPIRED: u32 = 1;
const DISMISSED: u32 = 2;
const REVOKED: u32 = 3;

/// An error by the last part of its name, and why. Those with dots in them aren't D-Bus' own.
pub struct No(&'static str, String);

impl From<zbus::Error> for No {
    fn from(e: zbus::Error) -> Self { Self("Failed", e.to_string()) }
}

fn denied() -> No { No("AccessDenied", "This belongs to another program, and yours is in a sandbox".into()) }

fn too_many(what: &str) -> No { No("LimitsExceeded", format!("There are too many {what} already")) }

fn wrong(e: &zbus::Error) -> No { No("UnknownMethod", format!("No method takes this: {e}")) }

fn read<T: for<'d> Deserialize<'d> + Type>(call: &Message) -> Result<T, No> { call.body().deserialize().map_err(|e| wrong(&e)) }

type Reply = Result<Message, No>;

fn answer(call: &Message, what: &(impl Serialize + DynamicType)) -> Reply { Ok(Message::method_return(&call.header())?.build(what)?) }

type Replies = (async_channel::Sender<Written>, async_channel::Receiver<Written>);

/// Somebody doesn't want to be disturbed.
struct Wish {
    cookie: u32,
    sender: Rc<Sender>,
    who: String,
    why: String,
    /// For the panel. It forgets the wish when this is gone.
    _link: Option<Rc<Link>>,
}

fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }

pub struct Server {
    bus: Connection,
    parcels: async_channel::Sender<Parcel>,
    /// What people have answered
    replies: Replies,
    senders: HashMap<String, Rc<Sender>>,
    /// Programs that the panel has to know as such
    links: HashMap<String, Rc<Link>>,
    rates: HashMap<String, Rate>,
    programs: Programs,
    pub settings: Settings,
    ids: Ids,
    /// The oldest first
    notices: Vec<Notice>,
    last: Option<Mark>,
    wishes: Vec<Wish>,
    last_cookie: u32,
    is_quiet: bool,
    watchers: Vec<String>,
    jobs: Vec<Job>,
    next_job: u32,
    /// Its connection
    panel: Option<String>,
    waiting: Waiting,
}

impl Server {
    pub fn new(bus: &Connection, parcels: async_channel::Sender<Parcel>, replies: Replies) -> Self {
        let mut server = Self {
            bus: bus.clone(),
            parcels,
            replies,
            senders: HashMap::new(),
            links: HashMap::new(),
            rates: HashMap::new(),
            programs: Programs::default(),
            settings: Settings::load(),
            ids: Ids::load(),
            notices: Vec::new(),
            last: None,
            wishes: Vec::new(),
            last_cookie: 0,
            is_quiet: false,
            watchers: Vec::new(),
            jobs: Vec::new(),
            next_job: FIRST_JOB,
            panel: None,
            waiting: Waiting::default(),
        };
        server.is_quiet = server.should_be_quiet();
        server
    }

    /// Somebody calls. Nobody but the bus is waited for.
    pub async fn call(&mut self, call: &Message) {
        let header = call.header();
        let Some(name) = header.sender().map(ToString::to_string) else { return };
        // The time until which nobody wants to be disturbed can be over, because the clock was set or the computer slept.
        self.look().await;
        let reply = self.answer(call, &name).await;
        if !call.primary_header().flags().contains(Flags::NoReplyExpected) {
            let reply = reply.or_else(|No(name, why)| Message::error(&header, if name.contains('.') { name.into() } else { format!("org.freedesktop.DBus.Error.{name}") })?.build(&why));
            if let Err(e) = match reply {
                Ok(reply) => self.bus.send(&reply).await,
                Err(e) => Err(e),
            } {
                eprintln!("no answer: {e}");
            }
        }
        // It may have gone before we could look at it. Then nobody says so any more.
        if self.senders.get(&name).is_some_and(|s| s.process == 0) {
            self.gone(&name).await;
        }
    }

    async fn sender(&mut self, name: &str) -> Rc<Sender> {
        if let Some(sender) = self.senders.get(name) {
            return sender.clone();
        }
        let sender = Rc::new(Sender::new(&self.bus, name).await);
        self.senders.insert(name.into(), sender.clone());
        sender
    }

    async fn answer(&mut self, call: &Message, name: &str) -> Reply {
        let header = call.header();
        let (path, member) = (header.path().map(ToString::to_string).unwrap_or_default(), header.member().map(ToString::to_string).unwrap_or_default());
        let interface = header.interface().map(ToString::to_string).unwrap_or_default();
        let jobs: Vec<_> = self.jobs.iter().filter(|j| j.state != State::Stopped).map(|j| &*j.path).collect();
        if !interfaces::is_there(&path, &jobs) {
            return Err(No("UnknownObject", format!("No such object path '{path}'")));
        } else if !interfaces::has(&path, &interface, None, &jobs) {
            return Err(No("UnknownInterface", format!("No such interface '{interface}' at object path '{path}'")));
        } else if !interfaces::has(&path, &interface, Some(&member), &jobs) {
            return Err(No("UnknownMethod", format!("No such method '{member}' in interface '{interface}' at object path '{path}'")));
        }
        match &*member {
            "Introspect" => return answer(call, &interfaces::describe(&path, &jobs)),
            "Ping" => return answer(call, &()),
            "GetMachineId" => return answer(call, &fs::read_to_string("/etc/machine-id").unwrap_or_default().trim()),
            "Get" | "GetAll" | "Set" if [PROPERTIES, ""].contains(&&*interface) => return self.property(call, &path, &member, &jobs),
            _ => {}
        }
        // Who takes no arguments doesn't get any.
        let nothing = || read::<()>(call);
        let sender = self.sender(name).await;
        match (&*path, &*member) {
            (NOTICES, "Notify") => self.notify(call, &sender).await,
            (NOTICES, "CloseNotification") => {
                let id = read::<u32>(call)?;
                self.revoke(id, &sender).await?;
                answer(call, &())
            }
            (NOTICES, "GetCapabilities") => nothing().and_then(|()| answer(call, &CAPABILITIES.as_slice())),
            (NOTICES, "GetServerInformation") => nothing().and_then(|()| answer(call, &ABOUT)),
            (NOTICES, "Inhibit") => self.wish(call, &sender).await,
            (NOTICES, "UnInhibit") => {
                let cookie = read::<u32>(call)?;
                if self.wishes.iter().any(|w| w.cookie == cookie && !sender.may_touch(&w.sender)) {
                    return Err(denied());
                }
                self.wishes.retain(|w| w.cookie != cookie);
                self.look().await;
                answer(call, &())
            }
            (NOTICES, "RegisterWatcher") => {
                nothing()?;
                if sender.sandbox.is_some() {
                    return Err(denied());
                }
                if !self.watchers.contains(&sender.name) {
                    if self.watchers.len() >= limits::WATCHERS {
                        return Err(too_many("watchers"));
                    }
                    self.watchers.push(sender.name.clone());
                }
                answer(call, &())
            }
            (NOTICES, "UnRegisterWatcher") => {
                nothing()?;
                self.watchers.retain(|w| *w != sender.name);
                answer(call, &())
            }
            (NOTICES, "InvokeAction") => {
                let (id, action) = read::<(u32, String)>(call)?;
                let is_theirs = self.notices.iter().any(|n| n.id == id && sender.may_touch(&n.sender));
                if sender.sandbox.is_some() && !is_theirs {
                    return Err(denied());
                }
                self.signal(NOTICES, NOTIFICATIONS, "ActionInvoked", &(id, action)).await;
                answer(call, &())
            }
            (SERVER, "requestView") => self.request(call, &interface, &sender).await,
            (SERVER, "registerService") => {
                read::<(String, String)>(call)?;
                Err(No("NotSupported", "kuiserver proxying capabilities are deprecated and defunct.".into()))
            }
            (SERVER, "emitJobUrlsChanged") => {
                nothing()?;
                self.say_places().await;
                answer(call, &())
            }
            (SERVER, "requiresJobTracker") => nothing().and_then(|()| answer(call, &!self.settings.shows_jobs)),
            (SERVER, "registeredJobContacts") => nothing().and_then(|()| answer(call, &Vec::<String>::new())),
            (OWN, _) => {
                if sender.sandbox.is_some() {
                    return Err(denied());
                }
                self.control(call, &member).await
            }
            _ => self.tell_job(call, &path, &interface, &member, &sender).await,
        }
    }

    fn property(&self, call: &Message, path: &str, member: &str, jobs: &[&str]) -> Reply {
        let is_known = |interface: &str| !interface.is_empty() && !interface.starts_with("org.freedesktop.DBus.") && interfaces::has(path, interface, None, jobs);
        let unknown = |interface: &str, name: &str| {
            // Without an interface, Qt looks in all of them. What can't be read has no interface then, and what can't be
            // written is no property.
            let error = if is_known(interface) || interface.is_empty() && member == "Set" { "UnknownProperty" } else { "UnknownInterface" };
            No(error, format!("Property {interface}.{name} was not found in object {path}"))
        };
        let is_ours = |interface: &str| path == NOTICES && [NOTIFICATIONS, ""].contains(&interface);
        match member {
            "Get" => {
                let (interface, name) = read::<(String, String)>(call)?;
                if is_ours(&interface) && name == "Inhibited" { answer(call, &Hint::from(self.is_quiet)) } else { Err(unknown(&interface, &name)) }
            }
            "Set" => {
                let (interface, name, _) = read::<(String, String, Hint)>(call)?;
                let is_there = is_ours(&interface) && name == "Inhibited";
                Err(if is_there { No("PropertyReadOnly", format!("Property {interface}.{name} is read-only")) } else { unknown(&interface, &name) })
            }
            _ => {
                let interface = read::<String>(call)?;
                if !interface.is_empty() && !is_known(&interface) {
                    return Err(No("UnknownInterface", format!("Interface {interface} was not found in object {path}")));
                }
                let all = Row::from([("Inhibited", self.is_quiet.into())]);
                answer(call, &if is_ours(&interface) { all } else { Row::new() })
            }
        }
    }

    /// To everybody who listens
    async fn signal(&self, path: &str, interface: &str, name: &str, what: &(impl Serialize + DynamicType)) {
        if let Err(e) = self.bus.emit_signal(None::<&str>, path, interface, name, what).await {
            eprintln!("{name}: {e}");
        }
    }

    /// Something for the panel, if there is one. From the program itself, if the panel has to know when that ends.
    fn send(&self, from: Option<&str>, order: Order) {
        if let Some(panel) = &self.panel {
            let _ = self.parcels.try_send(Parcel { to: panel.clone(), link: from.and_then(|f| self.links.get(f)).cloned(), order });
        }
    }

    async fn link(&mut self, sender: &Sender) {
        // Nobody waits for the end of one that has gone.
        if self.panel.is_none() || self.links.contains_key(&sender.name) || !self.senders.contains_key(&sender.name) {
            return;
        }
        match Link::new(&self.bus, self.replies.0.clone()).await {
            Ok(link) => _ = self.links.insert(sender.name.clone(), Rc::new(link)),
            Err(e) => eprintln!("the panel can't tell {} from others: {e:#}", sender.name),
        }
    }

    // Notifications

    async fn notify(&mut self, call: &Message, sender: &Rc<Sender>) -> Reply {
        let excess = |what: &str| No("org.freedesktop.Notifications.Error.ExcessNotificationGeneration", format!("Created too many {what} in quick succession"));
        let (now, start) = (now(), Instant::now());
        if self.rates.len() > 100 {
            self.rates.retain(|_, r| !r.is_full(start));
        }
        if self.parcels.len() >= limits::WAITING || !self.rates.entry(sender.program.clone()).or_insert_with(|| Rate::new(start)).take(start) {
            return Err(excess("notifications"));
        }
        let (replaces, words) = Words::read(call).map_err(|e| wrong(&e))?;
        let place = self.notices.iter().position(|n| replaces != 0 && n.id == replaces);
        // One of somebody else stays what it is, and this one is new.
        let is_theirs = place.is_none_or(|p| sender.may_touch(&self.notices[p].sender));
        let id = if replaces != 0 && is_theirs { replaces } else { self.ids.next(|id| self.notices.iter().any(|n| n.id == id)) };
        let mut notice = Notice::new(id, sender, words, &mut self.programs, now);
        let mark = notice.mark();
        if self.last.as_ref().is_some_and(|last| mark.repeats(last)) {
            return Err(excess("similar notifications"));
        }
        self.last = Some(mark);
        let place = place.filter(|_| is_theirs);
        if replaces != 0 && is_theirs {
            notice.follow(place.map(|p| &self.notices[p]), now);
        }
        notice.in_quiet = self.is_quiet;
        notice.ends = notice.deadline(start);
        if notice.has_buttons() {
            self.link(sender).await;
        }
        let place = match place {
            Some(place) => {
                self.notices[place] = notice;
                place
            }
            None => {
                notice.shown = self.ids.shown();
                self.make_room(&sender.program).await;
                self.notices.push(notice);
                self.notices.len() - 1
            }
        };
        self.show(place);
        self.tell_watchers(place, replaces).await;
        self.forget_pictures();
        answer(call, &id)
    }

    /// The panel gets it, with everything that we have found out about the program.
    fn show(&self, place: usize) {
        let notice = &self.notices[place];
        let (mut words, mut load) = (notice.words.clone(), self.waiting.add(notice.weight()));
        // The panel hangs, or somebody sends a lot of pictures. Texts are more important.
        if load.is_none() {
            Rc::make_mut(&mut words).drop_pictures();
            load = self.waiting.add(0);
        }
        let Some(load) = load else { return };
        self.send(Some(&notice.sender.name), Order::Notice { shown: notice.shown, app: notice.app.clone(), entry: notice.entry.clone(), words, _load: load });
    }

    async fn tell_watchers(&self, place: usize, replaces: u32) {
        let (n, w) = (&self.notices[place], &self.notices[place].words);
        for watcher in &self.watchers {
            let what = (n.id, &*n.app, replaces, &*n.app_icon, &*w.title, &*w.body, &w.buttons, &w.hints, n.timeout);
            self.watch(watcher, "Notify", &what).await;
        }
    }

    async fn watch(&self, watcher: &str, method: &str, what: &(impl Serialize + DynamicType)) {
        if let Err(e) = service::tell(&self.bus, [watcher, "/NotificationWatcher", "org.kde.NotificationWatcher"], method, what).await {
            eprintln!("{watcher}: {e}");
        }
    }

    /// The oldest one of the program goes if it has too many, or if there are too many of all.
    async fn make_room(&mut self, program: &str) {
        let count = |of: &str| self.notices.iter().filter(|n| n.sender.program == of).count();
        let own = count(program);
        if own < limits::OF_ONE && self.notices.len() < limits::OF_ALL {
            return;
        }
        // Whoever has none makes nobody else pay but the one with the most.
        let of = if own > 0 { program.to_owned() } else { self.notices.iter().map(|n| &n.sender.program).max_by_key(|p| count(p)).cloned().unwrap_or_default() };
        if let Some(place) = self.notices.iter().position(|n| n.sender.program == of) {
            self.drop_one(place).await;
        }
    }

    async fn drop_one(&mut self, place: usize) {
        let notice = self.notices.remove(place);
        self.send(Some(&notice.sender.name), Order::Close(notice.shown));
        if !notice.is_expired {
            self.say_closed(notice.id, EXPIRED).await;
        }
    }

    /// The oldest pictures go when all together need too much memory. They are only for a panel that starts anew.
    fn forget_pictures(&mut self) {
        let mut all: usize = self.notices.iter().map(Notice::weight).sum();
        for notice in self.notices.iter_mut().filter(|n| n.weight() > 0) {
            if all <= limits::PICTURES {
                break;
            }
            all -= notice.weight();
            notice.drop_pictures();
        }
    }

    async fn say_closed(&self, id: u32, why: u32) { self.signal(NOTICES, NOTIFICATIONS, "NotificationClosed", &(id, why)).await; }

    /// The program doesn't need it any more. As with KDE's, it's no mistake if it is gone already.
    async fn revoke(&mut self, id: u32, sender: &Sender) -> Result<(), No> {
        let place = self.notices.iter().position(|n| n.id == id);
        if place.map_or(sender.sandbox.is_some(), |p| !sender.may_touch(&self.notices[p].sender)) {
            return Err(denied());
        }
        self.close(id, REVOKED, true).await;
        Ok(())
    }

    /// It's over, whoever says so. The history keeps what only took too long.
    async fn close(&mut self, id: u32, why: u32, is_new_for_panel: bool) {
        if why == REVOKED {
            for watcher in &self.watchers {
                self.watch(watcher, "CloseNotification", &id).await;
            }
        }
        if let Some(place) = self.notices.iter().position(|n| n.id == id) {
            // The panel can't be told that the time of one is over, only that it is gone.
            if why == EXPIRED && !(is_new_for_panel && self.panel.is_some()) {
                let notice = &mut self.notices[place];
                notice.is_expired = true;
                notice.ends = None;
                notice.take_buttons();
                notice.drop_pictures();
            } else {
                let notice = self.notices.remove(place);
                if is_new_for_panel {
                    self.send(Some(&notice.sender.name), Order::Close(notice.shown));
                }
            }
        }
        self.say_closed(id, why).await;
    }

    async fn invoke(&mut self, id: u32, action: &str, token: &str) {
        let Some(notice) = self.notices.iter().find(|n| n.id == id && n.has_button(action)) else { return };
        let is_resident = notice.is_resident;
        self.signal(NOTICES, NOTIFICATIONS, "ActivationToken", &(id, token)).await;
        self.signal(NOTICES, NOTIFICATIONS, "ActionInvoked", &(id, action)).await;
        // The settings are about all of them. KDE's leaves the notification there, too.
        if !is_resident && action != "settings" {
            self.close(id, REVOKED, true).await;
        }
    }

    /// Only the program that asked hears what people have written.
    async fn reply(&self, place: usize, text: &str) {
        let notice = &self.notices[place];
        if let Err(e) = self.bus.emit_signal(Some(&*notice.sender.name), NOTICES, NOTIFICATIONS, "NotificationReplied", &(notice.id, text)).await {
            eprintln!("{}: {e}", notice.sender.name);
        }
    }

    // Do not disturb

    async fn wish(&mut self, call: &Message, sender: &Rc<Sender>) -> Reply {
        let (entry, why, _) = read::<(String, String, HashMap<String, Hint>)>(call)?;
        let entry = if entry.is_empty() || sender.may_be(&entry) { limits::cut(&entry, limits::NAME).to_owned() } else { sender.entry() };
        // The panel finds the name in the menu itself.
        let who = if entry.is_empty() { sender.command() } else { entry };
        if who.is_empty() {
            return Err(No("InvalidArgs", "No meaningful desktop_entry provided".into()));
        }
        if self.wishes.len() >= limits::WISHES_OF_ALL || self.wishes.iter().filter(|w| w.sender.program == sender.program).count() >= limits::WISHES_OF_ONE {
            return Err(too_many("wishes not to be disturbed"));
        }
        // None is 0, and nobody else has this one.
        loop {
            self.last_cookie = self.last_cookie.wrapping_add(1).max(1);
            if self.wishes.iter().all(|w| w.cookie != self.last_cookie) {
                break;
            }
        }
        let mut wish = Wish { cookie: self.last_cookie, sender: sender.clone(), who, why: limits::cut(&why, limits::NAME).into(), _link: None };
        self.pass_wish(&mut wish).await;
        self.wishes.push(wish);
        self.look().await;
        answer(call, &self.last_cookie)
    }

    /// Each one has a connection of its own. When that goes, the panel forgets it.
    async fn pass_wish(&self, wish: &mut Wish) {
        let Some(panel) = &self.panel else { return };
        match Link::new(&self.bus, self.replies.0.clone()).await {
            Ok(link) => {
                let link = Rc::new(link);
                let _ = self.parcels.try_send(Parcel { to: panel.clone(), link: Some(link.clone()), order: Order::Quiet(wish.who.clone(), wish.why.clone()) });
                wish._link = Some(link);
            }
            Err(e) => eprintln!("the panel doesn't hear that {} wants no notifications: {e:#}", wish.who),
        }
    }

    fn should_be_quiet(&self) -> bool { self.settings.quiet_for(now()).is_some() || !self.wishes.is_empty() }

    /// The panel knows more: whether a program has the whole screen, and what people click. Only without one it's up to us.
    async fn look(&mut self) {
        if self.panel.is_none() {
            self.be_quiet(self.should_be_quiet()).await;
        }
    }

    async fn be_quiet(&mut self, is_quiet: bool) {
        if self.is_quiet != is_quiet {
            self.is_quiet = is_quiet;
            self.signal(NOTICES, PROPERTIES, "PropertiesChanged", &(NOTIFICATIONS, Row::from([("Inhibited", is_quiet.into())]), Vec::<&str>::new())).await;
        }
    }

    /// Somebody has changed so many groups of the settings.
    pub async fn settings_changed(&mut self, groups: usize) {
        self.settings = Settings::load();
        self.look().await;
        for _ in 0..groups {
            self.signal(SERVER, KUISERVER, "requiresJobTrackerChanged", &!self.settings.shows_jobs).await;
        }
    }

    // Jobs

    async fn request(&mut self, call: &Message, interface: &str, sender: &Rc<Sender>) -> Reply {
        let is_second = interface == SECOND || interface.is_empty() && call.body().signature().to_string_no_parens() == "sia{sv}";
        let (entry, can, hints) = if is_second {
            let (entry, can, hints) = read::<(String, i32, HashMap<String, Hint>)>(call)?;
            (entry, can, hint::read(hints.iter().map(|(k, v)| (&**k, v.clone())).collect()))
        } else {
            // The first interface only knows a name. Maybe the menu knows more.
            let (name, icon, can) = read::<(String, String, i32)>(call)?;
            let kde = format!("org.kde.{name}");
            let id = if self.programs.stored(&name).is_some() { &name } else { &kde };
            let (entry, name, icon) = self.programs.stored(id).map_or((String::new(), name, icon), |p| (p.entry.clone(), p.name.clone(), p.icon.clone()));
            let hints = [("application-display-name", name), ("application-icon-name", icon)].into_iter().filter(|(_, v)| !v.is_empty());
            (entry, can, hints.map(|(k, v)| (k.into(), v.into())).collect::<Hints>())
        };
        let running = |j: &&Job| j.state != State::Stopped;
        if self.jobs.iter().filter(running).count() >= limits::JOBS_OF_ALL || self.jobs.iter().filter(running).filter(|j| j.sender.program == sender.program).count() >= limits::JOBS_OF_ONE {
            return Err(too_many("jobs"));
        }
        // The oldest that is over makes room.
        if self.jobs.len() >= 2 * limits::JOBS_OF_ALL && let Some(place) = self.jobs.iter().position(|j| j.state == State::Stopped) {
            self.jobs.remove(place);
        }
        let id = self.next_job;
        self.next_job = id.checked_add(1).unwrap_or(FIRST_JOB);
        let job = Job::new(id, sender, &entry, can, &hints, &mut self.programs, now());
        let path = job.path.clone();
        self.jobs.push(job);
        self.show_jobs().await;
        answer(call, &OwnedObjectPath::try_from(path).map_err(zbus::Error::from)?)
    }

    /// Where jobs put their files
    async fn say_places(&self) {
        let all: Vec<_> = self.jobs.iter().filter(|j| j.state != State::Stopped).filter_map(Job::goes_to).collect();
        self.signal(SERVER, KUISERVER, "jobUrlsChanged", &all).await;
    }

    async fn tell_job(&mut self, call: &Message, path: &str, interface: &str, member: &str, sender: &Sender) -> Reply {
        let place = self.jobs.iter().position(|j| j.path == path && j.state != State::Stopped).ok_or_else(denied)?;
        if !sender.may_touch(&self.jobs[place].sender) {
            return Err(denied());
        }
        let job = &mut self.jobs[place];
        let mut has_moved = false;
        match member {
            "terminate" => {
                let is_third = interface == VIEWS[1] || interface.is_empty() && call.body().signature().to_string_no_parens() != "s";
                let (error, text) = if is_third {
                    let (error, text, _) = read::<(u32, String, HashMap<String, Hint>)>(call)?;
                    (error, text)
                } else {
                    (job.error, read::<String>(call)?)
                };
                self.stop(place, error, &text, true).await;
                return answer(call, &());
            }
            "update" => {
                let hints = read::<HashMap<String, Hint>>(call)?;
                has_moved = job.update(&hint::read(hints.iter().map(|(k, v)| (&**k, v.clone())).collect()));
            }
            "setSuspended" => job.rest(read(call)?),
            "setTotalAmount" | "setProcessedAmount" => {
                let (amount, unit) = read::<(u64, String)>(call)?;
                job.amount(member == "setTotalAmount", amount, &unit);
            }
            "setPercent" => _ = job.set("percent", read::<u32>(call)?.into()),
            "setSpeed" => _ = job.set("speed", read::<u64>(call)?.into()),
            "setInfoMessage" => _ = job.set("title", cut(&read::<String>(call)?)),
            "setDestUrl" => has_moved = job.go(&read::<Hint>(call)?),
            "setError" => job.error = read(call)?,
            _ => {
                let (number, name, value) = if member == "setDescriptionField" { read::<(u32, String, String)>(call)? } else { (read(call)?, String::new(), String::new()) };
                if let Some([label, text]) = [["descriptionLabel1", "descriptionValue1"], ["descriptionLabel2", "descriptionValue2"]].get(number as usize) {
                    job.set(label, cut(&name));
                    job.set(text, cut(&value));
                }
            }
        }
        self.send_news(place);
        self.show_jobs().await;
        if has_moved {
            self.say_places().await;
        }
        if member == "setDescriptionField" { answer(call, &false) } else { answer(call, &()) }
    }

    fn send_news(&mut self, place: usize) {
        if self.panel.is_none() {
            return;
        }
        let job = &mut self.jobs[place];
        if let Some((path, news)) = job.news() {
            job.is_busy = true;
            let (id, name) = (job.id, job.sender.name.clone());
            self.send(Some(&name), Order::News(id, path, news));
        }
    }

    /// Jobs whose time has come are seen from now on. Those that were too short never are.
    async fn show_jobs(&mut self) {
        let now = Instant::now();
        while let Some(place) = self.jobs.iter().position(|j| j.shows.is_some_and(|s| s <= now)) {
            if self.jobs[place].was_short() {
                self.jobs.remove(place);
                continue;
            }
            // First come those that people see, in the order in which they have begun to see them.
            let mut job = self.jobs.remove(place);
            job.shows = None;
            let place = self.jobs.iter().take_while(|j| j.shows.is_none()).count();
            self.jobs.insert(place, job);
            self.ask_view(place).await;
        }
    }

    async fn ask_view(&mut self, place: usize) {
        if self.panel.is_none() {
            return;
        }
        let sender = self.jobs[place].sender.clone();
        self.link(&sender).await;
        let job = &mut self.jobs[place];
        let (id, request) = (job.id, job.request());
        self.send(Some(&sender.name), Order::Job(id, request));
    }

    /// `is_new_for_panel` is false if the panel finds out by itself.
    async fn stop(&mut self, place: usize, error: u32, text: &str, is_new_for_panel: bool) {
        let is_kept = self.jobs[place].stop(error, text, now());
        let id = self.jobs[place].id;
        self.show_jobs().await;
        self.say_places().await;
        // It may have come to another place.
        let Some(place) = self.jobs.iter().position(|j| j.id == id) else { return };
        if self.jobs[place].was_short() {
            self.jobs.remove(place);
            return;
        }
        if is_new_for_panel {
            self.end_view(place);
        }
        if !is_kept {
            self.jobs.remove(place);
        }
    }

    /// The last news, and that it's over. If the panel hasn't said yet where it is, this has to wait.
    fn end_view(&mut self, place: usize) {
        let job = &mut self.jobs[place];
        let View::At(path) = &job.view else { return };
        let path = path.clone();
        job.is_busy = false;
        let news = job.news();
        job.view = View::None;
        let (id, name, error, text) = (job.id, job.sender.name.clone(), job.error, job.error_text.clone());
        if let Some((path, news)) = news {
            self.send(Some(&name), Order::News(id, path, news));
        }
        self.send(Some(&name), Order::End(path, error, text));
    }

    /// People want something from a job.
    async fn ask_job(&mut self, place: usize, wish: &str) {
        let job = &mut self.jobs[place];
        if wish == "cancelRequested" && job.ends.is_none() {
            job.ends = Some(Instant::now() + job::PATIENCE);
        }
        let path = job.path.clone();
        for interface in VIEWS {
            self.signal(&path, interface, wish, &()).await;
        }
    }

    // Our own interface, for tests and for an applet that doesn't need Plasma's lists

    async fn control(&mut self, call: &Message, member: &str) -> Reply {
        let job = |jobs: &[Job], id: u32| jobs.iter().position(|j| j.id == id && j.state != State::Stopped);
        match member {
            "List" => {
                read::<()>(call)?;
                let rows: Vec<_> = self.notices.iter().map(|n| n.row(self.settings.pops_up(n, self.is_quiet), self.settings.is_remembered(n))).collect();
                return answer(call, &rows);
            }
            "Jobs" => {
                read::<()>(call)?;
                let seen = self.jobs.iter().filter(|j| j.shows.is_none());
                let rows: Vec<_> = seen.map(|j| j.row(self.settings.shows_job(&j.entry), self.settings.remembers_job(&j.entry))).collect();
                return answer(call, &rows);
            }
            "Expire" | "Dismiss" => {
                let id = read(call)?;
                if self.notices.iter().any(|n| n.id == id) {
                    self.close(id, if member == "Expire" { EXPIRED } else { DISMISSED }, true).await;
                }
            }
            "Invoke" => {
                let (id, action, token) = read::<(u32, String, String)>(call)?;
                self.invoke(id, &action, &token).await;
            }
            "Reply" => {
                let (id, text) = read::<(u32, String)>(call)?;
                if let Some(place) = self.notices.iter().position(|n| n.id == id && n.can_reply()) {
                    self.reply(place, &text).await;
                    if !self.notices[place].is_resident {
                        self.close(id, REVOKED, true).await;
                    }
                }
            }
            _ => {
                let wish = match member {
                    "Suspend" => "suspendRequested",
                    "Resume" => "resumeRequested",
                    _ => "cancelRequested",
                };
                if let Some(place) = job(&self.jobs, read(call)?) {
                    self.ask_job(place, wish).await;
                }
            }
        }
        answer(call, &())
    }

    // What happens without a call

    /// A connection has left the bus.
    pub async fn gone(&mut self, name: &str) {
        if self.senders.remove(name).is_none() {
            return;
        }
        self.watchers.retain(|w| w != name);
        self.notices.iter_mut().filter(|n| n.sender.name == name && n.has_buttons()).for_each(Notice::take_buttons);
        let had = self.wishes.len();
        self.wishes.retain(|w| w.sender.name != name);
        if self.wishes.len() != had {
            self.look().await;
        }
        while let Some(place) = self.jobs.iter().position(|j| j.sender.name == name && j.state != State::Stopped) {
            let text = Texts::load("libnotificationmanager").get("", "Application closed unexpectedly.");
            // The panel hears it from the connection that ends now.
            self.stop(place, job::DIED, &text, false).await;
        }
        self.links.remove(name);
    }

    /// The panel has started, or it has ended.
    pub async fn panel_changed(&mut self, panel: Option<String>) {
        if self.panel == panel {
            return;
        }
        self.panel = panel;
        self.links.clear();
        for job in &mut self.jobs {
            (job.view, job.is_busy) = (View::None, false);
        }
        let mut wishes = std::mem::take(&mut self.wishes);
        for wish in &mut wishes {
            wish._link = None;
            self.pass_wish(wish).await;
        }
        self.wishes = wishes;
        // What people have seen long ago doesn't pop up again. It is over for the program as well.
        self.end_old().await;
        if self.panel.is_none() {
            return self.look().await;
        }
        self.send(None, Order::IsQuiet);
        for place in 0..self.notices.len() {
            if self.notices[place].is_expired {
                continue;
            }
            // This panel may have had one with the old number.
            self.notices[place].shown = self.ids.shown();
            if self.notices[place].has_buttons() {
                let sender = self.notices[place].sender.clone();
                self.link(&sender).await;
            }
            self.show(place);
        }
        for place in 0..self.jobs.len() {
            if self.jobs[place].shows.is_none() && self.jobs[place].state != State::Stopped {
                self.ask_view(place).await;
            }
        }
    }

    async fn end_old(&mut self) {
        let now = Instant::now();
        while let Some(notice) = self.notices.iter().find(|n| n.ends.is_some_and(|e| e <= now)) {
            self.close(notice.id, EXPIRED, false).await;
        }
    }

    /// The panel says what people do.
    pub async fn said(&mut self, said: Said) {
        let place = |notices: &[Notice], shown: u32| notices.iter().position(|n| n.shown == shown);
        match said {
            Said::Closed(shown, why) => {
                let Some(place) = place(&self.notices, shown) else { return };
                let (id, name) = (self.notices[place].id, self.notices[place].sender.name.clone());
                // First the answer, then that it's over. Programs forget about it then.
                if why == REVOKED && self.notices[place].can_reply() && let Some(link) = self.links.get(&name).cloned() && link.ask_for_last().await.is_ok() {
                    let late = async {
                        Timer::after(Duration::from_secs(1)).await;
                        Err(async_channel::RecvError)
                    };
                    let mut late = pin!(late);
                    while let Ok((shown, text)) = future::or(self.replies.1.recv(), late.as_mut()).await && (shown, &*text) != (panel::LAST.0, "") {
                        self.replied(shown, &text).await;
                    }
                }
                self.close(id, why, false).await;
            }
            Said::Token(shown, token) => {
                if let Some(place) = place(&self.notices, shown) {
                    self.signal(NOTICES, NOTIFICATIONS, "ActivationToken", &(self.notices[place].id, token)).await;
                }
            }
            Said::Action(shown, action) => {
                if let Some(place) = place(&self.notices, shown) {
                    self.signal(NOTICES, NOTIFICATIONS, "ActionInvoked", &(self.notices[place].id, action)).await;
                }
            }
            Said::IsQuiet(is_quiet) => self.be_quiet(is_quiet).await,
            Said::Wish(path, wish) => {
                if let Some(place) = self.jobs.iter().position(|j| matches!(&j.view, View::At(p) if *p == path)) {
                    self.ask_job(place, &wish).await;
                }
            }
        }
    }

    pub async fn replied(&mut self, shown: u32, text: &str) {
        if let Some(place) = self.notices.iter().position(|n| n.shown == shown && n.can_reply()) {
            self.reply(place, text).await;
        }
    }

    pub async fn answered(&mut self, answer: Answer) {
        let place = |id| self.jobs.iter().position(|j| j.id == id);
        match answer {
            Answer::IsQuiet(is_quiet) => self.be_quiet(is_quiet).await,
            Answer::Job(id, path) => {
                let Some(place) = place(id).filter(|p| self.jobs[*p].view == View::Asked) else { return };
                self.jobs[place].view = path.map_or(View::None, View::At);
                if self.jobs[place].state == State::Stopped { self.end_view(place) } else { self.send_news(place) }
            }
            Answer::Refused(shown) => {
                if let Some(id) = self.notices.iter().find(|n| n.shown == shown).map(|n| n.id) {
                    self.close(id, EXPIRED, false).await;
                }
            }
            Answer::Ready(id) => {
                let Some(place) = place(id) else { return };
                self.jobs[place].is_busy = false;
                self.send_news(place);
            }
        }
    }

    /// When something has to happen, although nobody says anything
    pub fn next_time(&self) -> Option<Instant> {
        let is_alone = self.panel.is_none();
        let notices = self.notices.iter().filter(|_| is_alone).filter_map(|n| n.ends);
        let jobs = self.jobs.iter().flat_map(|j| [j.shows, j.ends]).flatten();
        // The clock can be set meanwhile.
        let quiet = self.settings.quiet_for(now()).filter(|_| is_alone).map(|left| Instant::now() + Duration::from_millis(left.min(60_000)));
        notices.chain(jobs).chain(quiet).min()
    }

    pub async fn time_has_come(&mut self) {
        self.show_jobs().await;
        let now = Instant::now();
        while let Some(place) = self.jobs.iter().position(|j| j.ends.is_some_and(|e| e <= now)) {
            // It had time to say that it has stopped.
            let text = self.jobs[place].error_text.clone();
            self.stop(place, job::CANCELED, &text, true).await;
        }
        if self.panel.is_none() {
            self.end_old().await;
            self.look().await;
        }
    }
}

fn cut(text: &str) -> Hint { limits::cut(text, limits::TITLE).into() }
