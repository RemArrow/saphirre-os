// SPDX-FileCopyrightText: 2019 Méven Car <meven.car@kdemail.net>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Programs that don't tell us what they open, but write it into a file: GTK's into `recently-used.xbel`, LibreOffice into
//! its settings.
use crate::apps;
use crate::history::decode;
use anyhow::{Result, bail};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use saphirre_kde::mime::Types;
use std::path::Path;

/// A file that some program opened.
#[derive(Debug, PartialEq)]
pub struct Opened {
    pub agent: String,
    pub kind: String,
    pub resource: String,
    pub title: String,
}

impl Opened {
    fn new(address: &str, agent: String, kind: String) -> Self {
        let resource = address.strip_prefix("file://").map_or_else(|| address.into(), decode);
        let path = if resource.starts_with('/') { &resource } else { address.split(['?', '#']).next().unwrap_or_default() };
        let title = path.split_once("://").map_or(path, |(_, p)| p.split_once('/').map_or("", |(_, p)| p)).rsplit('/').next().unwrap_or_default();
        Self { title: decode(title), agent, kind, resource }
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out += before;
        let Some((name, after)) = after.split_once(';') else { return out + "&" + after };
        match name {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = name.strip_prefix("#x").map_or_else(|| name.strip_prefix('#').and_then(|n| n.parse().ok()), |n| u32::from_str_radix(n, 16).ok());
                out.extend(code.and_then(char::from_u32));
            }
        }
        rest = after;
    }
    out + rest
}

pub enum Token<'a> {
    Start(&'a str, Vec<(&'a str, String)>),
    End(&'a str),
    Text(String),
}

fn attribute<'a>(all: &'a [(&str, String)], name: &str) -> &'a str { all.iter().find(|(n, _)| *n == name).map_or("", |(_, v)| v) }

/// Everything in an XML file that matters here. Fails if the file is not complete.
pub fn xml(text: &str) -> Result<Vec<Token<'_>>> {
    let (mut tokens, mut open, mut rest) = (Vec::new(), Vec::new(), text);
    while let Some(at) = rest.find('<') {
        if !rest[..at].trim().is_empty() {
            tokens.push(Token::Text(unescape(&rest[..at])));
        }
        rest = &rest[at..];
        if let Some((_, end)) = [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>"), ("<!", ">")].iter().find(|(start, _)| rest.starts_with(start)) {
            let Some(at) = rest.find(end) else { bail!("it ends too early") };
            rest = &rest[at + end.len()..];
            continue;
        }
        // An angle bracket may be part of a value.
        let mut quote = None;
        let end = rest.char_indices().find(|&(_, c)| {
            match quote {
                Some(q) if q == c => quote = None,
                None if matches!(c, '"' | '\'') => quote = Some(c),
                _ => {}
            }
            quote.is_none() && c == '>'
        });
        let Some((end, _)) = end else { bail!("it ends too early") };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            if open.pop() != Some(name) {
                bail!("</{name}> has no beginning");
            }
            tokens.push(Token::End(name));
            continue;
        }
        let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
        let (name, mut inside) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut values = Vec::new();
        while let Some((key, after)) = inside.split_once('=') {
            let after = after.trim_start();
            let Some(quote) = after.chars().next().filter(|q| matches!(q, '"' | '\'')) else { bail!("a value without quotes") };
            let Some((value, after)) = after[1..].split_once(quote) else { bail!("a value without an end") };
            values.push((key.trim(), unescape(value)));
            inside = after;
        }
        tokens.push(Token::Start(name, values));
        if empty { tokens.push(Token::End(name)) } else { open.push(name) }
    }
    if tokens.is_empty() || !open.is_empty() {
        bail!("it ends too early");
    }
    Ok(tokens)
}

fn time(text: &str) -> Option<Timestamp> {
    text.parse().ok().or_else(|| text.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok().map(|z| z.timestamp()))
}

