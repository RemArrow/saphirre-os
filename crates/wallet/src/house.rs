// SPDX-FileCopyrightText: 2002-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2008 Michael Leupold <lemma@confuego.org>
// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Everything around the wallets: questions to the user, files, and who hears about what.
use crate::file::{self, Attempt, Folders, Lock, Problem, Secret};
use crate::kwallet::Users;
use crate::safe::{self, News, Opened, Safe};
use crate::secrets::{self, Guests};
use anyhow::{Context, Result, bail, ensure};
use async_io::Timer;
use event_listener::Event;
use futures_lite::{StreamExt, future};
use saphirre_kde::ask::{Ask, Field, Reply, Window};
use saphirre_kde::config::Config;
use saphirre_kde::notify;
use saphirre_kde::service;
use saphirre_kde::plain::plain;
use saphirre_kde::text::{QtTexts, Texts, fill, html};
use saphirre_kde::watch::Folders as Watch;
use std::collections::{BTreeSet, HashMap};
use std::os::unix::fs::DirBuilderExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zbus::Connection;
use zbus::fdo::DBusProxy;
use zbus::names::OwnedUniqueName;
use zeroize::Zeroizing;

/// So that several changes are written at once
const SOON: Duration = Duration::from_millis(500);
/// If the disk was full
const LATER: Duration = Duration::from_secs(30);
/// Files that somebody else is still writing
const QUIET: Duration = Duration::from_millis(200);
/// Every new wallet of KDE's has these.
const FIRST_FOLDERS: [&str; 2] = ["Passwords", "Form Data"];
/// More than a year is the same as never.
const LONGEST: u64 = 60 * 24 * 365;
/// Nobody has that many. A program that goes wrong could make some.
const MOST: usize = 100;

pub fn settings() -> Config { Config::open("kwalletrc") }

/// The one for everything, or only for networks
pub fn default_wallet() -> String { settings().get("Wallet", "Default Wallet", "kdewallet".to_owned()) }

/// The one that opens with the login
pub fn local_wallet() -> String {
    let settings = settings();
    if settings.get("Wallet", "Use One Wallet", true) { default_wallet() } else { settings.get("Wallet", "Local Wallet", "localwallet".to_owned()) }
}

pub fn is_on() -> bool { settings().get("Wallet", "Enabled", true) }

/// The user could want another program to keep the passwords. KDE's kwalletd6 talks to those.
pub fn is_ours() -> bool { settings().get("KSecretD", "Enabled", true) }

/// A wallet that somebody waits for
#[derive(Default)]
struct Opening {
    result: Mutex<Option<bool>>,
    over: Event,
    /// Somebody else wants it, too.
    again: Event,
    /// How many wait for it
    waiting: AtomicUsize,
}

struct Waiting<'a>(&'a Opening);

impl<'a> Waiting<'a> {
    fn new(opening: &'a Opening) -> Self {
        opening.waiting.fetch_add(1, Ordering::Relaxed);
        Self(opening)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) { self.0.waiting.fetch_sub(1, Ordering::Relaxed); }
}

pub struct House {
    pub bus: Connection,
    safe: Mutex<Safe>,
    pub users: Mutex<Users>,
    pub guests: Mutex<Guests>,
    openings: Mutex<HashMap<String, Arc<Opening>>>,
    /// Only one window at a time
    turn: async_lock::Mutex<()>,
    telling: async_lock::Mutex<()>,
    writing: async_lock::Mutex<()>,
    /// There's something to write, or a wallet that has to be closed at some time.
    changed: Event,
    /// Programs that have something here for as long as they are on the bus
    known: Mutex<BTreeSet<OwnedUniqueName>>,
}

pub type Home = Arc<House>;

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> { mutex.lock().unwrap_or_else(PoisonError::into_inner) }

fn texts() -> Texts { Texts::load("kwalletd6") }

/// Without the letters that open something with Alt
fn button(text: &str) -> String { text.replace('&', "") }

