// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What programs want to know about entries before a wallet is open: which there are, and for what. That is in a file
//! next to the wallet, which isn't encrypted (`NAME_attributes.json`).
use anyhow::Result;
use saphirre_kde::config;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const CREATED: &str = "$fdo_created";
const MODIFIED: &str = "$fdo_modified";
const KIND: &str = "$fdo_mime_type";
const ABOUT: &str = "attributes";

/// Names and values that programs find their entries with
pub type About = BTreeMap<String, String>;

pub fn now() -> u64 { jiff::Timestamp::now().as_second().try_into().unwrap_or(0) }

fn number(value: Option<&Value>) -> Option<u64> { value?.as_str()?.parse().ok() }

/// Entries are known by their folder and their name, with a slash between them.
#[derive(Default)]
pub struct Notes {
    all: Map<String, Value>,
    /// Not in the file yet
    pub is_new: bool,
}

impl Notes {
    pub fn read(file: &Path) -> Self {
        let all = fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).inspect_err(|e| eprintln!("{}: {e}", file.display())).ok());
        let mut notes = Self { all: all.unwrap_or_default(), is_new: false };
        if !notes.all.contains_key(CREATED) {
            notes.all.insert(CREATED.into(), now().to_string().into());
            notes.touch();
        }
        notes
    }

    pub fn text(&self) -> Result<Vec<u8>> { Ok(serde_json::to_vec_pretty(&self.all)?) }

    pub fn write(file: &Path, text: &[u8]) -> Result<()> { config::replace(file, text) }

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

    pub fn about(&self, place: &str) -> About {
        let all = self.entry(place).and_then(|e| e.get(ABOUT)?.as_object());
        all.into_iter().flatten().filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned()))).collect()
    }

    /// One of them, without copies of all
    pub fn one(&self, place: &str, key: &str) -> Option<&str> { self.entry(place)?.get(ABOUT)?.get(key)?.as_str() }

    /// Entries with all of these. One that nobody has said anything about is never found.
    pub fn find<'a>(&'a self, about: &'a About) -> impl Iterator<Item = &'a str> {
        self.places().filter(move |p| self.entry(p).is_some_and(|e| e.contains_key(ABOUT)) && about.iter().all(|(key, value)| self.one(p, key) == Some(value)))
    }

    /// A new entry, or something new about one. The type stays the same if there is none.
    pub fn set(&mut self, place: &str, kind: Option<&str>, about: &About) {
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
        if let Some(entry) = self.all.remove(place) {
            self.all.insert(new.into(), entry);
            self.changed();
        }
    }

    pub fn remove(&mut self, place: &str) {
        if self.all.remove(place).is_some() {
            self.changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(all: &[(&str, &str)]) -> About { all.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect() }

    #[test]
    fn a_file_of_kde() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("x_attributes.json");
        fs::write(&file, r#"{"$fdo_created":"5","$fdo_modified":"9","Passwords/mail":{"$fdo_created":"7","$fdo_mime_type":"text/plain","attributes":{"server":"Passwords","user":"mail"}},"Secret Service/x":{}}"#).unwrap();
        let mut notes = Notes::read(&file);
        assert_eq!((notes.created(), notes.modified(), notes.is_new), (5, 9, false));
        assert_eq!(notes.places().collect::<Vec<_>>(), ["Passwords/mail", "Secret Service/x"]);
        assert_eq!((notes.entry_created("Passwords/mail"), notes.entry_modified("Passwords/mail"), notes.kind("Passwords/mail")), (7, 9, Some("text/plain")));
        let find = |notes: &Notes, a: &[(&str, &str)]| notes.find(&about(a)).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(find(&notes, &[("user", "mail")]), ["Passwords/mail"]);
        assert_eq!(find(&notes, &[]), ["Passwords/mail"]);
        assert!(find(&notes, &[("user", "mail"), ("server", "x")]).is_empty() && find(&notes, &[("$fdo_created", "7")]).is_empty());
        notes.set("a/b", Some("text/plain"), &about(&[("user", "b")]));
        notes.rename("Passwords/mail", "Passwords/post");
        notes.set("Secret Service/x", None, &about(&[]));
        assert!(notes.is_new && notes.modified() > 9);
        Notes::write(&file, &notes.text().unwrap()).unwrap();
        let mut again = Notes::read(&file);
        assert_eq!(again.all, notes.all);
        assert_eq!((again.entry_created("Passwords/post"), &*again.about("a/b")["user"]), (7, "b"));
        again.remove("a/b");
        assert!(!again.has("a/b") && !again.has("$fdo_created"));
    }

    #[test]
    fn no_file() {
        let folder = tempfile::tempdir().unwrap();
        let notes = Notes::read(&folder.path().join("none"));
        assert!(notes.places().next().is_none() && notes.created() > 0 && !notes.is_new);
        fs::write(folder.path().join("bad"), "[1").unwrap();
        assert!(Notes::read(&folder.path().join("bad")).places().next().is_none());
    }
}
