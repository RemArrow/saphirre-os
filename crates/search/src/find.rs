// SPDX-FileCopyrightText: 2013-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which files fit to a search. After Baloo's `SearchStore`. Each word of the index has a sorted list of its files, so
//! that this is only about putting such lists together.
use crate::codec::{read_ids, read_places};
use crate::index::{Id, Known};
use crate::properties::{Kind, PROPERTIES};
use crate::query::{How, Term};
use crate::store::{LONGEST_KEY, Look, Table};
use crate::words::words;
use anyhow::Result;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};
use jiff::{Span, Zoned};

type Files = Vec<Id>;

/// Shorter ones begin too many words.
const SHORTEST: usize = 3;

pub const TYPES: [&str; 9] = ["archive", "audio", "video", "image", "document", "spreadsheet", "presentation", "text", "folder"];

pub fn both(a: &[Id], b: &[Id]) -> Files {
    let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let mut rest = many;
    let is_there = |id: &&Id| {
        rest = &rest[rest.partition_point(|other| other < id)..];
        rest.first() == Some(id)
    };
    few.iter().filter(is_there).copied().collect()
}

fn sorted(mut all: Files) -> Files {
    all.sort_unstable();
    all.dedup();
    all
}

fn is_key(word: &[u8]) -> bool { (1..=LONGEST_KEY).contains(&word.len()) }

/// Those with exactly this word
fn with(look: &Look, word: &[u8]) -> Result<Files> { Ok(if is_key(word) { look.get(Table::Files, word)?.map(read_ids).unwrap_or_default() } else { Files::new() }) }

/// Those with a word that begins like this, and whose rest fits
fn beginning(look: &Look, start: &[u8], fits: impl Fn(&[u8]) -> bool) -> Result<Files> {
    let mut all = Files::new();
    if is_key(start) {
        look.from(Table::Files, start, |word, files| {
            let Some(rest) = word.strip_prefix(start) else { return false };
            if fits(rest) {
                all.extend(read_ids(files));
            }
            true
        })?;
    }
    Ok(sorted(all))
}

/// Those with one word right behind the other
fn phrase(look: &Look, all: &[Vec<u8>]) -> Result<Files> {
    let mut found: Option<Vec<(Id, Vec<u32>)>> = None;
    for word in all {
        let Some(places) = is_key(word).then(|| look.get(Table::Places, word)).transpose()?.flatten().map(read_places) else { return Ok(Files::new()) };
        let Some(before) = found.take() else {
            found = Some(places);
            continue;
        };
        // What stays is where the last word is.
        let mut next = places.into_iter().peekable();
        let both = before.into_iter().filter_map(|(id, ends)| {
            while next.next_if(|(other, _)| *other < id).is_some() {}
            let (_, mut places) = next.next_if(|(other, _)| *other == id)?;
            places.retain(|p| p.checked_sub(1).is_some_and(|p| ends.binary_search(&p).is_ok()));
            (!places.is_empty()).then_some((id, places))
        });
        found = Some(both.collect());
    }
    Ok(found.unwrap_or_default().into_iter().map(|(id, _)| id).collect())
}

/// Those with all of the words in one of their texts, one behind the other. `text` knows what a file has there.
fn in_text(look: &Look, prefix: &str, value: &str, how: How, text: impl Fn(Id) -> Result<Option<String>>) -> Result<Files> {
    let all = words(value);
    let key = |word: &[u8]| [prefix.as_bytes(), word].concat();
    if let [word] = &all[..] {
        return if how == How::Contains && word.len() >= SHORTEST { beginning(look, &key(word), |_| true) } else { with(look, &key(word)) };
    }
    let mut found: Option<Files> = None;
    for word in &all {
        let files = with(look, &key(word))?;
        found = Some(found.map_or_else(|| files.clone(), |f| both(&f, &files)));
    }
    let mut files = Files::new();
    for id in found.unwrap_or_default() {
        if text(id)?.is_some_and(|t| words(&t).windows(all.len()).any(|w| w == all)) {
            files.push(id);
        }
    }
    Ok(files)
}

/// A text that programs show about a file
fn about(look: &Look, id: Id, key: &str) -> Result<Option<String>> {
    let about = look.get(Table::About, &id.to_ne_bytes())?.and_then(|t| serde_json::from_slice::<serde_json::Value>(t).ok());
    Ok(about.and_then(|a| Some(a.get(key)?.as_str()?.to_owned())).filter(|t| !t.is_empty()))
}