impl House {
    pub fn new(bus: &Connection) -> Self {
        Self {
            bus: bus.clone(),
            safe: Mutex::new(Safe::new(safe::folder())),
            users: Mutex::default(),
            guests: Mutex::default(),
            openings: Mutex::default(),
            turn: async_lock::Mutex::default(),
            telling: async_lock::Mutex::default(),
            writing: async_lock::Mutex::default(),
            changed: Event::new(),
            known: Mutex::default(),
        }
    }

    pub fn safe(&self) -> MutexGuard<'_, Safe> { locked(&self.safe) }

    /// Forgets everything that this program has when it's gone.
    pub fn look_after(self: &Arc<Self>, who: OwnedUniqueName) {
        if !locked(&self.known).insert(who.clone()) {
            return;
        }
        let home = self.clone();
        self.bus.executor().spawn(async move {
            if let Err(e) = home.wait_for_end(&who).await {
                eprintln!("nobody says when {who} is gone: {e:#}");
                return;
            }
            secrets::left(&home, &who).await;
            locked(&home.users).left(&who);
            locked(&home.known).remove(&who);
        }, "waiting for a program to end").detach();
    }

    async fn wait_for_end(&self, who: &OwnedUniqueName) -> Result<()> {
        let mut owners = service::owners(&self.bus, &[(0, who)]).await?;
        // It could have been too fast for us.
        if DBusProxy::new(&self.bus).await?.name_has_owner(who.inner().clone().into()).await? {
            owners.next().await;
        }
        Ok(())
    }

    /// The same for the setter of a property. The bus lets nobody change what's on it until that is through, and telling can
    /// need just that.
    pub fn tell_later(self: &Arc<Self>, news: Vec<News>) {
        let home = self.clone();
        self.bus.executor().spawn(async move { home.tell(news).await }, "telling what's new").detach();
    }

    /// Tells everybody what is new, and has it written.
    pub async fn tell(self: &Arc<Self>, news: Vec<News>) {
        if news.is_empty() {
            return;
        }
        self.changed.notify(usize::MAX);
        let _turn = self.telling.lock().await;
        if let Err(e) = secrets::tell(self, &news).await {
            eprintln!("nobody hears what's new: {e:#}");
        }
        if let Err(e) = crate::kwallet::tell(self, &news).await {
            eprintln!("KDE's programs don't hear what's new: {e:#}");
        }
    }

    /// Whether it's open now. If it isn't, the user is asked for the password.
    pub async fn open(self: &Arc<Self>, name: &str) -> bool {
        if !is_on() || name.is_empty() {
            return false;
        }
        if self.safe().is_open(name) {
            return true;
        }
        let known = locked(&self.openings).get(name).cloned();
        let opening = if let Some(opening) = known {
            opening.again.notify(usize::MAX);
            opening
        } else {
            let opening = Arc::new(Opening::default());
            locked(&self.openings).insert(name.into(), opening.clone());
            let (home, name, own) = (self.clone(), name.to_owned(), opening.clone());
            // It goes on when whoever wanted it has gone.
            self.bus.executor().spawn(async move {
                let result = home.unlock(&name, &own).await.inspect_err(|e| eprintln!("{name} doesn't open: {e:#}")).unwrap_or(false);
                locked(&home.openings).remove(&name);
                *locked(&own.result) = Some(result);
                own.over.notify(usize::MAX);
            }, "opening a wallet").detach();
            opening
        };
        let _waiting = Waiting::new(&opening);
        loop {
            let over = opening.over.listen();
            if let Some(result) = *locked(&opening.result) {
                return result;
            }
            over.await;
        }
    }

    /// Nothing if the user doesn't want to say it
    async fn ask(&self, ask: &Ask, again: &Event) -> Result<Option<Reply>> {
        let window = Window::open(ask, None).await?;
        let forward = async {
            loop {
                again.listen().await;
                window.come_forward().await;
            }
        };
        Ok(future::or(window.reply(), forward).await)
    }

    /// Something that people can only read
    async fn say(&self, text: &str) -> Result<()> {
        let ask = Ask { title: texts().get("", "KDE Wallet Service"), text: plain(text), icon: "kwalletmanager".into(), ..Ask::default() };
        self.ask(&ask, &Event::new()).await?;
        Ok(())
    }