/// What was opened after `since`, in the order of the file.
pub fn recently_used(text: &str, since: Timestamp, apps: &[apps::App]) -> Result<Vec<Opened>> {
    let mut all = Vec::new();
    let (mut address, mut kind, mut new) = (String::new(), String::new(), false);
    let mut agent: Option<(Option<Timestamp>, String)> = None;
    for token in xml(text)? {
        match token {
            Token::Start("bookmark", values) => {
                (address, kind, agent) = (attribute(&values, "href").into(), String::new(), None);
                new = ["added", "modified", "visited"].iter().any(|v| time(attribute(&values, v)).is_some_and(|t| t > since));
            }
            Token::Start("bookmark:application", values) => {
                let command = attribute(&values, "exec");
                let command = command.strip_prefix('\'').and_then(|c| c.strip_suffix('\'')).unwrap_or(command);
                let known = apps.iter().find(|a| a.command.to_lowercase() == command.to_lowercase());
                let name = known.map_or_else(|| command.split(' ').next().unwrap_or_default().to_owned(), |a| a.name.clone());
                let used = time(attribute(&values, "modified"));
                if agent.as_ref().is_none_or(|(last, _)| used > *last) {
                    agent = Some((used, name));
                }
            }
            Token::Start("mime:mime-type", values) => kind = attribute(&values, "type").into(),
            Token::End("bookmark") if new => {
                let agent = agent.take().map(|(_, name)| name).unwrap_or_default();
                all.push(Opened::new(&address, agent, std::mem::take(&mut kind)));
            }
            _ => {}
        }
    }
    Ok(all)
}

/// The first file in LibreOffice's list.
pub fn libreoffice(text: &str) -> Result<Option<String>> {
    const LIST: &str = "/org.openoffice.Office.Histories/Histories/org.openoffice.Office.Histories:HistoryInfo['PickList']/OrderList";
    let (mut inside, mut value) = (false, false);
    for token in xml(text)? {
        match token {
            Token::Start("item", values) => inside |= attribute(&values, "oor:path") == LIST,
            Token::Start("value", _) => value = inside,
            Token::Text(text) if value => return Ok(Some(text)),
            Token::End("value") if value => return Ok(Some(String::new())),
            Token::End("node") => inside = false,
            _ => {}
        }
    }
    Ok(None)
}

pub fn opened_with_libreoffice(address: &str, types: &Types) -> Option<Opened> {
    let mut new = Opened::new(address, String::new(), String::new());
    let path = Path::new(&new.resource);
    new.kind = if new.resource.starts_with('/') { types.of(path) } else { types.of_name(path) };
    new.agent = apps::preferred(&new.kind, types)?.name;
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk() {
        let text = r#"<?xml version="1.0"?><!-- a > b --><xbel version="1.0">
          <bookmark href="file:///a%20b.txt" added="2026-01-01T00:00:00Z" modified="2026-01-03T00:00:00.5Z" visited="2026-01-01T00:00:00Z"><info><metadata owner="x">
            <mime:mime-type type="text/plain"/><bookmark:applications>
              <bookmark:application name="Old" exec="&apos;old %u&apos;" modified="2026-01-01T00:00:00Z" count="1"/>
              <bookmark:application name="New" exec="'New --open %u'" modified="2026-01-02T00:00:00Z" count="1"/></bookmark:applications></metadata></info></bookmark>
          <bookmark href="https://b.org/c/d%C3%A4.html?x=1&amp;y" visited="2026-01-04T00:00:00Z"><bookmark:application exec="other --a" modified="?"/></bookmark>
          <bookmark href="file:///old" added="2025-01-01T00:00:00Z"></bookmark></xbel>"#;
        let apps = [apps::App { name: "org.new".into(), command: "new --OPEN %u".into(), ..Default::default() }];
        let all = recently_used(text, "2026-01-02T00:00:00Z".parse().unwrap(), &apps).unwrap();
        let opened = |resource: &str, agent: &str, kind: &str, title: &str| Opened { resource: resource.into(), agent: agent.into(), kind: kind.into(), title: title.into() };
        assert_eq!(all, [opened("/a b.txt", "org.new", "text/plain", "a b.txt"), opened("https://b.org/c/d%C3%A4.html?x=1&y", "other", "", "dä.html")]);
        assert!(recently_used(&text[..text.len() - 3], Timestamp::MIN, &apps).is_err() && recently_used("", Timestamp::MIN, &apps).is_err());
    }

    #[test]
    fn office() {
        let list = |inside: &str| format!(r#"<oor:items><item oor:path="/other"><value>no</value></item><item oor:path="/org.openoffice.Office.Histories/Histories/org.openoffice.Office.Histories:HistoryInfo['PickList']/OrderList"><node oor:name="0">{inside}</node></item></oor:items>"#);
        assert_eq!(libreoffice(&list("<prop><value>file:///a&amp;b.odt</value></prop>")).unwrap(), Some("file:///a&b.odt".into()));
        assert_eq!(libreoffice(&list("")).unwrap(), None);
    }
}