fn in_kind(look: &Look, value: &str, how: How) -> Result<Files> {
    // Files without it are from an old index. That has the places of these words.
    let files = in_text(look, "M", value, how, |id| about(look, id, "M"))?;
    let all: Vec<_> = words(value).iter().map(|w| [b"M", &w[..]].concat()).collect();
    if all.len() < 2 {
        return Ok(files);
    }
    let mut old = phrase(look, &all)?;
    let mut problem = Ok(());
    old.retain(|id| about(look, *id, "M").map(|m| m.is_none()).unwrap_or_else(|e| { problem = Err(e); false }));
    problem.map(|()| sorted([files, old].concat()))
}

fn in_property(look: &Look, number: u32, value: &str, how: How) -> Result<Files> { in_text(look, &format!("X{number}-"), value, how, |id| about(look, id, &number.to_string())) }

fn in_content(look: &Look, prefix: &str, value: &str, how: How) -> Result<Files> {
    let all: Vec<_> = words(value).iter().map(|w| [prefix.as_bytes(), w].concat()).collect();
    match &all[..] {
        [word] if how == How::Contains && word.len() - prefix.len() >= SHORTEST => beginning(look, word, |_| true),
        [word] => with(look, word),
        all => phrase(look, all),
    }
}

pub fn of_type(look: &Look, name: &str) -> Result<Files> {
    let number = TYPES.iter().position(|t| t.eq_ignore_ascii_case(name));
    number.map_or_else(|| Ok(Files::new()), |n| with(look, format!("T{}", n + 1).as_bytes()))
}

/// The folder itself, too
pub fn in_folder(look: &Look, path: &str) -> Result<Files> {
    let start = if path.starts_with('/') { look.find(path.as_bytes())? } else { None };
    let (mut all, mut next) = (Files::from_iter(start), Vec::from_iter(start));
    // A broken index could go in circles.
    let most = look.count(Table::Names)?;
    while let Some(folder) = next.pop().filter(|_| all.len() <= most) {
        let inside = look.inside(folder)?;
        all.extend(&inside);
        next.extend(inside);
    }
    Ok(sorted(all))
}

/// A date with or without a time, and the place where it's meant
struct Moment {
    time: DateTime,
    zone: Option<Offset>,
}

impl Moment {
    /// As Qt reads it: 2026-12-24, 2026-12-24T18:30, 2026-12-24 18:30:15Z, 2026-12-24T18:30+01:00
    fn read(text: &str) -> Option<Self> {
        let number = |t: &str| t.bytes().all(|b| b.is_ascii_digit()).then(|| t.parse::<i16>().ok()).flatten();
        let (date, rest) = text.split_at_checked(10)?;
        let is_sign = |at: usize| date.as_bytes()[at].is_ascii_punctuation();
        let date = Date::new(number(date.get(..4)?)?, i8::try_from(number(date.get(5..7)?)?).ok()?, i8::try_from(number(date.get(8..)?)?).ok()?).ok().filter(|_| is_sign(4) && is_sign(7))?;
        if rest.is_empty() {
            return Some(Self { time: date.at(0, 0, 0, 0), zone: None });
        }
        let mut rest = rest.strip_prefix(['T', 't', ' ']).filter(|r| !r.is_empty())?;
        let mut zone = None;
        if let Some(time) = rest.strip_suffix(['Z', 'z']) {
            (rest, zone) = (time, Some(Offset::UTC));
        } else if let Some(at) = rest.rfind(['+', '-']) {
            let digits = rest[at + 1..].replacen(':', "", 1);
            let (hours, minutes) = digits.split_at_checked(2)?;
            let seconds = i32::from(number(hours).filter(|h| *h < 24)?) * 3600 + i32::from(if minutes.is_empty() { 0 } else { number(minutes).filter(|m| *m < 60)? }) * 60;
            zone = Some(Offset::from_seconds(if rest[at..].starts_with('-') { -seconds } else { seconds }).ok()?);
            rest = &rest[..at];
        }
        let mut parts = [0; 3];
        let rest = rest.split(['.', ',']).next()?;
        for (i, part) in rest.split(':').enumerate() {
            *parts.get_mut(i)? = i8::try_from(number(part).filter(|_| part.len() == 2)?).ok()?;
        }
        let is_end = parts == [24, 0, 0];
        let time = date.to_datetime(if is_end { Time::midnight() } else { Time::new(parts[0], parts[1], parts[2], 0).ok()? });
        Some(Self { time: if is_end { time.checked_add(Span::new().days(1)).ok()? } else { time }, zone })
    }