    async fn attempt(&self, name: &str, with: Attempt) -> Result<Opened, Problem> {
        let files = self.safe().files(name);
        // Checking a password takes a moment.
        blocking::unblock(move || files.open(&with)).await
    }

    async fn unlock(self: &Arc<Self>, name: &str, opening: &Opening) -> Result<bool> {
        let _turn = self.turn.lock().await;
        let again = &opening.again;
        if self.safe().is_open(name) {
            return Ok(true);
        }
        let files = self.safe().files(name);
        let opened = if files.is_wallet() {
            // One without a password opens without a question.
            match self.attempt(name, Attempt::Password(Zeroizing::default())).await {
                Ok(opened) => Some(opened),
                Err(Problem::WrongPassword) => self.ask_for_password(name, again).await?,
                Err(problem) => {
                    let words = texts();
                    let text = words.get("", "<qt>Error opening the wallet '<b>%1</b>'. Please try again.<br />(Error code %2: %3)</qt>");
                    self.say(&fill(&text, &[&html(name), &(problem as i32).to_string(), &words.get("", problem.text())])).await?;
                    None
                }
            }
        } else {
            // Nobody should get a new wallet that they don't want any more.
            let is_wanted = || opening.waiting.load(Ordering::Relaxed) > 0;
            if !is_wanted() {
                return Ok(false);
            }
            ensure!(self.safe().names().len() < MOST, "there are too many wallets");
            let default = [local_wallet(), default_wallet()];
            let words = texts();
            let text = if default.iter().any(|d| d == name) {
                words.get("", "KDE has requested to open the wallet. This is used to store sensitive data in a secure fashion. Please enter a password to use with this wallet or click cancel to deny the application's request.")
            } else {
                fill(&words.get("", "<qt>KDE has requested to create a new wallet named '<b>%1</b>'. Please choose a password for this wallet, or cancel to deny the application's request.</qt>"), &[&html(name)])
            };
            match self.ask_for_new(&text, again).await?.filter(|_| is_wanted()) {
                Some(password) => Some(self.create(name, Some(password), None).await?),
                None => None,
            }
        };
        let Some(opened) = opened else { return Ok(false) };
        self.opened(name, opened).await;
        Ok(true)
    }

    async fn opened(self: &Arc<Self>, name: &str, opened: Opened) {
        let news = self.safe().opened(name, opened);
        // The first wallet that somebody wants is the one for everything.
        let mut settings = settings();
        if settings.get("Wallet", "First Use", true) {
            if !self.safe().names().contains(&default_wallet()) {
                settings.set("Wallet", "Default Wallet", &name.to_owned());
            }
            settings.set("Wallet", "First Use", &false);
            if let Err(e) = settings.saved().await {
                eprintln!("the settings: {e:#}");
            }
        }
        self.tell(news).await;
    }

    async fn ask_for_password(&self, name: &str, again: &Event) -> Result<Option<Opened>> {
        let words = texts();
        let mut ask = Ask {
            title: words.get("", "KDE Wallet Service"),
            text: plain(&fill(&words.get("", "<qt>KDE has requested to open the wallet '<b>%1</b>'. Please enter the password for this wallet below.</qt>"), &[&html(name)])),
            icon: "kwalletmanager".into(),
            fields: vec![Field { label: QtTexts::load("kwidgetsaddons6_qt").get("@label:textbox", "Password:"), ..Field::default() }],
            ..Ask::default()
        };
        loop {
            let Some(reply) = self.ask(&ask, again).await? else { return Ok(None) };
            match self.attempt(name, Attempt::Password(Zeroizing::new(reply.text().into()))).await {
                Ok(opened) => return Ok(Some(opened)),
                Err(problem) => {
                    let text = words.get("", "<qt>Error opening the wallet '<b>%1</b>'. Please try again.<br />(Error code %2: %3)</qt>");
                    ask.text = plain(&fill(&text, &[&html(name), &(problem as i32).to_string(), &words.get("", problem.text())]));
                }
            }
        }
    }

