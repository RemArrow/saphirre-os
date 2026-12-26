// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What programs want to know about entries before a wallet is open: which there are, and for what. That is in a file
//! next to the wallet, which isn't encrypted (`NAME_attributes.json`).
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const CREATED: &str = "$fdo_created";
const MODIFIED: &str = "$fdo_modified";
const KIND: &str = "$fdo_mime_type";
const ABOUT: &str = "attributes";

/// Names and values that programs find their entries with
pub type About = BTreeMap<String, String>;

pub fn now() -> u64 { jiff::Timestamp::now().as_second().try_into().unwrap_or(0) }

fn number(value: Option<&Value>) -> Option<u64> { value?.as_str()?.parse().ok() }

/// Entries are known by their folder and their name, with a slash between them.
#[derive(Clone, Default)]
pub struct Notes {
    all: Map<String, Value>,
    /// Those that are only in the files any more. As long as they are, nothing else may have their place: if the power
    /// failed, somebody would get the password of another one.
    gone: Map<String, Value>,
    /// Not in the file yet
    pub is_new: bool,
    /// There was something in the file that we don't understand.
    pub is_broken: bool,
}

impl Notes {
    /// From the text of the file, if there is one
    pub fn read(text: Option<&[u8]>) -> Self {
        let all = text.filter(|t| !t.is_empty()).map(serde_json::from_slice);
        let is_broken = matches!(all, Some(Err(_)));
        let mut notes = Self { all: all.and_then(Result::ok).unwrap_or_default(), is_broken, ..Self::default() };
        if !notes.all.contains_key(CREATED) {
            notes.all.insert(CREATED.into(), now().to_string().into());
            notes.touch();
        }
        notes
    }

    pub fn text(&self) -> Result<Vec<u8>> { Ok(serde_json::to_vec_pretty(&self.all)?) }

    /// The same for the time until the wallet is written: also with those that are still in there. Nothing if there are none.
    pub fn first_text(&self) -> Result<Option<Vec<u8>>> {
        if self.gone.is_empty() {
            return Ok(None);
        }
        let mut all = self.gone.clone();
        all.extend(self.all.clone());
        Ok(Some(serde_json::to_vec_pretty(&all)?))
    }

    pub fn gone(&self) -> Vec<String> { self.gone.keys().cloned().collect() }

    /// They aren't in the files any more.
    pub fn forget(&mut self, gone: &[String]) { gone.iter().for_each(|place| _ = self.gone.remove(place)); }

    /// Whether something else is there in the files
    pub fn is_taken(&self, place: &str, about: &About) -> bool { self.gone.get(place).is_some_and(|entry| about_in(entry) != *about) }

    /// Whether they say the same about all entries
    pub fn is_like(&self, other: &Self) -> bool { self.all == other.all }

    fn touch(&mut self) { self.all.insert(MODIFIED.into(), now().to_string().into()); }

    fn changed(&mut self) {
        self.touch();
        self.is_new = true;
    }

    pub fn created(&self) -> u64 { number(self.all.get(CREATED)).unwrap_or(0) }

    pub fn modified(&self) -> u64 { number(self.all.get(MODIFIED)).unwrap_or(0) }

    fn entry(&self, place: &str) -> Option<&Map<String, Value>> { self.all.get(place)?.as_object() }

    /// Only something that is an entry
    fn entry_mut(&mut self, place: &str) -> Option<&mut Map<String, Value>> { self.all.get_mut(place)?.as_object_mut() }

    pub fn places(&self) -> impl Iterator<Item = &str> { self.all.iter().filter(|(_, v)| v.is_object()).map(|(place, _)| &**place) }

    pub fn has(&self, place: &str) -> bool { self.entry(place).is_some() }

    pub fn entry_created(&self, place: &str) -> u64 { number(self.entry(place).and_then(|e| e.get(CREATED))).unwrap_or_else(|| self.modified()) }

    pub fn entry_modified(&self, place: &str) -> u64 { number(self.entry(place).and_then(|e| e.get(MODIFIED))).unwrap_or_else(|| self.modified()) }

    /// The type of the content
    pub fn kind(&self, place: &str) -> Option<&str> { self.entry(place)?.get(KIND)?.as_str() }

    pub fn about(&self, place: &str) -> About { self.all.get(place).map(about_in).unwrap_or_default() }

    /// One of them, without copies of all
    pub fn one(&self, place: &str, key: &str) -> Option<&str> { self.entry(place)?.get(ABOUT)?.get(key)?.as_str() }

