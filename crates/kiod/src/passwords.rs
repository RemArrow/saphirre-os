// SPDX-FileCopyrightText: 2002 Dawit Alemayehu <adawit@kde.org>
// SPDX-FileCopyrightText: 2005 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2012 Dawit Alemayehu <adawit@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Passwords for folders and pages in the network. Programs ask here first whether we know one (`check`), and if that
//! doesn't work or there is none, they have the user asked for it (`query`).
use crate::address::with_user;
use crate::cache::{Cache, Login};
use saphirre_kde::plain::plain;
use anyhow::{Result, anyhow, ensure};
use async_io::Timer;
use event_listener::Event;
use futures_lite::{StreamExt, future};
use saphirre_kde::ask::{Ask, Field, Window};
use saphirre_kde::service;
use saphirre_kde::text::{QtTexts, Texts};
use saphirre_kde::wallet::{self, Wallet};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zbus::message::Header;
use zbus::names::OwnedUniqueName;
use zbus::object_server::{ResponseDispatchNotifier, SignalEmitter};
use zbus::{Connection, fdo, interface};

pub const PATH: &str = "/modules/kpasswdserver";
pub const NAME: &str = "org.kde.kpasswdserver6";
/// The user has allowed this one to open the wallet.
const PROGRAM: &str = "kiod6";
const FOLDER: &str = "Passwords";
/// For the user to unlock the wallet. After that, they can type the password itself.
const PATIENCE: Duration = Duration::from_secs(120);

// What programs can say besides the usual
const DOMAIN: &str = "domain";
const ANONYMOUS: &str = "anonymous";
/// It keeps passwords by itself.
const OWN: &str = "bypass-cache-and-kwallet";
/// It says later whether the password was right.
const LATER: &str = "skip-caching-on-query";
const NO_NAME: &str = "hide-username-line";
const HINT: &str = "username-context-help";
const READ_ONLY: i32 = 2;
/// In place of the reason: don't ask the user.
const QUIET: &str = "<NoAuthPrompt>";

/// KDE's module for these asks whether we know a password, also when the server has just refused the one that we gave it.
/// Without a second look, nobody could type in another one.
const WEB: [&str; 4] = ["http", "https", "webdav", "webdavs"];
/// A server says no within this time. Who asks again later may only want another page.
const REFUSAL: Duration = Duration::from_secs(10);

/// A password that somebody has got from here
#[derive(Clone, PartialEq)]
struct Given {
    who: OwnedUniqueName,
    url: String,
    realm: String,
}

/// Somebody waits for the user's answer.
struct Query {
    id: i64,
    window: i64,
    key: String,
}

#[derive(Default)]
struct State {
    cache: Cache,
    /// The one that was asked first has its turn first, but others needn't wait for it if they are about something else.
    queries: Vec<Query>,
    /// For which user, when, and whether it was wrong
    given: Vec<(Given, String, Instant, bool)>,
    /// Goes up with each question to the user. Programs know when they have asked the last time.
    turn: i64,
    next: i64,
    /// The user didn't want to unlock the wallet.
    is_refused: bool,
}

#[derive(Clone)]
pub struct Passwords {
    bus: Connection,
    state: Arc<Mutex<State>>,
    done: Arc<Event>,
}

/// The names and passwords for one address in the wallet: "login" and "password", "login-2" and "password-2", and so on
fn logins(pairs: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    (1..).map(numbered).map_while(|[name, password]| Some((pairs.get(&name)?, pairs.get(&password)))).filter_map(|(n, p)| Some((n.clone(), p?.clone()))).collect()
}

fn numbered(n: u32) -> [String; 2] { ["login", "password"].map(|w| if n > 1 { format!("{w}-{n}") } else { w.into() }) }

/// In place of an older password for the same user, or behind the others
fn put(pairs: &mut BTreeMap<String, String>, name: &str, password: &str) {
    if let Some([a, b]) = (1..).map(numbered).find(|[n, _]| pairs.get(n).is_none_or(|old| old == name)) {
        pairs.extend([(a, name.into()), (b, password.into())]);
    }
}

fn place(key: &str, realm: &str) -> String { if realm.is_empty() { key.into() } else { format!("{key}-{realm}") } }

/// What the user is asked, and which field is for what
struct Form {
    ask: Ask,
    name: Option<usize>,
    domain: Option<usize>,
    /// Who it is for if people don't see that
    user: String,
}