    async fn ask_for_new(&self, text: &str, again: &Event) -> Result<Option<Zeroizing<String>>> {
        let words = texts();
        let differs = QtTexts::load("kwidgetsaddons6_qt").get("KNewPasswordDialog", "Passwords do not match.");
        let field = |label: &str, again| Field { label: button(&words.get("", label)), again, hint: if again { differs.clone() } else { String::new() }, ..Field::default() };
        let ask = Ask {
            title: words.get("", "KDE Wallet Service"),
            text: plain(text),
            icon: "kwalletmanager".into(),
            fields: vec![field("Enter a new password:", false), field("Verify password:", true)],
            ..Ask::default()
        };
        Ok(self.ask(&ask, again).await?.map(|reply| Zeroizing::new(reply.text().into())))
    }

    /// A new file, before anything is in it
    async fn create(&self, name: &str, password: Option<Zeroizing<String>>, key: Option<Secret>) -> Result<Opened> {
        let files = self.safe().files(name);
        blocking::unblock(move || {
            let lock = match (password, key) {
                (Some(password), _) => files.key(&password)?,
                (_, Some(key)) => files.key_of_login(key)?,
                _ => bail!("nothing to close it with"),
            };
            let folders: Folders = FIRST_FOLDERS.map(|f| (f.to_owned(), Default::default())).into();
            files.begin(folders, lock)
        }).await
    }

    /// The login knows what opens the user's wallet. A new user gets one.
    pub async fn login(self: &Arc<Self>, key: Secret) -> Result<()> {
        let name = local_wallet();
        let is_there = self.safe().files(&name).is_wallet();
        let opened = if is_there { self.attempt(&name, Attempt::Key(key)).await.context("another password than the login's")? } else { self.create(&name, None, Some(key)).await? };
        let news = self.safe().opened(&name, opened);
        self.tell(news).await;
        Ok(())
    }

    pub async fn change_password(self: &Arc<Self>, name: &str) -> Result<()> {
        let was_open = self.safe().is_open(name);
        let words = texts();
        if !self.open(name).await {
            return self.say(&words.get("", "Unable to open wallet. The wallet must be opened in order to change the password.")).await;
        }
        let done = async {
            let _turn = self.turn.lock().await;
            let gpg = {
                let safe = self.safe();
                let open = safe.path(name).and_then(|p| safe.all.get(p)?.open.as_ref()).context("it's locked")?;
                if let Lock::Gpg(key) = &open.lock { Some(key.clone()) } else { None }
            };
            if let Some(key) = gpg {
                let text = words.get("", "<qt>The <b>%1</b> wallet is encrypted using GPG key <b>%2</b>. Please use <b>GPG</b> tools to change the passphrase associated to that key.</qt>");
                return self.say(&fill(&text, &[&html(name), &key])).await;
            }
            let text = fill(&words.get("", "<qt>Please choose a new password for the wallet '<b>%1</b>'.</qt>"), &[&html(name)]);
            let Some(password) = self.ask_for_new(&text, &Event::new()).await? else { return Ok(()) };
            if let Err(e) = self.set_password(name, password).await {
                eprintln!("no new password for {name}: {e:#}");
                self.say(&words.get("", "Error re-encrypting the wallet. Password was not changed.")).await?;
            }
            Ok(())
        };
        let done = done.await;
        if !was_open {
            self.lock(name).await?;
        }
        done
    }

    async fn set_password(&self, name: &str, password: Zeroizing<String>) -> Result<()> {
        let salt = {
            let mut safe = self.safe();
            let open = safe.named(name).and_then(|w| w.open.as_ref()).context("it's locked")?;
            if let Lock::Key(_, salt) = &open.lock { salt.clone() } else { bail!("gpg has the password") }
        };
        let lock = blocking::unblock(move || Lock::Key(file::key(&password, &salt), salt)).await;
        let old = {
            let mut safe = self.safe();
            let wallet = safe.named(name).context("it's gone")?;
            let open = wallet.open.as_mut().context("it's locked")?;
            wallet.changed.get_or_insert_with(Instant::now);
            std::mem::replace(&mut open.lock, lock)
        };
        let done = self.write(name).await;
        if done.is_err() && let Some(open) = self.safe().named(name).and_then(|w| w.open.as_mut()) {
            open.lock = old;
        }
        done
    }

