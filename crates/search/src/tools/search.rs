// SPDX-FileCopyrightText: 2013-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `baloosearch6`: shows the paths of the files that fit to a search.
use super::options::{Given, Program};
use super::{Words, complain, leave, say};
use crate::find;
use crate::index::{Id, Known};
use crate::properties::PROPERTIES;
use crate::query::parse;
use crate::store::{Look, Store};
use anyhow::Result;
use saphirre_kde::text::Texts;
use std::cmp::Reverse;
use std::fs;
use std::io::{BufWriter, Write, stdout};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

/// In the order of the help, not in that of their numbers
const TYPES: [&str; 9] = ["Archive", "Audio", "Document", "Image", "Presentation", "Spreadsheet", "Text", "Video", "Folder"];
const PLACES: [(&str, &str); 3] = [("filename", "File name"), ("content", "File textual content"), ("metadata", "File metadata properties")];
/// What the index itself knows about files, next to `PROPERTIES`. KDE doesn't translate these.
const OWN: [(&str, &str); 9] = [
    ("fileName", "File name"), ("content", "File textual content"), ("type", "File type class (see --listTypes)"), ("mimetype", "File mimetype"), ("modified", "File modification time"),
    ("tags", "File XAttr tags"), ("rating", "File XAttr rating"), ("usercomment", "File XAttr comment"), ("includefolder", "File (indirect) parent directory"),
];

fn program(words: &Words) -> Program {
    let get = |text| words.get(text);
    let value = |name| words.texts.get("option value name", name);
    Program::new("Baloo", get("A tool to search through the files indexed by Baloo"))
        .choice(&["l", "limit"], &value("limit"), get("The maximum number of results"))
        .choice(&["o", "offset"], &value("offset"), get("Offset from which to start the search"))
        .choice(&["scope"], &value("searchScope"), get("Scope used to look for matches"))
        .choice(&["t", "type"], &value("typeString"), get("Type of data to be searched"))
        .choice(&["listScopes"], "", get("Show supported <searchScope> values"))
        .choice(&["listTypes"], "", get("Show supported <typeString> values"))
        .choice(&["listProperties"], "", get("Show property names supported in query."))
        .choice(&["d", "directory"], &value("directory"), get("Limit search to specified directory"))
        .choice(&["i", "id"], "", get("Show document IDs"))
        .choice(&["s", "sort"], "auto|time|none", get("Sorting criteria"))
        .argument(&get("query [(|AND|OR) query ...]"), &get("query [(|AND|OR) query ...]"), get("List of words to query for.\nEach query may be single value, or a value prefixed with a property name.\nQueries may be nested, and grouped with parentheses.\n\n\nExample:\nbaloosearch6 -t image 'width<=2000 (filename:png OR filename:jpeg OR filename:jpg)'"))
        .with_help()
        .with_version()
}

/// What there is to choose from
type List = fn(&Words) -> String;

/// Names and what they mean, below a line that says so
fn list<'a>(head: &str, width: usize, rows: impl Iterator<Item = (&'a str, String)>) -> String {
    let rows: String = rows.map(|(name, label)| format!("{name:width$} {label}\n")).collect();
    format!("{head}\n{}\n{rows}", "=".repeat(head.chars().count()))
}

fn types(words: &Words) -> String {
    let names = Texts::load("kfilemetadata6");
    list(&words.texts.get("'listTypes' table header", "<typeString>     Description"), 16, TYPES.iter().map(|t| (*t, names.get("@label", t))))
}

fn places(words: &Words) -> String { list(&words.texts.get("'listScopes' table header", "<searchScope>   Description"), 16, PLACES.iter().map(|p| (p.0, p.1.into()))) }

fn properties(words: &Words) -> String {
    let names = Texts::load("kfilemetadata6");
    let head = |text| words.texts.get("'listProperties' table header", text);
    let known = list(&head("Metadata Property Name                 Description"), 38, PROPERTIES.iter().map(|p| (p.1, names.get(p.4, p.5))));
    let own = list(&head("File Property Name                     Description"), 38, OWN.iter().map(|p| (p.0, p.1.into())));
    format!("{known}\n{own}")
}