    /// As it's in the index
    fn write(&self) -> String {
        let zone = match self.zone {
            None => String::new(),
            Some(Offset::UTC) => "Z".to_owned(),
            Some(zone) => {
                let (sign, minutes) = (if zone.is_negative() { '-' } else { '+' }, zone.seconds().abs() / 60);
                format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
            }
        };
        format!("{}{zone}", self.time.strftime("%Y-%m-%dT%H:%M:%S"))
    }

    fn zoned(&self) -> Option<Zoned> { self.time.to_zoned(self.zone.map_or_else(TimeZone::system, TimeZone::fixed)).ok() }
}

/// The first and the last second that fit, if the index can have any of them
fn times(value: &str, how: How) -> Option<(u32, u32)> {
    const LAST: i64 = u32::MAX as i64;
    let moment = Moment::read(value)?;
    let time = moment.zoned()?.timestamp().as_second();
    let (first, last) = match how {
        How::Contains | How::Equal => {
            let day = moment.time.date().to_zoned(TimeZone::system()).ok()?;
            (day.timestamp().as_second(), day.end_of_day().ok()?.timestamp().as_second())
        }
        How::AtMost => (0, time),
        How::Less => (0, time - 1),
        How::AtLeast => (time, LAST),
        How::More => (time + 1, LAST),
    };
    Some((u32::try_from(first.max(0)).ok()?, u32::try_from(last.min(LAST)).ok()?)).filter(|(first, last)| first <= last)
}

fn changed(look: &Look, value: &str, how: How) -> Result<Files> {
    let (Some((first, last)), mut all) = (times(value, how), Files::new()) else { return Ok(Files::new()) };
    look.from(Table::Changed, &first.to_ne_bytes(), |time, id| {
        let is_in = time.try_into().is_ok_and(|t| u32::from_ne_bytes(t) <= last);
        all.extend(id.try_into().ok().filter(|_| is_in).map(Id::from_ne_bytes));
        is_in
    })?;
    Ok(sorted(all))
}

/// Whatever is more or less than the value
fn compared(look: &Look, prefix: &str, kind: Kind, value: &str, how: How) -> Result<Files> {
    let is_less = matches!(how, How::Less | How::AtMost);
    let text = |rest: &[u8]| std::str::from_utf8(rest).ok().map(str::to_owned);
    let value = value.trim();
    match kind {
        Kind::Number => {
            let Ok(value) = value.parse::<i64>() else { return Ok(Files::new()) };
            let limit = match how {
                How::More => value.saturating_add(1),
                How::Less => value.saturating_sub(1),
                _ => value,
            };
            beginning(look, prefix.as_bytes(), |rest| text(rest).and_then(|t| t.parse::<i64>().ok()).is_some_and(|n| if is_less { n <= limit } else { n >= limit }))
        }
        Kind::Fraction => {
            let Ok(limit) = value.parse::<f64>() else { return Ok(Files::new()) };
            beginning(look, prefix.as_bytes(), |rest| text(rest).and_then(|t| t.parse::<f64>().ok()).is_some_and(|n| if is_less { n <= limit } else { n >= limit }))
        }
        Kind::Time => {
            let Some(limit) = Moment::read(value).map(|m| m.write()) else { return Ok(Files::new()) };
            beginning(look, prefix.as_bytes(), |rest| if is_less { rest <= limit.as_bytes() } else { rest >= limit.as_bytes() })
        }
        Kind::Text | Kind::Address => Ok(Files::new()),
    }
}

/// Without the name of a property: in the name of a file, in what it says, and in what it says about itself
fn anywhere(look: &Look, value: &str, how: How) -> Result<Files> {
    let mut all = [word(look, "filename", how, value)?, in_content(look, "", value, how)?].concat();
    for (number, ..) in PROPERTIES.iter().filter(|p| p.2) {
        all.extend(in_property(look, *number, value, how)?);
    }
    Ok(sorted(all))
}