    /// Writes what is new about this wallet, if there is something.
    pub async fn write(&self, name: &str) -> Result<()> {
        let _turn = self.writing.lock().await;
        let (files, mut save) = {
            let mut safe = self.safe();
            let files = safe.files(name);
            let Some(save) = safe.named(name).map(|w| w.save()).transpose()?.flatten() else { return Ok(()) };
            (files, save)
        };
        let (save, done) = blocking::unblock(move || {
            let done = files.save(&mut save);
            (save, done)
        }).await;
        if let Some(wallet) = self.safe().named(name) {
            wallet.saved(&save, done.is_err().then(|| Instant::now() + LATER));
        }
        done
    }

    /// The user hears about it when something can't be written.
    async fn write_or_say(&self, name: &str) -> bool {
        let Err(e) = self.write(name).await else { return true };
        eprintln!("{name} isn't written: {e:#}");
        let bus = self.bus.clone();
        let text = fill(&texts().get("", "Failed to sync wallet <b>%1</b> to disk. Error codes are:\nRC <b>%2</b>\nSF <b>%3</b>. Please file a BUG report using this information to bugs.kde.org"), &[&html(name), "-1", &html(&format!("{e:#}"))]);
        self.bus.executor().spawn(async move {
            // What KDE's says after that is about KDE's.
            let text = text.split(". ").next().unwrap_or_default().to_owned();
            if let Err(e) = notify::ask(&bus, &notify::Event::new("ksecretd", "syncFailed"), notify::Words { text, ..Default::default() }).await {
                eprintln!("nobody hears that a wallet isn't written: {e:#}");
            }
        }, "a wallet isn't written").detach();
        false
    }

    /// Nothing gets lost. A wallet that can't be written stays open.
    pub async fn lock(self: &Arc<Self>, name: &str) -> Result<()> {
        ensure!(self.write_or_say(name).await, "it can't be written");
        let news = {
            let mut safe = self.safe();
            let path = safe.path(name).context("no such wallet")?.to_owned();
            ensure!(safe.wallet(&path)?.changed.is_none(), "there's something new in it");
            safe.lock(&path)
        };
        self.tell(news.into_iter().collect()).await;
        Ok(())
    }

    pub async fn lock_all(self: &Arc<Self>) {
        let open: Vec<_> = self.safe().all.values().filter(|w| w.open.is_some()).map(|w| w.name.clone()).collect();
        for name in open {
            if let Err(e) = self.lock(&name).await {
                eprintln!("{name} stays open: {e:#}");
            }
        }
    }

    pub async fn delete(self: &Arc<Self>, path: &str) -> Result<()> {
        // Otherwise, it could come back.
        let turn = self.writing.lock().await;
        let news = self.safe().delete(path)?;
        drop(turn);
        if let News::NoWallet(_, name) = &news {
            secrets::forget_aliases(self, name).await?;
        }
        self.tell(vec![news]).await;
        Ok(())
    }

    pub async fn rename(self: &Arc<Self>, path: &str, name: &str) -> Result<()> {
        let old = self.safe().wallet(path)?.name.clone();
        if old == name {
            return Ok(());
        }
        ensure!(self.write_or_say(&old).await, "it can't be written");
        let turn = self.writing.lock().await;
        let new = self.safe().rename(path, name)?;
        drop(turn);
        secrets::rename_aliases(&old, &new).await?;
        locked(&self.users).rename(&old, &new);
        Ok(())
    }