/// A number as Qt reads it: 0 if it isn't one
fn whole(text: Option<&str>, default: i32) -> u32 { text.map_or(default, |t| t.trim().parse().unwrap_or(0)) as u32 }

/// The places that somebody wants to search. With all of them, a search is as usual.
fn wanted(given: &Given) -> Vec<&'static str> {
    let all = match given.values("scope")[..] {
        [one] => one.split(',').collect(),
        ref several => several.to_vec(),
    };
    all.iter().filter_map(|name| PLACES.iter().find(|p| p.0 == name.to_lowercase())).map(|p| p.0).collect()
}

/// What to look for
struct Question {
    text: String,
    places: Vec<&'static str>,
    kind: String,
    folder: Option<String>,
    is_sorted: bool,
    offset: u32,
    limit: u32,
}

/// The files that fit, in the order in which they are shown
fn found(look: &Look, question: &Question) -> Result<Vec<Id>> {
    let mut all: Option<Vec<Id>> = None;
    let mut only = |ids: Vec<Id>| all = Some(all.take().map_or_else(|| ids.clone(), |a| find::both(&a, &ids)));
    if !question.text.is_empty() {
        let term = parse(&question.text);
        only(find::files(look, &if question.places.is_empty() { term } else { find::only_in(term, &question.places) })?);
    }
    if !question.kind.is_empty() {
        only(find::of_type(look, &question.kind)?);
    }
    if let Some(folder) = &question.folder {
        only(find::in_folder(look, folder)?);
    }
    let mut all = all.unwrap_or_default();
    if question.is_sorted {
        let mut newest = all.iter().map(|id| Ok((Reverse(look.times(*id)?.content), *id))).collect::<Result<Vec<_>>>()?;
        // Those from the same second are in the order of their numbers. In KDE's, that is a matter of luck.
        newest.sort_unstable();
        all = newest.into_iter().map(|n| n.1).collect();
    }
    let limit = if question.limit == u32::MAX { usize::MAX } else { question.limit as usize };
    Ok(all.into_iter().skip(question.offset as usize).take(limit).collect())
}

pub fn run() -> Result<ExitCode> {
    let words = Words::load("baloosearch6");
    let program = program(&words);
    let given = program.given();
    let lists: [(&str, List); 3] = [("listTypes", types), ("listProperties", properties), ("listScopes", places)];
    if let Some((_, list)) = lists.iter().find(|l| given.has(l.0)) {
        say(list(&words));
        leave(0)
    }
    if given.rest.is_empty() {
        program.show_help(1)
    }
    let kind = given.value("type").unwrap_or_default();
    if !kind.is_empty() && !TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind)) {
        complain(format!("{}\n{}", words.get("ERROR: Invalid \"type\" value, supported values:\n"), types(&words)));
        leave(1)
    }
    let sort = given.value("sort").unwrap_or("auto");
    if !["auto", "time", "none"].contains(&sort) {
        program.show_help(1)
    }
    let folder = match given.value("directory") {
        None => None,
        Some(name) => {
            let Some(path) = fs::canonicalize(name).ok().filter(|p| p.is_dir()) else {
                complain(words.fill("%1 is not a valid directory", &[name]) + "\n");
                leave(1)
            };
            let path = path.to_string_lossy().into_owned();
            let short = Some(name.trim_end_matches('/')).filter(|n| !n.is_empty()).unwrap_or("/");
            if path != short {
                complain(words.fill("Using canonical path '%1' for '%2'", &[&path, short]) + "\n");
            }
            Some(path)
        }
    };
    let question = Question { text: given.rest.join(" "), places: wanted(&given), kind: kind.into(), folder, is_sorted: sort != "none", offset: whole(given.value("offset"), 0), limit: whole(given.value("limit"), -1) };
    let start = Instant::now();
    show(&crate::data()?, &question, given.has("id"))?;
    complain(words.fill("Elapsed: %1 msecs", &[&words.fraction(start.elapsed().as_nanos() as f64 / 1e6)]) + "\n");
    Ok(ExitCode::SUCCESS)
}

