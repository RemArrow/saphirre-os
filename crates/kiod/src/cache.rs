// SPDX-FileCopyrightText: 2002 Dawit Alemayehu <adawit@kde.org>
// SPDX-FileCopyrightText: 2005 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2012 Dawit Alemayehu <adawit@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What programs say about a login, and those that we know for now
use crate::address::Address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use zbus::zvariant::{OwnedValue, Type, Value};

/// If nobody says for which window it is, it only has to last until the program tries it.
const SHORT: Duration = Duration::from_secs(10);

/// KDE calls it `KIO::AuthInfo`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Type)]
pub struct Login {
    pub version: u8,
    pub url: String,
    pub username: String,
    pub password: String,
    pub prompt: String,
    pub caption: String,
    pub comment: String,
    pub comment_label: String,
    pub realm: String,
    pub digest: String,
    pub verify_path: bool,
    pub read_only: bool,
    pub keep: bool,
    /// Whether it has something that the program doesn't know yet
    pub modified: bool,
    /// A title that nobody uses, flags, and the value
    pub extra: BTreeMap<String, (String, i32, OwnedValue)>,
}

impl Login {
    pub fn address(&self) -> Address { Address::new(&self.url).unwrap_or_default() }

    /// Nothing for an address that isn't one. Then nobody can look it up.
    pub fn key(&self) -> String { Address::new(&self.url).map(|a| a.key()).unwrap_or_default() }

    pub fn has(&self, name: &str) -> bool { self.extra.contains_key(name) }

    pub fn is(&self, name: &str) -> bool {
        match self.extra.get(name).map(|(_, _, v)| &**v) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Str(s)) => !["", "0", "false"].contains(&&*s.to_lowercase()),
            Some(Value::I32(n)) => *n != 0,
            _ => false,
        }
    }

    pub fn text(&self, name: &str) -> String {
        match self.extra.get(name).map(|(_, _, v)| &**v) {
            Some(Value::Str(s)) => s.to_string(),
            _ => String::new(),
        }
    }

    /// Only what the program knows about
    pub fn set(&mut self, name: &str, value: impl Into<Value<'static>>) {
        if let (Some(entry), Ok(value)) = (self.extra.get_mut(name), OwnedValue::try_from(value.into())) {
            entry.2 = value;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Until {
    Time(Instant),
    /// Nobody tells us when a window closes, so this is as long as the session.
    Window,
    Never,
}

#[derive(Debug)]
pub struct Known {
    pub login: Login,
    folder: String,
    /// When that was. Who has asked before and comes again gets this instead of a new question.
    pub turn: i64,
    /// The user didn't want to say it.
    pub is_canceled: bool,
    until: Until,
}

impl Known {
    /// Somebody uses it.
    pub fn touch(&mut self, window: i64, keep: bool, now: Instant) {
        self.until = match self.until {
            _ if keep && window == 0 => Until::Never,
            Until::Never => Until::Never,
            _ if window != 0 => Until::Window,
            Until::Time(_) => Until::Time(now + SHORT),
            Until::Window => Until::Window,
        };
    }
}

/// By address
#[derive(Default)]
pub struct Cache(BTreeMap<String, Vec<Known>>);

impl Cache {
    pub fn find(&mut self, key: &str, login: &Login, now: Instant) -> Option<&mut Known> {
        let all = self.0.get_mut(key)?;
        all.retain(|k| !matches!(k.until, Until::Time(end) if end < now));
        let address = login.address();
        all.iter_mut().find(|k| {
            let is_there = if login.verify_path { address.folder().starts_with(&k.folder) } else { k.login.realm == login.realm };
            is_there && (login.username.is_empty() || login.username == k.login.username)
        })
    }

    pub fn add(&mut self, key: &str, login: &Login, window: i64, turn: i64, is_canceled: bool, now: Instant) {
        let all = self.0.entry(key.into()).or_default();
        let old = all.iter().position(|k| k.login.realm == login.realm).map(|i| all.remove(i).until);
        let mut new = Known { login: login.clone(), folder: login.address().folder().into(), turn, is_canceled, until: old.unwrap_or(Until::Time(now)) };
        new.touch(window, login.keep && !is_canceled, now);
        all.push(new);
        all.sort_by_key(|k| k.folder.len());
    }

    /// Somebody else keeps it now, so it doesn't have to stay here for good.
    pub fn settle(&mut self, key: &str, login: &Login) {
        for known in self.0.get_mut(key).into_iter().flatten().filter(|k| (&k.login.realm, &k.login.username) == (&login.realm, &login.username)) {
            known.login.keep = false;
            if known.until == Until::Never {
                known.until = Until::Time(Instant::now() + SHORT);
            }
        }
    }

    pub fn remove(&mut self, key: &str, realm: &str) {
        if let Some(all) = self.0.get_mut(key) {
            all.retain(|k| k.login.realm != realm);
        }
        self.0.retain(|_, all| !all.is_empty());
    }

    /// Everything about a server, or only for one user there
    pub fn forget(&mut self, host: &str, scheme: &str, user: &str) {
        for all in self.0.values_mut() {
            all.retain(|k| {
                let address = k.login.address();
                address.scheme != scheme || address.host != host || !user.is_empty() && k.login.username != user
            });
        }
        self.0.retain(|_, all| !all.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(url: &str, realm: &str, user: &str) -> Login { Login { url: url.into(), realm: realm.into(), username: user.into(), ..Login::default() } }

    #[test]
    fn how_long() {
        let (mut cache, now, one) = (Cache::default(), Instant::now(), login("ftp://host/a", "r", "anna"));
        let key = one.key();
        let mut is_there = |window, keep, is_canceled, later| {
            cache.remove(&key, "r");
            cache.add(&key, &Login { keep, ..one.clone() }, window, 1, is_canceled, now);
            cache.find(&key, &one, now + Duration::from_secs(later)).is_some()
        };
        assert!(is_there(0, false, false, 9) && !is_there(0, false, false, 11));
        assert!(is_there(0, true, false, 9999) && is_there(7, false, false, 9999) && is_there(7, true, false, 9999));
        assert!(!is_there(0, true, true, 11));
    }

    #[test]
    fn which_one() {
        let (mut cache, now) = (Cache::default(), Instant::now());
        for (realm, user) in [("a", "anna"), ("b", "ben"), ("a", "carl")] {
            cache.add("k", &login("http://host/x/y", realm, user), 1, 1, false, now);
        }
        let mut find = |realm: &str, user: &str, verify_path, url: &str| cache.find("k", &Login { verify_path, ..login(url, realm, user) }, now).map(|k| k.login.username.clone());
        let url = "http://host/z";
        assert_eq!(find("a", "", false, url).as_deref(), Some("carl"));
        assert_eq!(find("a", "anna", false, url), None);
        assert_eq!(find("c", "", false, url), None);
        assert_eq!(find("c", "", true, url).as_deref(), Some("ben"));
        assert_eq!(find("c", "", true, "http://host"), None);
        cache.forget("host", "http", "ben");
        assert!(cache.find("k", &login(url, "b", ""), now).is_none() && cache.find("k", &login(url, "a", ""), now).is_some());
        cache.forget("host", "http", "");
        assert!(cache.0.is_empty());
    }
}
