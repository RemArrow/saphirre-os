// SPDX-FileCopyrightText: 2012-2015 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooshow6`: shows what the index knows about files. KDE's is never translated, because it looks for the texts of
//! `balooshow5`. Only the names of properties are.
use super::options::Program;
use super::say;
use crate::codec::read_words;
use crate::disk::Disk;
use crate::index::{Id, Known};
use crate::properties::PROPERTIES;
use crate::store::{Look, Store, Table};
use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use saphirre_kde::config::Value as _;
use saphirre_kde::text::Texts;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::{IsTerminal, stdout};
use std::path::Path;
use std::process::ExitCode;

const RED: u8 = 31;
const PLAIN: u8 = 28;
const GREEN: u8 = 32;

fn system(id: Id) -> u32 { id as u32 }

fn inode(id: Id) -> u32 { (id >> 32) as u32 }

/// Decimal or else hexadecimal, as Qt reads it
fn number(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = text.strip_prefix('+').unwrap_or(text);
    digits.parse().ok().or_else(|| u64::from_str_radix(digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")).unwrap_or(digits), 16).ok()).filter(|_| !digits.starts_with(['+', '-']))
}

fn name(number: i32) -> (&'static str, &'static str, &'static str) { PROPERTIES.iter().find(|p| i64::from(p.0) == i64::from(number)).map_or(("empty", "@label", "Empty"), |p| (p.1, p.4, p.5)) }

/// A value as a text
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(is) => is.to_string(),
        Value::Number(n) => n.as_i64().map_or_else(|| n.as_f64().unwrap_or_default().text(), |n| n.to_string()),
        Value::Array(all) => all.iter().map(text).collect::<Vec<_>>().join(", "),
        Value::Null | Value::Object(_) => String::new(),
    }
}

fn time(seconds: u32) -> String {
    let time = Timestamp::from_second(seconds.into()).map(|t| t.to_zoned(TimeZone::system()).strftime("%Y-%m-%dT%H:%M:%S").to_string());
    format!("{seconds} {}", time.unwrap_or_default())
}

struct Show<'a> {
    look: &'a Look<'a>,
    /// What people call the properties
    labels: Texts,
    /// Also the words
    everything: bool,
    in_colour: bool,
}

/// What is wrong with a word of the index
fn broken(what: &str, word: &str, bytes: &[u8]) -> String {
    let mut code = String::new();
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~".contains(b) { code.push(char::from(*b)) } else { _ = write!(code, "%{b:02X}") }
    }
    format!("Internal Error - malformed property term ({what}): '{word}' in '{code}'\n")
}

/// The words of each property, and what is wrong with others
fn by_property(all: &[&Vec<u8>]) -> String {
    let (mut out, mut words) = (String::new(), BTreeMap::<i32, Vec<String>>::new());
    for bytes in all {
        let word = String::from_utf8_lossy(bytes);
        if !word.starts_with('X') {
            continue;
        }
        let end = word.char_indices().skip(2).find(|(_, c)| *c == '-').map(|(at, _)| at);
        match end {
            _ if word.encode_utf16().count() < 4 => out += &broken("short", &word, bytes),
            Some(end) if end + 1 < word.len() => match word[1..end].trim().parse() {
                Ok(number) => words.entry(number).or_default().push(word[end + 1..].into()),
                Err(_) => out += &broken("bad index", &word[1..end], bytes),
            },
            _ => out += &broken("no data", &word, bytes),
        }
    }
    words.iter().fold(out, |out, (number, words)| out + &format!("{}: {}\n", name(*number).0, words.join(" ")))
}

impl Show<'_> {
    fn colour(&self, text: &str, colour: u8) -> String { if self.in_colour { format!("\x1b[0;{colour}m{text}\x1b[0;0m") } else { text.into() } }

    fn path(&self, id: Id) -> Result<String> { Ok(self.look.path(id)?.map(|p| String::from_utf8_lossy(&p).into_owned()).unwrap_or_default()) }

    fn list(&self, table: Table, id: Id) -> Result<Vec<Vec<u8>>> { Ok(self.look.get(table, &id.to_ne_bytes())?.map(read_words).unwrap_or_default()) }

    /// `known` is the path in the index.
    fn file(&self, id: Id, path: &str, known: &str) -> Result<String> {
        let mut out = String::new();
        if id != 0 {
            out += &format!("{} {} {} ", self.colour(&format!("{id:x}"), RED), self.colour(&system(id).to_string(), PLAIN), self.colour(&inode(id).to_string(), PLAIN));
        }
        if !self.look.has(id)? {
            return Ok(out + &format!("{path}: No index information found\n"));
        }
        out += &self.colour(path, GREEN);
        if !known.is_empty() && known != path {
            out += &format!(" [{known}]");
        }
        let times = self.look.times(id)?;
        out += &format!("\n\tMtime: {}\n\tCtime: {}\n", time(times.content), time(times.properties));
        let about: BTreeMap<String, Value> = self.look.get(Table::About, &id.to_ne_bytes())?.and_then(|a| serde_json::from_slice(a).ok()).unwrap_or_default();
        if let Some(kind) = about.get("M") {
            out += &format!("\tMimetype: {}\n", text(kind));
        }
        let mut properties: Vec<(i32, &Value)> = about.iter().filter_map(|(key, value)| Some((key.parse().ok()?, value))).collect();
        properties.sort_by_key(|p| p.0);
        if !properties.is_empty() {
            out += "\tCached properties:\n";
        }
        for (number, value) in properties {
            let (name, context, label) = name(number);
            let label = self.labels.get(context, label);
            out += &if self.everything { format!("\t\t[{number}\t{name}]:\t{label}: {}\n", text(value)) } else { format!("\t\t{label}: {}\n", text(value)) };
        }
        if self.everything {
            out += &self.words(id)?;
        }
        Ok(out)
    }

    fn words(&self, id: Id) -> Result<String> {
        let join = |all: &[&Vec<u8>]| all.iter().map(|w| String::from_utf8_lossy(w) + " ").collect::<String>();
        let [names, tags, all] = [Table::NameWords, Table::TagWords, Table::Words].map(|table| self.list(table, id));
        let (names, tags, all) = (names?, tags?, all?);
        // Whatever says something about the file begins with a capital letter.
        let (properties, plain): (Vec<_>, Vec<_>) = all.iter().partition(|w| w.first().is_some_and(u8::is_ascii_uppercase));
        Ok(format!("\nInternal Info\nFile Name Terms: {}\nXAttr Terms: {}\nPlain Text Terms: {}\nProperty Terms: {}\n{}", join(&names.iter().collect::<Vec<_>>()), join(&tags.iter().collect::<Vec<_>>()), join(&plain), join(&properties), by_property(&properties)))
    }
}