fn form(login: &Login, error: &str, known: Option<&BTreeMap<String, String>>, can_keep: bool) -> Form {
    let (own, words) = (Texts::load("kio6"), QtTexts::load("kwidgetsaddons6_qt"));
    let or = |text: &str, other: String| if text.is_empty() { other } else { plain(text) };
    let shows_name = !login.is(NO_NAME);
    let label = |text: &str| words.get("@label:textbox", text);
    let mut text = or(&login.prompt, words.get("", if shows_name { "Supply a username and password below." } else { "Supply a password below." }));
    if !login.comment.is_empty() {
        text += &format!("\n\n{} {}", plain(&login.comment_label), plain(&login.comment));
    }
    if !error.trim().is_empty() {
        text = format!("{}\n\n{text}", plain(error.trim()));
    }
    let (mut name, mut password) = (login.username.clone(), login.password.clone());
    if let Some(known) = known {
        if name.is_empty() && !login.read_only && let Some((first, _)) = known.first_key_value() {
            name.clone_from(first);
        }
        if let Some(found) = known.get(&name) {
            password.clone_from(found);
        }
    }
    let mut fields = Vec::new();
    let mut add = |field: Field| {
        fields.push(field);
        fields.len() - 1
    };
    let is_without = login.is(ANONYMOUS) && name.is_empty() && password.is_empty();
    // Whoever the program asks about stays, but the others are there to pick.
    let choices = known.filter(|k| !login.read_only && (k.len() > 1 || !k.contains_key(&name))).into_iter().flatten().map(|(n, p)| (n.clone(), p.clone())).collect();
    let user = name.clone();
    let name = shows_name.then(|| add(Field { label: label("Username:"), text: name, open: true, fixed: login.read_only, choices, hint: plain(&login.text(HINT)), ..Field::default() }));
    let domain = login.extra.get(DOMAIN).filter(|_| shows_name).map(|(_, flags, _)| add(Field { label: label("Domain:"), text: login.text(DOMAIN), open: true, fixed: flags & READ_ONLY != 0, ..Field::default() }));
    add(Field { label: label("Password:"), text: password, ..Field::default() });
    let ask = Ask {
        title: or(&login.caption, own.get("", "Authentication Dialog")),
        text,
        icon: "dialog-password".into(),
        fields,
        keep: if login.keep && can_keep { words.get("@option:check", "Remember password") } else { String::new() },
        kept: known.is_some(),
        without: if login.has(ANONYMOUS) { words.get("@option:radio", "No password, use anonymous (or &guest) login").replace('&', "") } else { String::new() },
        is_without,
        ..Ask::default()
    };
    Form { ask, name, domain, user }
}

