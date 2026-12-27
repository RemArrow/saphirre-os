// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The options that the compositor gives us.
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Words(BTreeMap<String, String>);

/// Qt takes these for itself.
const QT: &str = "platform";

impl Words {
    /// `--name value` or `--name=value`, whatever the value looks like: windows can be called anything. Fails with the word
    /// that is wrong.
    pub fn read(words: &[String], known: &[&str]) -> Result<Self, String> {
        let mut all = BTreeMap::new();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            let Some(option) = word.strip_prefix("--").or_else(|| word.strip_prefix('-')) else { continue };
            let (name, value) = option.split_once('=').map_or((option, None), |(n, v)| (n, Some(v.to_owned())));
            if name != QT && !known.contains(&name) {
                return Err(word.clone());
            }
            let value = value.or_else(|| words.next().cloned()).ok_or_else(|| word.clone())?;
            all.insert(name.to_owned(), value);
        }
        Ok(Self(all))
    }

    pub fn get(&self, name: &str) -> Option<&str> { self.0.get(name).map(String::as_str).filter(|v| !v.is_empty()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options() {
        let read = |all: &[&str]| Words::read(&all.iter().map(ToString::to_string).collect::<Vec<_>>(), &["pid", "wid"]);
        let words = read(&["-platform", "wayland", "--pid", "5", "word", "--wid=--a=b"]).unwrap();
        assert_eq!([words.get("platform"), words.get("pid"), words.get("wid"), words.get("word")], [Some("wayland"), Some("5"), Some("--a=b"), None]);
        assert_eq!(read(&["--wid", "--pid", "--pid", ""]).unwrap().get("wid"), Some("--pid"));
        assert_eq!(read(&["--wid", "x", "--pid"]).unwrap_err(), "--pid");
        assert_eq!(read(&["--what", "x"]).unwrap_err(), "--what");
    }
}