/// Without an index, there is nothing to show, and that's no mistake.
fn show(folder: &Path, question: &Question, with_numbers: bool) -> Result<()> {
    let Ok(store) = Store::open_to_look(folder) else { return Ok(()) };
    let look = store.look()?;
    let mut out = BufWriter::new(stdout().lock());
    for id in found(&look, question)? {
        if with_numbers {
            write!(out, "{id:x} ")?;
        }
        out.write_all(&[&look.path(id)?.unwrap_or_default()[..], b"\n"].concat())?;
    }
    Ok(out.flush()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Edit, File, Times};

    #[test]
    fn numbers() {
        assert_eq!(["5", " 7 ", "+3", "x", "", "99999999999", "0x10"].map(|t| whole(Some(t), -1)), [5, 7, 3, 0, 0, 0, 0]);
        assert_eq!((whole(None, -1), whole(Some("-1"), 0), whole(Some("-5"), 0)), (u32::MAX, u32::MAX, u32::MAX - 4));
    }

    #[test]
    fn order_and_limits() -> Result<()> {
        let place = tempfile::tempdir()?;
        let store = Store::open(place.path())?;
        let mut edit = Edit::new(store.change()?);
        // Two of them are from the same second.
        for (id, parent, path, time, kind) in [(1, 0, "/home", 9, "T9"), (4, 1, "/home/a", 5, "T8"), (2, 1, "/home/b", 7, "T8"), (3, 1, "/home/c", 7, "T4")] {
            let words = [(kind.as_bytes().to_vec(), Vec::new()), (b"cat".to_vec(), vec![1])].into();
            let name_words = [([b"F", &path.as_bytes()[path.len() - 1..]].concat(), Vec::new())].into();
            edit.add(&File { id, parent, path: path.into(), words, name_words, times: Times { content: time, properties: time }, ..File::default() }, &|_| Some(1))?;
        }
        edit.commit()?;
        let look = store.look()?;
        let ask = |text: &str, change: &dyn Fn(&mut Question)| {
            let mut question = Question { text: text.into(), places: Vec::new(), kind: String::new(), folder: None, is_sorted: true, offset: 0, limit: u32::MAX };
            change(&mut question);
            found(&look, &question).unwrap()
        };
        assert_eq!(ask("cat", &|_| {}), [1, 2, 3, 4]);
        assert_eq!(ask("cat", &|q| q.limit = 2), [1, 2]);
        assert_eq!(ask("cat", &|q| (q.offset, q.limit) = (1, 2)), [2, 3]);
        assert_eq!(ask("cat", &|q| q.offset = u32::MAX), [0; 0]);
        assert_eq!(ask("cat", &|q| q.limit = 0), [0; 0]);
        assert_eq!(ask("cat", &|q| (q.kind, q.is_sorted) = ("text".into(), false)), [2, 4]);
        assert_eq!(ask("", &|q| q.kind = "IMAGE".into()), [3]);
        assert_eq!(ask("", &|q| q.folder = Some("/home".into())), [1, 2, 3, 4]);
        assert_eq!(ask("", &|_| {}), [0; 0]);
        assert_eq!(ask("cat", &|q| q.places = vec!["filename"]), [0; 0]);
        assert_eq!(ask("b OR cat", &|q| q.places = vec!["filename", "metadata"]), [2]);
        assert_eq!(ask("filename:b OR a", &|q| q.places = vec!["content"]), [2]);
        Ok(())
    }

    #[test]
    fn places_to_search() {
        let given = |all: &[&str]| {
            let words = Words::default();
            program(&words).read(all.iter().map(|w| (*w).into())).unwrap()
        };
        assert_eq!(wanted(&given(&["--scope", "Content,,nothing,filename"])), ["content", "filename"]);
        // Only a single one is taken apart.
        assert_eq!(wanted(&given(&["--scope=content,filename", "--scope=metadata"])), ["metadata"]);
        assert!(wanted(&given(&["cat"])).is_empty());
    }
}