    /// Entries with all of these
    pub fn find<'a>(&'a self, about: &'a About) -> impl Iterator<Item = &'a str> {
        self.places().filter(move |p| about.iter().all(|(key, value)| self.one(p, key) == Some(value)))
    }

    /// A new entry, or something new about one. The type stays the same if there is none.
    pub fn set(&mut self, place: &str, kind: Option<&str>, about: &About) {
        self.gone.remove(place);
        if !self.has(place) {
            self.all.insert(place.into(), json!({ CREATED: now().to_string() }));
        }
        if let Some(entry) = self.entry_mut(place) {
            entry.insert(MODIFIED.into(), now().to_string().into());
            if let Some(kind) = kind {
                entry.insert(KIND.into(), kind.into());
            }
            if about.is_empty() { entry.remove(ABOUT) } else { entry.insert(ABOUT.into(), json!(about)) };
        }
        self.changed();
    }

    pub fn rename(&mut self, place: &str, new: &str) {
        if place != new && let Some(entry) = self.all.remove(place) {
            self.gone.insert(place.into(), entry.clone());
            self.gone.remove(new);
            self.all.insert(new.into(), entry);
            self.changed();
        }
    }

    pub fn remove(&mut self, place: &str) {
        if let Some(entry) = self.all.remove(place) {
            self.gone.insert(place.into(), entry);
            self.changed();
        }
    }
}

fn about_in(entry: &Value) -> About {
    let all = entry.get(ABOUT).and_then(Value::as_object);
    all.into_iter().flatten().filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(all: &[(&str, &str)]) -> About { all.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect() }

    #[test]
    fn a_file_of_kde() {
        let text = br#"{"$fdo_created":"5","$fdo_modified":"9","Passwords/mail":{"$fdo_created":"7","$fdo_mime_type":"text/plain","attributes":{"server":"Passwords","user":"mail"}},"Secret Service/x":{}}"#;
        let mut notes = Notes::read(Some(text));
        assert_eq!((notes.created(), notes.modified(), notes.is_new), (5, 9, false));
        assert_eq!(notes.places().collect::<Vec<_>>(), ["Passwords/mail", "Secret Service/x"]);
        assert_eq!((notes.entry_created("Passwords/mail"), notes.entry_modified("Passwords/mail"), notes.kind("Passwords/mail")), (7, 9, Some("text/plain")));
        let find = |notes: &Notes, a: &[(&str, &str)]| notes.find(&about(a)).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(find(&notes, &[("user", "mail")]), ["Passwords/mail"]);
        assert_eq!(find(&notes, &[]), ["Passwords/mail", "Secret Service/x"]);
        assert!(find(&notes, &[("user", "mail"), ("server", "x")]).is_empty() && find(&notes, &[("$fdo_created", "7")]).is_empty());
        notes.set("a/b", Some("text/plain"), &about(&[("user", "b")]));
        notes.rename("Passwords/mail", "Passwords/post");
        notes.set("Secret Service/x", None, &about(&[]));
        assert!(notes.is_new && notes.modified() > 9);
        let mut again = Notes::read(Some(&notes.text().unwrap()));
        assert_eq!(again.all, notes.all);
        assert_eq!((again.entry_created("Passwords/post"), &*again.about("a/b")["user"]), (7, "b"));
        again.remove("a/b");
        assert!(!again.has("a/b") && !again.has("$fdo_created"));
        // Until all files are written, nothing else gets a place that is still in one.
        assert_eq!((notes.gone(), again.gone()), (vec!["Passwords/mail".to_owned()], vec!["a/b".to_owned()]));
        assert!(notes.is_taken("Passwords/mail", &about(&[("user", "x")])) && !notes.is_taken("Passwords/mail", &about(&[("server", "Passwords"), ("user", "mail")])));
        let between = Notes::read(notes.first_text().unwrap().as_deref());
        assert!(between.has("Passwords/mail") && between.has("Passwords/post"));
        notes.forget(&notes.gone());
        assert!(notes.first_text().unwrap().is_none());
    }

    #[test]
    fn no_file() {
        let notes = Notes::read(None);
        assert!(notes.places().next().is_none() && notes.created() > 0 && !notes.is_new && !notes.is_broken);
        let bad = Notes::read(Some(b"[1"));
        assert!(bad.places().next().is_none() && bad.is_broken);
    }
}
