// SPDX-FileCopyrightText: 2010-2016 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Activities, and which files were used lately, in place of KDE's kactivitymanagerd. The service is
//! org.kde.ActivityManager.
mod activities;
mod apps;
mod database;
mod desktop;
mod history;
mod spies;

use activities::{Activities, Information, What};
use anyhow::Result;
use async_io::Timer;
use database::{Database, Score};
use desktop::Shortcuts;
use event_listener::Event;
use futures_lite::{StreamExt, future, stream};
use history::History;
use jiff::Timestamp;
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::mime::{self, Types};
use saphirre_kde::{keys, service};
use saphirre_kde::text::Texts;
use saphirre_kde::watch::Watch;
use spies::Opened;
use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{env, fs, process};
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream, fdo, interface};

const SECOND: Duration = Duration::from_secs(1);
const HALF_A_DAY: Duration = Duration::from_secs(12 * 60 * 60);
const SCORING: &str = "org.kde.ActivityManager.Resources.Scoring";
const TEMPLATES: &str = "org.kde.ActivityManager.ActivityTemplates";
const MODULES: [&str; 7] = ["activities", "features", "resources", "org.kde.ActivityManager.ActivityRunner", TEMPLATES, SCORING, "org.kde.ActivityManager.RunApplication"];
const PLUGINS: [&str; 7] = ["ActivityRunner", "ActivityTemplates", "GlobalShortcuts", "LibreOfficeEventSpy", "RecentlyUsedEventSpy", "ResourceScoring", "RunApplication"];

/// What others have to know.
pub enum News {
    Current(String),
    Added(String),
    Removed(String),
    Changed(String),
    Detail(What, String, String),
    Score { activity: String, agent: String, resource: String, score: Score },
    ForgotRecent(String, i32, String),
    ForgotEarlier(String, i32),
    ForgotResource(String, String, String),
    Linked(String, String, String),
    Unlinked(String, String, String),
    FilesAdded(String),
    FilesRemoved(String),
}

struct Daemon {
    activities: Activities,
    history: History,
    save: Option<Instant>,
    write: Option<Instant>,
    count: Option<Instant>,
    clean: Instant,
}

impl Daemon {
    /// When there is something to do next.
    fn next(&self) -> Instant { [self.save, self.write, self.count].into_iter().flatten().fold(self.clean, Instant::min) }

    /// Things that wait a moment, so that several of them become one.
    fn plan(&mut self) {
        let now = Instant::now();
        if self.activities.changed && self.save.is_none() {
            self.save = Some(now + SECOND);
        }
        if self.history.has_events() && self.write.is_none() {
            self.write = Some(now + SECOND);
        }
    }