pub fn run() -> Result<ExitCode> {
    let program = Program::new("balooshow", String::new())
        .choice(&["x"], "", "Print internal info".into())
        .choice(&["i"], "", "Arguments are interpreted as inode numbers (requires -d)".into())
        .choice(&["d"], "deviceId", "Device id for the files".into())
        .argument("files", "[file|id|inode...]", "Urls, document ids or inodes of the files".into())
        .with_help();
    let given = program.given();
    if given.rest.is_empty() {
        program.show_help(1)
    }
    let device = given.has("i").then(|| given.value("d").and_then(number).map_or(0, |n| n as u32));
    if device == Some(0) {
        // KDE's has a sentence for that, but it never gets to see the light of day.
        program.show_help(1)
    }
    let Ok(store) = Store::open_to_look(&crate::data()?) else {
        say("The Baloo index could not be opened. Please run \"balooctl status\" to see if Baloo is enabled and working.\n");
        return Ok(ExitCode::FAILURE);
    };
    let (look, disk) = (store.look()?, Disk::new());
    let show = Show { look: &look, labels: Texts::load("kfilemetadata6"), everything: given.has("x"), in_colour: stdout().is_terminal() };
    for file in &given.rest {
        let id = if let Some(device) = device {
            let Some(inode) = number(file) else {
                say(format!("{file}: Failed to parse inode number\n"));
                continue;
            };
            inode << 32 | u64::from(device)
        } else if Path::new(file).exists() {
            let id = disk.id_of(file.as_bytes()).unwrap_or_default();
            if let Some(other) = look.find(file.as_bytes())?.filter(|other| *other != id) {
                let sign = |is_same| if is_same { "== " } else { "<-> " };
                say(format!("The document IDs of the Baloo DB and the filesystem are different:\nUrl: {file}\nID:       {other} (DB) <-> {id} (FS)\nInode:    {} (DB) {}{} (FS)\nDeviceID: {} (DB) {}{} (FS)\n", inode(other), sign(inode(other) == inode(id)), inode(id), system(other), sign(system(other) == system(id)), system(id)));
            }
            say(show.file(id, file, &show.path(id)?)?);
            continue;
        } else if let Some(id) = number(file) {
            id
        } else {
            say(format!("{file}: Not a valid url or document id\n"));
            continue;
        };
        let path = show.path(id)?;
        say(show.file(id, &path, &path)?);
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_values() {
        assert_eq!(["12", "0x12", "ff", " 7", "+5", "-5", "x", ""].map(number), [Some(12), Some(18), Some(255), Some(7), Some(5), None, None, None]);
        let value: Value = serde_json::from_str(r#"["a", 1, 2.5, 3.0, true, null]"#).unwrap();
        assert_eq!(text(&value), "a, 1, 2.5, 3, true, ");
        assert_eq!((system(0x5_0000_0007), inode(0x5_0000_0007)), (7, 5));
    }

    #[test]
    fn words_of_properties() {
        let all: Vec<Vec<u8>> = ["Mtext", "X20-5", "X9-one", "X9-two", "X1", "X9-", "Xa-b", "X100-c"].iter().map(|w| w.as_bytes().to_vec()).collect();
        let expected = ["Internal Error - malformed property term (short): 'X1' in 'X1'\n", "Internal Error - malformed property term (short): 'X9-' in 'X9-'\n", "Internal Error - malformed property term (bad index): 'a' in 'Xa-b'\n", "artist: one two\n", "lineCount: 5\n", "empty: c\n"].concat();
        assert_eq!(by_property(&all.iter().collect::<Vec<_>>()), expected);
    }
}