impl Passwords {
    pub fn new(bus: &Connection) -> Self { Self { bus: bus.clone(), state: Arc::default(), done: Arc::default() } }

    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(PoisonError::into_inner) }

    fn number(&self) -> i64 {
        let mut state = self.state();
        state.next += 1;
        state.next - 1
    }

    async fn until(&self, is_so: impl Fn(&State) -> bool) {
        loop {
            let done = self.done.listen();
            if is_so(&self.state()) {
                return;
            }
            done.await;
        }
    }

    /// Whoever doesn't want to unlock it isn't asked again. It works again once it's open for another reason.
    async fn wallet(&self) -> Option<Wallet> {
        if self.state().is_refused && !wallet::is_ready_for_networks(&self.bus, PROGRAM).await.unwrap_or(false) {
            return None;
        }
        let late = async {
            Timer::after(PATIENCE).await;
            Err(anyhow!("no answer"))
        };
        let wallet = future::or(Wallet::open_for_networks(&self.bus, PROGRAM), late).await;
        self.state().is_refused = wallet.is_err();
        wallet.inspect_err(|e| eprintln!("the wallet doesn't open: {e:#}")).ok().flatten()
    }

    /// What the wallet has for this address. Nobody has to unlock it if that is nothing.
    async fn saved(&self, key: &str, login: &Login) -> Option<BTreeMap<String, String>> {
        let place = place(key, &login.realm);
        if wallet::is_missing(&self.bus, FOLDER, &place).await.unwrap_or(false) {
            return None;
        }
        let pairs = self.wallet().await?.pairs(FOLDER, &place).await;
        Some(logins(&pairs.inspect_err(|e| eprintln!("the wallet doesn't say it: {e:#}")).ok()?)).filter(|l| !l.is_empty())
    }

    async fn save(&self, key: &str, login: &Login) -> bool {
        let Some(wallet) = self.wallet().await else { return false };
        let place = place(key, &login.realm);
        let done = async {
            let mut pairs = wallet.pairs(FOLDER, &place).await?;
            put(&mut pairs, &login.username, &login.password);
            wallet.write_pairs(FOLDER, &place, &pairs).await
        };
        done.await.inspect_err(|e| eprintln!("the wallet doesn't take a password: {e:#}")).is_ok()
    }

    fn give(&self, to: Given, login: &Login) {
        if login.modified && WEB.contains(&&*login.address().scheme) {
            let mut state = self.state();
            state.given.retain(|(old, _, since, _)| *old != to && since.elapsed() < REFUSAL);
            state.given.push((to, login.username.clone(), Instant::now(), false));
        }
    }

    async fn check(&self, login: Login, window: i64, who: &OwnedUniqueName) -> Login {
        let (key, given) = (login.key(), Given { who: who.clone(), url: login.url.clone(), realm: login.realm.clone() });
        {
            let mut state = self.state();
            if let Some((_, _, _, is_wrong)) = state.given.iter_mut().find(|(old, _, since, _)| *old == given && since.elapsed() < REFUSAL) {
                *is_wrong = true;
                state.cache.remove(&key, &login.realm);
                return Login { modified: false, ..login };
            }
        }
        let login = self.look(key, login, window).await;
        self.give(given, &login);
        login
    }

    async fn look(&self, key: String, mut login: Login, window: i64) -> Login {
        // The answer to a question of somebody else may be the right one here, too.
        self.until(|s| !s.queries.iter().any(|q| q.key == key)).await;
        login.modified = false;
        let known = self.state().cache.find(&key, &login, Instant::now()).map(|known| {
            if !known.is_canceled {
                known.touch(window, false, Instant::now());
            }
            (!known.is_canceled).then(|| known.login.clone())
        });
        if let Some(known) = known {
            return known.map_or(login, |known| Login { modified: true, ..known });
        }
        if key.is_empty() || !login.username.is_empty() && !login.password.is_empty() {
            return login;
        }
        let Some(saved) = self.saved(&key, &login).await else { return login };
        let name = if login.username.is_empty() && !login.read_only { saved.keys().next().cloned() } else { Some(login.username.clone()) };
        if let Some((name, password)) = name.and_then(|n| saved.get_key_value(&n)) {
            (login.username, login.password, login.modified) = (name.clone(), password.clone(), true);
        }
        login
    }

    /// Asks the user. False if they don't want to say it.
    async fn ask(&self, key: &str, login: &mut Login, error: &str, wrong: Option<String>) -> Result<bool> {
        let needs = login.username.is_empty() || login.password.is_empty();
        let mut saved = if needs && !login.is(OWN) { self.saved(key, login).await } else { None };
        if let Some(user) = wrong {
            if let Some(password) = saved.iter_mut().find_map(|s| s.get_mut(&user)) {
                password.clear();
            }
            if login.username.is_empty() {
                login.username = user;
            }
        }
        let form = form(login, error, saved.as_ref(), wallet::is_on());
        let Some(reply) = Window::open(&form.ask, None).await?.reply().await else { return Ok(false) };
        ensure!(reply.texts.len() == form.ask.fields.len(), "not that many answers");
        let mut texts = reply.texts;
        login.password = texts.pop().unwrap_or_default();
        // A new password also replaces an older one in the wallet if the program didn't want us to ask about that.
        login.keep = if form.ask.keep.is_empty() { form.ask.kept && wallet::is_on() } else { reply.kept };
        if let Some(domain) = form.domain {
            login.set(DOMAIN, texts[domain].clone());
        }
        login.username = form.name.map_or(form.user, |name| texts.swap_remove(name));
        login.set(ANONYMOUS, reply.without);
        Ok(true)
    }

    /// The user has said it.
    async fn keep(&self, id: i64, mut key: String, login: &mut Login, window: i64) {
        let user = login.address().user;
        if !user.is_empty() && login.username != user {
            // The name is a part of the key. Otherwise, nobody would find it again.
            login.url = with_user(&login.url, &login.username);
            let old = std::mem::replace(&mut key, login.key());
            let mut state = self.state();
            state.cache.remove(&old, &login.realm);
            state.queries.iter_mut().filter(|q| q.key == old).for_each(|q| q.key.clone_from(&key));
        }
        if login.keep && !login.is(LATER) && self.save(&key, login).await {
            login.keep = false;
        }
        let mut state = self.state();
        debug_assert!(state.queries.iter().any(|q| q.id == id));
        let turn = state.turn;
        state.cache.add(&key, login, window, turn, false, Instant::now());
    }

    async fn answer(&self, id: i64, login: &mut Login, error: &str, window: i64, seen: i64, who: &OwnedUniqueName) {
        let given = Given { who: who.clone(), url: login.url.clone(), realm: login.realm.clone() };
        let wrong = {
            let mut state = self.state();
            let at = state.given.iter().position(|(old, _, _, is_wrong)| *old == given && *is_wrong);
            at.map(|i| state.given.remove(i).1)
        };
        self.until(|s| {
            let Some(at) = s.queries.iter().position(|q| q.id == id) else { return true };
            !s.queries[..at].iter().any(|q| q.window == window || q.key == s.queries[at].key)
        }).await;
        let is_own = login.is(OWN);
        let Some(key) = self.state().queries.iter().find(|q| q.id == id).map(|q| q.key.clone()) else { return };
        if login.username.is_empty() {
            login.username = login.address().user;
        }
        login.modified = false;
        let is_known = {
            let mut state = self.state();
            match state.cache.find(&key, login, Instant::now()) {
                // Somebody else has asked for the same in the meantime.
                Some(known) if !is_own && seen < known.turn => {
                    if !known.is_canceled {
                        known.touch(window, false, Instant::now());
                        *login = Login { modified: true, ..known.login.clone() };
                    }
                    return;
                }
                known => {
                    let is_known = known.is_some();
                    state.turn += 1;
                    is_known
                }
            }
        };
        if error == QUIET {
            return;
        }
        // What we knew was wrong. Without that, the program only says that it needs a password.
        let text = if wrong.is_some() && error.is_empty() { Texts::load("kio6_sftp").get("", "Incorrect username or password") } else { String::new() };
        let error = if wrong.is_some() && error.is_empty() { &text } else if is_known { error } else { "" };
        match self.ask(&key, login, error, wrong).await {
            Ok(true) => {
                if !is_own {
                    self.keep(id, key, login, window).await;
                }
                login.modified = true;
                self.give(given, login);
            }
            other => {
                if let Err(e) = other {
                    eprintln!("nobody can be asked for a password: {e:#}");
                }
                let mut state = self.state();
                let turn = state.turn;
                if !is_own {
                    state.cache.add(&key, login, 0, turn, true, Instant::now());
                }
            }
        }
    }

    /// Only to the one who has asked. KDE's tells everybody on the bus.
    fn emitter(&self, to: OwnedUniqueName) -> zbus::Result<SignalEmitter<'_>> { Ok(SignalEmitter::new(&self.bus, PATH)?.set_destination(to.into_inner().into())) }

    /// Nothing if whoever wanted to know ends before
    async fn while_there<T>(&self, who: &OwnedUniqueName, work: impl Future<Output = T>) -> Option<T> {
        const BUS: [&str; 3] = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus"];
        let mut gone = service::owners(&self.bus, &[(0, who.as_str()), (2, "")]).await.ok()?;
        // It may have ended before we listened.
        if !service::ask(&self.bus, BUS, "NameHasOwner", &who).await.ok()?.body().deserialize::<bool>().ok()? {
            return None;
        }
        future::or(async { Some(work.await) }, async {
            gone.next().await;
            None
        }).await
    }
}