    fn work(&mut self) {
        let now = Instant::now();
        let due = |time: &mut Option<Instant>| time.take_if(|t| *t <= now).is_some();
        if due(&mut self.save) {
            self.save();
        }
        if due(&mut self.write) {
            self.history.write();
            // Again a second after the last one.
            self.count = self.history.has_scores().then_some(now + 2 * SECOND);
        }
        if due(&mut self.count) {
            self.history.count(self.activities.current());
        }
        if self.clean <= now {
            self.clean = now + HALF_A_DAY;
            self.history.forget_old();
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.activities.save() {
            eprintln!("Can't save the activities: {e:#}");
        }
    }
}

#[derive(Clone)]
struct State {
    daemon: Arc<Mutex<Daemon>>,
    changed: Arc<Event>,
    shortcuts: Arc<Shortcuts>,
    data: PathBuf,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Daemon> { self.daemon.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Change something, and tell everybody before the answer goes out.
    async fn change<T>(&self, work: impl FnOnce(&mut Daemon) -> T) -> T {
        let (out, news) = {
            let mut daemon = self.lock();
            let out = work(&mut daemon);
            daemon.plan();
            let mut news = std::mem::take(&mut daemon.activities.news);
            news.append(&mut daemon.history.news);
            (out, news)
        };
        self.changed.notify(usize::MAX);
        for one in news {
            self.tell(one, true).await;
        }
        out
    }

    async fn folder(&self, member: &str, address: &str) -> zbus::Result<()> {
        let bus = &self.shortcuts.bus;
        if member == "FilesAdded" { bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", member, &address).await } else { bus.emit_signal(None::<&str>, "/", "org.kde.KDirNotify", member, &(&[address][..],)).await }
    }

    fn run(&self, activity: &str, what: &str) { desktop::run_all(&self.data.join("kactivitymanagerd/activities").join(activity).join(what)); }

    /// While we start, file managers and shortcuts don't have to hear about single changes.
    async fn tell(&self, news: News, started: bool) {
        if let Err(e) = self.try_to_tell(news, started).await {
            eprintln!("Can't tell others what changed: {e}");
        }
    }

    async fn try_to_tell(&self, news: News, started: bool) -> zbus::Result<()> {
        let at = |path: &'static str| SignalEmitter::new(&self.shortcuts.bus, path);
        let activities = at("/ActivityManager/Activities")?;
        let scoring = at("/ActivityManager/Resources/Scoring")?;
        let linking = at("/ActivityManager/Resources/Linking")?;
        match news {
            News::Current(id) => {
                ActivitiesObject::current_activity_changed(&activities, &id).await?;
                if started { self.folder("FilesAdded", "activities:/current").await } else { Ok(()) }
            }
            News::Added(id) => {
                ActivitiesObject::activity_added(&activities, &id).await?;
                if started {
                    self.folder("FilesAdded", "activities:/").await?;
                    let name = self.lock().activities.get(What::Name, &id);
                    self.shortcuts.add(&id, &name).await;
                }
                Ok(())
            }
            News::Removed(id) => {
                ActivitiesObject::activity_removed(&activities, &id).await?;
                self.folder("FilesRemoved", &format!("activities:/{id}")).await?;
                self.shortcuts.remove(&id).await;
                Ok(())
            }
            News::Changed(id) => ActivitiesObject::activity_changed(&activities, &id).await,
            News::Detail(What::Name, id, value) => ActivitiesObject::activity_name_changed(&activities, &id, &value).await,
            News::Detail(What::Description, id, value) => ActivitiesObject::activity_description_changed(&activities, &id, &value).await,
            News::Detail(What::Icon, id, value) => ActivitiesObject::activity_icon_changed(&activities, &id, &value).await,
            News::Score { activity, agent, resource, score } => ScoringObject::resource_score_updated(&scoring, &activity, &agent, &resource, score.value, score.last, score.first).await,
            News::ForgotRecent(activity, count, what) => ScoringObject::recent_stats_deleted(&scoring, &activity, count, &what).await,
            News::ForgotEarlier(activity, months) => ScoringObject::earlier_stats_deleted(&scoring, &activity, months).await,
            News::ForgotResource(activity, agent, resource) => ScoringObject::resource_score_deleted(&scoring, &activity, &agent, &resource).await,
            News::Linked(agent, resource, activity) => LinkingObject::resource_linked_to_activity(&linking, &agent, &resource, &activity).await,
            News::Unlinked(agent, resource, activity) => LinkingObject::resource_unlinked_from_activity(&linking, &agent, &resource, &activity).await,
            News::FilesAdded(address) => self.folder("FilesAdded", &address).await,
            News::FilesRemoved(address) => self.folder("FilesRemoved", &address).await,
        }
    }

    async fn opened(&self, file: Opened) {
        self.change(|d| {
            d.history.happened(d.activities.current(), &file.agent, &file.resource, 0);
            d.history.set_type(&file.resource, &file.kind);
            d.history.set_title(&file.resource, &file.title);
        }).await;
    }
}

struct Application;

#[interface(name = "org.kde.ActivityManager.Application")]
impl Application {
    #[zbus(name = "quit")]
    fn quit(&self) { process::exit(0) }

    #[zbus(name = "loadPlugin")]
    fn load_plugin(&self, plugin: &str) -> bool { plugin.strip_prefix("org.kde.ActivityManager.").is_some_and(|p| PLUGINS.contains(&p)) }

    #[zbus(name = "serviceVersion")]
    fn service_version(&self) -> &str { "6.8.4" }
}

struct ActivitiesObject(State);

#[interface(name = "org.kde.ActivityManager.Activities")]
impl ActivitiesObject {
    fn current_activity(&self) -> String { self.0.lock().activities.current().into() }

    async fn set_current_activity(&self, activity: &str) -> bool { self.0.change(|d| !activity.is_empty() && d.activities.set_current(activity)).await }

    async fn previous_activity(&self) -> bool { self.0.change(|d| d.activities.go(false)).await }

    async fn next_activity(&self) -> bool { self.0.change(|d| d.activities.go(true)).await }

    async fn add_activity(&self, name: &str) -> fdo::Result<String> {
        self.0.change(|d| if d.activities.is_empty() || d.activities.may_change() { d.activities.add(name) } else { Ok(String::new()) }).await.map_err(|e| fdo::Error::Failed(format!("{e:#}")))
    }

    async fn remove_activity(&self, activity: &str) {
        self.0.change(|d| {
            if d.activities.may_change() {
                d.activities.remove(activity);
                d.save();
            }
        }).await;
    }

    fn list_activities(&self) -> Vec<String> { self.0.lock().activities.list().to_vec() }

    fn list_activities_with_information(&self) -> Vec<Information> {
        let daemon = self.0.lock();
        daemon.activities.list().iter().map(|id| daemon.activities.information(id)).collect()
    }

    fn activity_information(&self, activity: &str) -> (Information,) { (self.0.lock().activities.information(activity),) }

    fn activity_name(&self, activity: &str) -> String { self.0.lock().activities.get(What::Name, activity) }

    async fn set_activity_name(&self, activity: &str, name: &str) { self.0.change(|d| d.activities.set(What::Name, activity, name)).await }

    fn activity_description(&self, activity: &str) -> String { self.0.lock().activities.get(What::Description, activity) }

    async fn set_activity_description(&self, activity: &str, description: &str) { self.0.change(|d| d.activities.set(What::Description, activity, description)).await }

    fn activity_icon(&self, activity: &str) -> String { self.0.lock().activities.get(What::Icon, activity) }

    async fn set_activity_icon(&self, activity: &str, icon: &str) { self.0.change(|d| d.activities.set(What::Icon, activity, icon)).await }

    #[zbus(signal)]
    async fn current_activity_changed(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_added(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_started(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_stopped(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_removed(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_changed(emitter: &SignalEmitter<'_>, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_name_changed(emitter: &SignalEmitter<'_>, activity: &str, name: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_description_changed(emitter: &SignalEmitter<'_>, activity: &str, description: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activity_icon_changed(emitter: &SignalEmitter<'_>, activity: &str, icon: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn activities_sort_order_changed(emitter: &SignalEmitter<'_>, activities: Vec<Information>) -> zbus::Result<()>;
}

struct ResourcesObject(State);

#[interface(name = "org.kde.ActivityManager.Resources")]
impl ResourcesObject {
    async fn register_resource_event(&self, application: &str, _window: u32, uri: &str, event: u32) { self.0.change(|d| d.history.happened(d.activities.current(), application, uri, event)).await }

    fn register_resource_mimetype(&self, uri: &str, mimetype: &str) { self.0.lock().history.set_type(uri, mimetype); }

    fn register_resource_title(&self, uri: &str, title: &str) { self.0.lock().history.set_title(uri, title); }
}

struct LinkingObject(State);

#[interface(name = "org.kde.ActivityManager.ResourcesLinking")]
impl LinkingObject {
    async fn link_resource_to_activity(&self, agent: &str, resource: &str, activity: &str) { self.0.change(|d| d.history.link(&d.activities, agent, resource, activity)).await }

    async fn unlink_resource_from_activity(&self, agent: &str, resource: &str, activity: &str) { self.0.change(|d| d.history.unlink(&d.activities, agent, resource, activity)).await }

    fn is_resource_linked_to_activity(&self, agent: &str, resource: &str, activity: &str) -> bool {
        let daemon = self.0.lock();
        daemon.history.is_linked(&daemon.activities, agent, resource, activity)
    }

    #[zbus(signal)]
    async fn resource_linked_to_activity(emitter: &SignalEmitter<'_>, agent: &str, resource: &str, activity: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn resource_unlinked_from_activity(emitter: &SignalEmitter<'_>, agent: &str, resource: &str, activity: &str) -> zbus::Result<()>;
}

struct ScoringObject(State);

#[interface(name = "org.kde.ActivityManager.ResourcesScoring")]
impl ScoringObject {
    async fn delete_stats_for_resource(&self, activity: &str, client: &str, resource: &str) {
        self.0.change(|d| d.history.forget_resource(d.activities.current(), activity, client, resource)).await;
    }

    async fn delete_recent_stats(&self, activity: &str, count: i32, what: &str) { self.0.change(|d| d.history.forget_recent(activity, count, what)).await }

    async fn delete_earlier_stats(&self, activity: &str, months: i32) { self.0.change(|d| d.history.forget_earlier(activity, months)).await }

    #[zbus(signal)]
    async fn resource_score_updated(emitter: &SignalEmitter<'_>, activity: &str, client: &str, resource: &str, score: f64, last_update: u32, first_update: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn resource_score_deleted(emitter: &SignalEmitter<'_>, activity: &str, client: &str, resource: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn recent_stats_deleted(emitter: &SignalEmitter<'_>, activity: &str, count: i32, what: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn earlier_stats_deleted(emitter: &SignalEmitter<'_>, activity: &str, months: i32) -> zbus::Result<()>;
}

struct FeaturesObject(State);

/// `module/what/which`
fn feature(key: &str) -> (&str, Vec<&str>) {
    let mut parts = key.split('/');
    (parts.next().unwrap_or_default(), parts.collect())
}

fn meant<'a>(daemon: &'a Daemon, activity: &'a str) -> &'a str { if matches!(activity, "activity" | "current") { daemon.activities.current() } else { activity } }

#[interface(name = "org.kde.ActivityManager.Features")]
impl FeaturesObject {
    fn is_feature_operational(&self, feature_: &str) -> bool {
        match feature(feature_) {
            (SCORING, rest) => match rest[..] {
                ["isOTR", activity] => matches!(activity, "activity" | "current") || self.0.lock().activities.list().iter().any(|a| a == activity),
                ["isOTR", ..] => true,
                _ => false,
            },
            _ => false,
        }
    }

    fn list_features(&self, module: &str) -> Vec<String> {
        match feature(module) {
            ("", _) if module.is_empty() => MODULES.map(String::from).to_vec(),
            (SCORING, rest) => match rest.first() {
                None | Some(&"") => vec!["isOTR/".into()],
                Some(&"isOTR") => self.0.lock().activities.list().to_vec(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn get_value(&self, feature_: &str) -> fdo::Result<Value<'static>> {
        Ok(match feature(feature_) {
            (SCORING, rest) => {
                let daemon = self.0.lock();
                matches!(rest[..], ["isOTR", activity] if daemon.history.is_private(meant(&daemon, activity))).into()
            }
            (TEMPLATES, rest) => {
                let (config, group) = (Config::open("kactivitymanagerd-pluginsrc"), |id: &str| format!("Plugin-{TEMPLATES}{INSIDE}{id}"));
                match rest[..] {
                    [] => "".into(),
                    [id, key] => config.get(&group(id), key, String::new()).into(),
                    [id, ..] => config.keys(&group(id)).into(),
                }
            }
            _ => return Err(fdo::Error::Failed("There is no such feature".into())),
        })
    }

    fn set_value(&self, feature_: &str, value: Value<'_>) {
        if let (SCORING, rest) = feature(feature_) && let ["isOTR", activity] = rest[..] {
            let mut daemon = self.0.lock();
            let activity = meant(&daemon, activity).to_owned();
            daemon.history.set_private(&activity, is_true(&value));
        }
    }
}

/// As Qt sees it.
fn is_true(value: &Value) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Str(s) => !matches!(s.to_lowercase().as_str(), "" | "0" | "false"),
        Value::Value(v) => is_true(v),
        Value::U8(n) => *n != 0,
        Value::I32(n) => *n != 0,
        Value::U32(n) => *n != 0,
        Value::I64(n) => *n != 0,
        Value::U64(n) => *n != 0,
        Value::F64(n) => *n != 0.,
        _ => false,
    }
}

/// Lets the launcher find activities.
struct Runner(State);

type Match = (String, String, String, i32, f64, HashMap<String, OwnedValue>);

#[interface(name = "org.kde.krunner1")]
impl Runner {
    #[zbus(name = "Match")]
    fn find(&self, query: &str) -> Vec<Match> {
        let (texts, query) = (&self.0.shortcuts.texts, query.trim().to_lowercase());
        // "activity work" and "work" mean the same.
        let words = ["activity".to_owned(), texts.get("KRunner keyword", "activity").to_lowercase()];
        let term = words.iter().find_map(|w| query.strip_prefix(w.as_str())).unwrap_or(&query).trim();
        if term.is_empty() {
            return Vec::new();
        }
        let daemon = self.0.lock();
        daemon.activities.list().iter().filter(|id| *id != daemon.activities.current()).filter_map(|id| {
            let (_, name, _, icon, _) = daemon.activities.information(id);
            let lower = name.to_lowercase();
            let relevance = if lower == term { 1. } else if lower.starts_with(term) { 0.9 } else if lower.contains(term) { 0.7 } else { return None };
            Some((id.clone(), texts.get("", "Switch to \"%1\"").replace("%1", &name), icon, 100, relevance, HashMap::new()))
        }).collect()
    }

    fn actions(&self) -> Vec<(String, String, String)> { Vec::new() }

    async fn run(&self, id: &str, _action: &str) { self.0.change(|d| d.activities.set_current(id)).await; }

    fn config(&self) -> HashMap<&str, Value<'_>> { HashMap::from([("MinLetterCount", 3i32.into())]) }

    fn teardown(&self) {}

    fn set_activation_token(&self, _token: &str) {}
}

/// Everything that waits for a while.
async fn later(state: &State) -> Result<()> {
    loop {
        let changed = state.changed.listen();
        let next = state.lock().next();
        if next <= Instant::now() {
            state.change(Daemon::work).await;
            continue;
        }
        future::or(async { Timer::at(next).await; }, changed).await;
    }
}

/// Start what belongs to an activity when it becomes the current one.
async fn programs(state: &State) -> Result<()> {
    let mut last = String::new();
    loop {
        let changed = state.changed.listen();
        let current = state.lock().activities.current().to_owned();
        if current != last {
            if !last.is_empty() {
                state.run(&last, "deactivated");
            }
            state.run(&current, "activated");
            last = current;
        }
        changed.await;
    }
}

async fn settings(state: &State) -> Result<()> {
    let bus = &state.shortcuts.bus;
    let path = Config::open("kactivitymanagerd-pluginsrc").bus_path();
    let rule = MatchRule::builder().msg_type(Type::Signal).path(path)?.interface("org.kde.kconfig.notify")?.member("ConfigChanged")?.build();
    let mut changes = MessageStream::for_match_rule(rule, bus, None).await?;
    while changes.next().await.is_some() {
        state.change(|d| d.history.read_rules()).await;
    }
    Ok(())
}

/// `known` are the identifiers and names from the start. Whoever comes later is told to `kglobalaccel` right away.
async fn pressed(state: &State, known: Vec<(String, String)>) -> Result<()> {
    let bus = &state.shortcuts.bus;
    let rule = MatchRule::builder().msg_type(Type::Signal).path("/component/ActivityManager")?.interface("org.kde.kglobalaccel.Component")?.member("globalShortcutPressed")?.build();
    let keys = MessageStream::for_match_rule(rule, bus, None).await?;
    let mut both = pin!(stream::or(keys::forgotten(bus).await?.map(|()| None), keys.map(Some)));
    for (id, name) in known {
        state.shortcuts.add(&id, &name).await;
    }
    while let Some(message) = both.next().await {
        let Some(message) = message else {
            let all: Vec<_> = {
                let activities = &state.lock().activities;
                activities.list().iter().map(|id| (id.clone(), activities.get(What::Name, id))).collect()
            };
            for (id, name) in all {
                state.shortcuts.add(&id, &name).await;
            }
            continue;
        };
        if let Ok((_, action, _)) = message?.body().deserialize::<(String, String, i64)>() && let Some(id) = desktop::activity_of(&action) {
            state.change(|d| d.activities.set_current(id)).await;
        }
    }
    Ok(())
}

async fn spies(state: &State) -> Result<()> {
    let office = env::var_os("XDG_CONFIG_HOME").map_or_else(|| env::home_dir().unwrap_or_default().join(".config"), PathBuf::from).join("libreoffice/4/user/registrymodifications.xcu");
    let mut files = vec![state.data.join("recently-used.xbel")];
    let mut last = None;
    if office.exists() {
        last = fs::read_to_string(&office).ok().and_then(|t| spies::libreoffice(&t).ok()).flatten();
        files.push(office);
    }
    let watch = Watch::new(&files)?;
    let mut since = Timestamp::now();
    loop {
        let changed = watch.next().await?;
        let Ok(text) = fs::read_to_string(&files[changed]) else { continue };
        if changed == 0 {
            if let Ok(all) = spies::recently_used(&text, since, &apps::all()) {
                since = Timestamp::now();
                for file in all {
                    state.opened(file).await;
                }
            }
        } else if let Ok(first) = spies::libreoffice(&text) {
            if let Some(address) = first.as_ref().filter(|f| last.as_ref() != Some(f)) && let Some(file) = spies::opened_with_libreoffice(address, &Types::load()) {
                state.opened(file).await;
            }
            last = first;
        }
    }
}

/// One of these can fail without the others.
async fn alone(what: &str, work: impl Future<Output = Result<()>>) -> Result<()> {
    if let Err(e) = work.await {
        eprintln!("{what}: {e:#}");
    }
    future::pending().await
}

async fn work(bus: &Connection) -> Result<()> {
    let data = mime::data_folders().remove(0);
    let database = Database::open(data.clone()).inspect_err(|e| eprintln!("Can't remember which files are used: {e:#}")).ok();
    let texts = Texts::load("kactivities6");
    let mut activities = Activities::load();
    if activities.is_empty() {
        for name in Config::open("kdeglobals").get("Activities", "defaultActivityName", vec![texts.get("", "Default")]) {
            activities.add(&name)?;
        }
    }
    let known = activities.list().iter().map(|id| (id.clone(), activities.get(What::Name, id))).collect();
    let mut history = History::load(database);
    let mut news = std::mem::take(&mut activities.news);
    news.append(&mut history.news);
    let daemon = Daemon { activities, history, save: None, write: None, count: None, clean: Instant::now() + HALF_A_DAY };
    let shortcuts = Shortcuts { bus: bus.clone(), texts };
    let state = State { daemon: Arc::new(Mutex::new(daemon)), changed: Arc::default(), shortcuts: Arc::new(shortcuts), data };
    let objects = bus.object_server();
    objects.at("/ActivityManager", Application).await?;
    objects.at("/ActivityManager/Activities", ActivitiesObject(state.clone())).await?;
    objects.at("/ActivityManager/Resources", ResourcesObject(state.clone())).await?;
    objects.at("/ActivityManager/Resources/Linking", LinkingObject(state.clone())).await?;
    objects.at("/ActivityManager/Resources/Scoring", ScoringObject(state.clone())).await?;
    objects.at("/ActivityManager/Features", FeaturesObject(state.clone())).await?;
    objects.at("/runner", Runner(state.clone())).await?;
    match bus.request_name_with_flags("org.kde.ActivityManager", RequestNameFlags::DoNotQueue.into()).await {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(_) | Err(zbus::Error::NameTaken) => return Ok(()),
        Err(e) => return Err(e.into()),
    }
    bus.request_name_with_flags("org.kde.runners.activities", RequestNameFlags::DoNotQueue.into()).await?;
    state.lock().plan();
    for one in news {
        state.tell(one, false).await;
    }
    let first = future::or(later(&state), alone("Programs of activities", programs(&state)));
    let second = future::or(alone("Settings", settings(&state)), alone("Shortcuts", pressed(&state, known)));
    future::or(future::or(first, second), alone("Files opened by other programs", spies(&state))).await
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