fn word(look: &Look, property: &str, how: How, value: &str) -> Result<Files> {
    if value.is_empty() {
        return Ok(Files::new());
    }
    let property = property.to_lowercase();
    let (prefix, kind) = match &*property {
        "" => return anywhere(look, value, how),
        "type" | "kind" => return of_type(look, value),
        "includefolder" => return in_folder(look, value),
        "modified" | "mtime" => return changed(look, value, how),
        "filename" => return in_text(look, "F", value, how, |id| Ok(look.place(id)?.map(|(_, name)| String::from_utf8_lossy(name).into_owned()))),
        "mimetype" => return in_kind(look, value, how),
        "metadata" => {
            let mut all = Files::new();
            for (number, ..) in PROPERTIES.iter().filter(|p| p.2) {
                all.extend(in_property(look, *number, value, how)?);
            }
            return Ok(sorted(all));
        }
        "tag" if how == How::Equal => return with(look, format!("TAG-{value}").as_bytes()),
        "content" => (String::new(), Kind::Text),
        "rating" => ("R".to_owned(), Kind::Number),
        "tag" | "tags" => ("TA".to_owned(), Kind::Text),
        "usercomment" => ("C".to_owned(), Kind::Text),
        name => match PROPERTIES.iter().find(|p| p.1.eq_ignore_ascii_case(name)) {
            Some((number, _, _, Kind::Text, ..)) => return in_property(look, *number, value, how),
            Some((number, _, _, kind, ..)) => (format!("X{number}-"), *kind),
            // Something like http://www.kde.org
            None => {
                let sign = match how {
                    How::Contains => ":",
                    How::Equal => "=",
                    How::Less => "<",
                    How::AtMost => "<=",
                    How::More => ">",
                    How::AtLeast => ">=",
                };
                return anywhere(look, &format!("{property}{sign}{value}"), How::Equal);
            }
        },
    };
    match how {
        How::Contains if kind == Kind::Number => in_content(look, &prefix, value, How::Equal),
        How::Contains | How::Equal => in_content(look, &prefix, value, how),
        _ => compared(look, &prefix, kind, value, how),
    }
}

/// Looks for words without a property only in some places: `filename`, `content` and `metadata`.
pub fn only_in(term: Term, places: &[&str]) -> Term {
    match term {
        Term::Word { property, how, value } if property.is_empty() => Term::Any(places.iter().map(|p| Term::Word { property: (*p).into(), how, value: value.clone() }).collect()),
        Term::All(all) => Term::All(all.into_iter().map(|t| only_in(t, places)).collect()),
        Term::Any(all) => Term::Any(all.into_iter().map(|t| only_in(t, places)).collect()),
        term => term,
    }
}

/// The files that fit, sorted by their numbers
pub fn files(look: &Look, term: &Term) -> Result<Files> {
    match term {
        Term::Nothing => Ok(Files::new()),
        Term::Word { property, how, value } => word(look, property, *how, value),
        Term::Any(all) => Ok(sorted(all.iter().map(|t| files(look, t)).collect::<Result<Vec<_>>>()?.concat())),
        Term::All(all) => {
            let mut found: Option<Files> = None;
            for term in all {
                let next = files(look, term)?;
                let now = found.map_or_else(|| next.clone(), |f| both(&f, &next));
                if now.is_empty() {
                    return Ok(now);
                }
                found = Some(now);
            }
            Ok(found.unwrap_or_default())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_at_the_ends() {
        for (value, how, is) in [
            ("1970-01-01T00:00:00Z", How::Less, None),
            ("1970-01-01T00:00:00Z", How::AtMost, Some((0, 0))),
            ("1970-01-01T00:00:01Z", How::Less, Some((0, 0))),
            ("0000-01-01", How::Equal, None),
            ("0000-01-01", How::More, Some((0, u32::MAX))),
            ("2106-02-07T06:28:15Z", How::More, None),
            ("2106-02-07T06:28:15Z", How::AtLeast, Some((u32::MAX, u32::MAX))),
            ("2200-01-01", How::Less, Some((0, u32::MAX))),
            ("2200-01-01", How::Contains, None),
        ] {
            assert_eq!(times(value, how), is, "{value} {how:?}");
        }
    }
}