fn caller(header: &Header<'_>) -> fdo::Result<OwnedUniqueName> { header.sender().map(|s| s.to_owned().into()).ok_or_else(|| fdo::Error::Failed("who is this?".into())) }

#[interface(name = "org.kde.KPasswdServer")]
impl Passwords {
    /// The answer comes as a signal with the number that this gives.
    #[zbus(name = "checkAuthInfoAsync")]
    async fn check_auth_info_async(&self, #[zbus(header)] header: Header<'_>, info: Login, window_id: i64, _usertime: i64) -> fdo::Result<ResponseDispatchNotifier<i64>> {
        let (me, id, who) = (self.clone(), self.number(), caller(&header)?);
        let (reply, sent) = ResponseDispatchNotifier::new(id);
        self.bus.executor().spawn(async move {
            // Before that, the program doesn't know what it waits for.
            sent.await;
            if let Some(login) = me.while_there(&who, me.check(info, window_id, &who)).await {
                let turn = me.state().turn;
                if let Ok(to) = me.emitter(who) {
                    let _ = Self::check_auth_info_async_result(&to, id, turn, login).await;
                }
            }
        }, "a password that we may know").detach();
        Ok(reply)
    }

    #[zbus(name = "queryAuthInfoAsync")]
    async fn query_auth_info_async(&self, #[zbus(header)] header: Header<'_>, mut info: Login, error_msg: String, window_id: i64, seq_nr: i64, _usertime: i64) -> fdo::Result<ResponseDispatchNotifier<i64>> {
        let (me, id, who) = (self.clone(), self.number(), caller(&header)?);
        self.state().queries.push(Query { id, window: window_id, key: info.key() });
        let (reply, sent) = ResponseDispatchNotifier::new(id);
        self.bus.executor().spawn(async move {
            sent.await;
            let is_there = me.while_there(&who, me.answer(id, &mut info, &error_msg, window_id, seq_nr, &who)).await.is_some();
            let turn = {
                let mut state = me.state();
                state.queries.retain(|q| q.id != id);
                state.turn
            };
            if is_there && let Ok(to) = me.emitter(who) {
                let _ = Self::query_auth_info_async_result(&to, id, turn, info).await;
            }
            me.done.notify(usize::MAX);
        }, "a question for a password").detach();
        Ok(reply)
    }

    /// A program knows that this one is right.
    #[zbus(name = "addAuthInfo")]
    async fn add_auth_info(&self, info: Login, window_id: i64) {
        let (mut login, key) = (info.clone(), info.key());
        let turn = {
            let mut state = self.state();
            state.turn += 1;
            state.turn
        };
        // Others can have it at once. The wallet may take a while.
        self.state().cache.add(&key, &login, window_id, turn, false, Instant::now());
        if !login.keep {
            return;
        }
        let me = self.clone();
        self.bus.executor().spawn(async move {
            if me.save(&key, &login).await {
                login.keep = false;
                me.state().cache.settle(&key, &login);
            }
        }, "a password for the wallet").detach();
    }

    #[zbus(name = "removeAuthInfo")]
    fn remove_auth_info(&self, host: String, protocol: String, user: String) { self.state().cache.forget(&host, &protocol, &user); }

    #[zbus(signal, name = "checkAuthInfoAsyncResult")]
    async fn check_auth_info_async_result(emitter: &SignalEmitter<'_>, request_id: i64, seq_nr: i64, info: Login) -> zbus::Result<()>;
    #[zbus(signal, name = "queryAuthInfoAsyncResult")]
    async fn query_auth_info_async_result(emitter: &SignalEmitter<'_>, request_id: i64, seq_nr: i64, info: Login) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(all: &[(&str, &str)]) -> BTreeMap<String, String> { all.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect() }

    #[test]
    fn numbers() {
        let mut pairs = map(&[("login", "a"), ("password", "1"), ("login-2", "b"), ("password-2", "2"), ("login-4", "d"), ("password-4", "4")]);
        assert_eq!(logins(&pairs), map(&[("a", "1"), ("b", "2")]));
        put(&mut pairs, "b", "new");
        put(&mut pairs, "c", "3");
        assert_eq!(logins(&pairs), map(&[("a", "1"), ("b", "new"), ("c", "3"), ("d", "4")]));
        let mut empty = BTreeMap::new();
        put(&mut empty, "", "x");
        assert_eq!(empty, map(&[("login", ""), ("password", "x")]));
        assert_eq!(logins(&map(&[("login", "a"), ("login-2", "b"), ("password-2", "2")])), map(&[("b", "2")]));
    }

    #[test]
    fn forms() {
        let login = Login { username: "anna".into(), keep: true, comment: "<b>Files</b> at <b>a &amp; b</b>".into(), comment_label: "Site:".into(), prompt: "Who?".into(), ..Login::default() };
        let known = map(&[("anna", "1"), ("ben", "2")]);
        let one = form(&login, " wrong \n", Some(&known), true);
        assert_eq!(one.ask.text, "wrong\n\nWho?\n\nSite: Files at a & b");
        assert_eq!((one.name, one.domain, one.ask.fields.len(), one.ask.kept), (Some(0), None, 2, true));
        assert_eq!((&*one.ask.fields[1].text, one.ask.fields[0].choices.len()), ("1", 2));
        assert!(form(&login, "", None, false).ask.keep.is_empty());
        let fixed = form(&Login { read_only: true, username: String::new(), ..login }, "", Some(&known), true);
        assert!(fixed.ask.fields[0].fixed && fixed.ask.fields[0].choices.is_empty() && fixed.ask.fields[1].text.is_empty());
    }
}