    /// When something has to happen without anybody asking for it
    fn next(&self) -> (Option<Instant>, Vec<String>, Vec<String>) {
        let settings = settings();
        let idle = settings.get("Wallet", "Close When Idle", false).then(|| Duration::from_secs(settings.get("Wallet", "Idle Timeout", 10u64).min(LONGEST) * 60));
        let (now, safe) = (Instant::now(), self.safe());
        let (mut next, mut write, mut close) = (None, Vec::new(), Vec::new());
        for wallet in safe.all.values() {
            let changed = wallet.changed.map(|t| t + SOON);
            // One that can't be written now can't be closed either.
            let idle = idle.and_then(|i| Some((wallet.open.as_ref()?.used + i).max(changed.unwrap_or(now))));
            let times = [(changed, &mut write), (idle, &mut close)];
            for (time, list) in times {
                match time {
                    Some(time) if time <= now => list.push(wallet.name.clone()),
                    Some(time) => next = Some(next.map_or(time, |n: Instant| n.min(time))),
                    None => {}
                }
            }
        }
        (next, write, close)
    }

    /// Something in the settings can be different.
    pub fn look_again(&self) { self.changed.notify(usize::MAX); }

    /// Writes what is new, and closes what nobody needs, if the user wants that.
    pub async fn tend(self: &Arc<Self>) -> ! {
        loop {
            let changed = self.changed.listen();
            let (next, write, close) = self.next();
            for name in &write {
                self.write_or_say(name).await;
            }
            for name in &close {
                if let Err(e) = self.lock(name).await {
                    eprintln!("{name} stays open: {e:#}");
                }
            }
            if write.is_empty() && close.is_empty() {
                let late = async { _ = next.map_or_else(Timer::never, Timer::at).await };
                future::or(changed, late).await;
            }
        }
    }

    /// Sees when somebody copies wallets, changes or deletes them.
    pub async fn watch(self: &Arc<Self>) -> Result<()> {
        let mut watch = Watch::new()?;
        let folder = self.safe().folder.clone();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
        loop {
            // Also right now: before we had the name, somebody else could have written something.
            watch.add(&folder, ());
            // Not in the middle of our own writing
            let turn = self.writing.lock().await;
            let news = self.safe().look();
            drop(turn);
            self.tell(news).await;
            self.look_at_open_ones().await;
            watch.wait().await?;
            Timer::after(QUIET).await;
            watch.read()?;
        }
    }

    /// Somebody else has changed a file, for example a program that copies them between computers.
    async fn look_at_open_ones(self: &Arc<Self>) {
        let (mut news, mut wrong) = (Vec::new(), Vec::new());
        let turn = self.writing.lock().await;
        let open: Vec<_> = {
            let safe = self.safe();
            let open = safe.all.values().filter(|w| w.changed.is_none()).filter_map(|w| Some((w.name.clone(), w.open.as_ref()?)));
            open.map(|(name, open)| (safe.files(&name), name, open.lock.clone(), open.stamp)).collect()
        };
        for (files, name, lock, stamp) in open {
            // It's gone, or somebody is still writing it. Then we hear about it again.
            let is_same = |now: &safe::Stamp| *now == stamp;
            let opened = blocking::unblock({
                let is_other = files.stamp().is_ok_and(|now| !is_same(&now));
                move || is_other.then(|| files.open(&Attempt::Lock(lock)))
            });
            match opened.await {
                None => {}
                Some(Ok(opened)) => news.extend(self.safe().again(&name, opened)),
                Some(Err(e)) => {
                    eprintln!("{name} is different now, and doesn't open: {e}");
                    if e == Problem::WrongPassword {
                        wrong.push(name);
                    }
                }
            }
        }
        // Whoever puts something new on the bus could wait for somebody who wants to write.
        drop(turn);
        self.tell(news).await;
        for name in wrong {
            // It got another password on another computer. Whoever needs it next is asked for that one.
            if let Err(e) = self.lock(&name).await {
                eprintln!("{name} stays open: {e:#}");
            }
        }
    }

    /// Before we end. Programs can still put something in while we write.
    pub async fn finish(&self) {
        let mut failed = BTreeSet::new();
        loop {
            // What `tend` is writing doesn't count as new any more, but it isn't in the file yet.
            drop(self.writing.lock().await);
            let changed = self.safe().all.values().find(|w| w.changed.is_some() && !failed.contains(&w.name)).map(|w| w.name.clone());
            let Some(name) = changed else { return };
            if let Err(e) = self.write(&name).await {
                eprintln!("{name} isn't written: {e:#}");
                failed.insert(name);
            }
        }
    }
}
