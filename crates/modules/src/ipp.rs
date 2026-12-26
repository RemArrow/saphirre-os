// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The few things that we ask of the printing system on this computer. It speaks IPP (RFC 8010) over HTTP.
use anyhow::{Context, Result, bail, ensure};
use rustix::process::getuid;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::NamedTempFile;

/// Kinds of values
pub const INTEGER: u8 = 0x21;
pub const ENUM: u8 = 0x23;
pub const NAME: u8 = 0x42;
pub const KEYWORD: u8 = 0x44;
pub const URI: u8 = 0x45;
const CHARSET: u8 = 0x47;
const LANGUAGE: u8 = 0x48;
/// Groups of them
const REQUEST: u8 = 1;
const END: u8 = 3;
pub const PRINTER: u8 = 4;
pub const SUBSCRIPTION: u8 = 6;

const LIMIT: Duration = Duration::from_secs(20);
/// Nothing that we ask for is longer.
const MOST: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Print = 0x02,
    PrinterAttributes = 0x0b,
    ResumePrinter = 0x11,
    Subscribe = 0x16,
    Renew = 0x1a,
    Cancel = 0x1b,
}

pub struct Request {
    what: What,
    /// The part of the server
    place: String,
    bytes: Vec<u8>,
}

fn encoded(name: &str) -> String { name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect() }

/// The name of the user, like the printing system asks for it
fn user() -> String {
    let id = getuid().as_raw().to_string();
    let all = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    all.lines().find_map(|l| {
        let mut parts = l.split(':');
        let name = parts.next()?;
        (parts.nth(1)? == id).then(|| name.to_owned())
    }).or_else(|| std::env::var("USER").ok()).unwrap_or_else(|| "unknown".into())
}

impl Request {
    /// About one printer, or about all of them
    pub fn new(what: What, printer: Option<&str>) -> Self {
        let printer = printer.map_or_else(|| "/".into(), |p| format!("/printers/{}", encoded(p)));
        let uri = format!("ipp://localhost{printer}");
        let place = match what {
            What::ResumePrinter => "/admin/".into(),
            What::Print => printer,
            _ => "/".into(),
        };
        let mut new = Self { what, place, bytes: Vec::new() };
        new.text(CHARSET, "attributes-charset", &["utf-8"]).text(LANGUAGE, "attributes-natural-language", &["en"]).text(URI, "printer-uri", &[&uri]).text(NAME, "requesting-user-name", &[&user()]);
        new
    }

    fn part(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(0x7fff);
        self.bytes.extend((len as u16).to_be_bytes());
        self.bytes.extend(&bytes[..len]);
    }

    /// More values for the same name have none of their own.
    pub fn text(&mut self, kind: u8, name: &str, values: &[&str]) -> &mut Self {
        for (i, value) in values.iter().enumerate() {
            self.bytes.push(kind);
            self.part(if i == 0 { name.as_bytes() } else { b"" });
            self.part(value.as_bytes());
        }
        self
    }

    pub fn number(&mut self, kind: u8, name: &str, value: i32) -> &mut Self {
        self.bytes.push(kind);
        self.part(name.as_bytes());
        self.part(&value.to_be_bytes());
        self
    }

    /// What follows belongs to it.
    pub fn group(&mut self, group: u8) -> &mut Self {
        self.bytes.push(group);
        self
    }

    fn message(&self, file: &[u8]) -> Vec<u8> {
        let mut all = vec![2, 0, 0, self.what as u8, 0, 0, 0, 1, REQUEST];
        all.extend(&self.bytes);
        all.push(END);
        all.extend(file);
        all
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(i32),
    Text(String),
    /// Something that we don't ask for
    Other,
}

/// The groups that came back, with all values for each name
pub type Groups = Vec<(u8, BTreeMap<String, Vec<Value>>)>;

fn parse(reply: &[u8]) -> Option<(u16, Groups)> {
    let mut rest = reply.get(8..)?;
    let status = u16::from_be_bytes(reply.get(2..4)?.try_into().ok()?);
    let (mut groups, mut last) = (Groups::new(), String::new());
    loop {
        let (&kind, after) = rest.split_first()?;
        rest = after;
        match kind {
            END => return Some((status, groups)),
            0..0x10 => {
                groups.push((kind, BTreeMap::new()));
                continue;
            }
            _ => {}
        }
        let mut part = || {
            let (len, after) = rest.split_first_chunk::<2>()?;
            let (part, after) = after.split_at_checked(u16::from_be_bytes(*len).into())?;
            rest = after;
            Some(part)
        };
        let (name, value) = (part()?, part()?);
        if !name.is_empty() {
            last = String::from_utf8_lossy(name).into_owned();
        }
        let value = match kind {
            INTEGER | ENUM => Value::Number(i32::from_be_bytes(value.try_into().ok()?)),
            // With a language: that has a length, and so has the text.
            0x35 | 0x36 => {
                let (len, after) = value.split_first_chunk::<2>()?;
                let (len, text) = after.get(u16::from_be_bytes(*len).into()..)?.split_first_chunk::<2>()?;
                Value::Text(String::from_utf8_lossy(text.get(..u16::from_be_bytes(*len).into())?).into_owned())
            }
            0x41 | NAME | KEYWORD | URI => Value::Text(String::from_utf8_lossy(value).into_owned()),
            _ => Value::Other,
        };
        groups.last_mut()?.1.entry(last.clone()).or_default().push(value);
    }
}

/// The part after the head, also if it comes in pieces
fn body(reply: &[u8]) -> Result<Vec<u8>> {
    let at = reply.windows(4).position(|w| w == b"\r\n\r\n").context("no head")?;
    let (head, mut rest) = (String::from_utf8_lossy(&reply[..at]).to_lowercase(), &reply[at + 4..]);
    // It may say that it is ready to listen before it answers.
    if head.split(' ').nth(1) == Some("100") {
        return body(rest);
    }
    let first = head.lines().next().unwrap_or_default();
    ensure!(first.split(' ').nth(1) == Some("200"), "it says {first}");
    if !head.lines().any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked")) {
        let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).map(|l| l.trim().parse::<usize>()).transpose()?;
        ensure!(length.is_none_or(|l| l == rest.len()), "half an answer");
        return Ok(rest.into());
    }
    let mut all = Vec::new();
    loop {
        let end = rest.windows(2).position(|w| w == b"\r\n").context("half a piece")?;
        let len = usize::from_str_radix(std::str::from_utf8(&rest[..end])?.split(';').next().unwrap_or_default().trim(), 16)?;
        if len == 0 {
            return Ok(all);
        }
        all.extend(rest.get(end + 2..end + 2 + len).context("half a piece")?);
        rest = rest.get(end + 4 + len..).context("half a piece")?;
    }
}

/// Where it listens. If it is on another computer, that doesn't tell us anything.
fn socket() -> Option<PathBuf> {
    match std::env::var("CUPS_SERVER") {
        Ok(server) => server.starts_with('/').then(|| server.into()),
        Err(_) => Some("/run/cups/cups.sock".into()),
    }
}

/// Whether there is something to ask. Asking starts it.
pub fn is_there() -> bool { socket().is_some_and(|s| s.exists()) }

/// Sends something, and gives back what comes.
fn exchange(what: &str, content: &[u8]) -> Result<Vec<u8>> {
    let mut stream = UnixStream::connect(socket().context("the printers belong to another computer")?).context("no printing system")?;
    stream.set_read_timeout(Some(LIMIT))?;
    stream.set_write_timeout(Some(LIMIT))?;
    // It sees for itself whether the name is true.
    let head = format!("{what} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\nAuthorization: PeerCred {}\r\nConnection: close\r\n\r\n", content.len(), user());
    stream.write_all(head.as_bytes())?;
    stream.write_all(content)?;
    let mut reply = Vec::new();
    stream.take(MOST + 1).read_to_end(&mut reply)?;
    ensure!(reply.len() as u64 <= MOST, "it has too much to say");
    body(&reply)
}

fn send(request: &Request, file: &[u8]) -> Result<Groups> {
    let reply = exchange(&format!("POST {}", request.place), &request.message(file))?;
    let (status, groups) = parse(&reply).context("a strange answer")?;
    // Everything below is a kind of "yes".
    if status >= 0x100 {
        bail!("the printing system says no: {status:#06x}");
    }
    Ok(groups)
}

pub async fn ask(request: Request) -> Result<Groups> { blocking::unblock(move || send(&request, &[])).await }

pub async fn print(request: Request, file: PathBuf) -> Result<Groups> { blocking::unblock(move || send(&request, &std::fs::read(&file).with_context(|| file.display().to_string())?)).await }

/// The description of a printer that its driver made, as a file
pub async fn description(printer: &str) -> Result<NamedTempFile> {
    let what = format!("GET /printers/{}.ppd", encoded(printer));
    blocking::unblock(move || {
        let mut file = NamedTempFile::with_suffix(".ppd")?;
        file.write_all(&exchange(&what, &[])?)?;
        Ok(file)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let mut request = Request::new(What::Subscribe, None);
        request.group(SUBSCRIPTION).text(KEYWORD, "events", &["one", "two"]).number(INTEGER, "id", -7);
        let message = request.message(b"file");
        let (what, groups) = parse(&message).unwrap();
        assert_eq!((what, groups.len(), groups[0].0), (0x16, 2, REQUEST));
        let text = |t: &str| Value::Text(t.into());
        assert_eq!(groups[1], (SUBSCRIPTION, BTreeMap::from([("events".into(), vec![text("one"), text("two")]), ("id".into(), vec![Value::Number(-7)])])));
        assert_eq!(groups[0].1["printer-uri"], [text("ipp://localhost/")]);
        for end in 0..message.len() - 4 {
            assert_eq!(parse(&message[..end]), None);
        }
        assert_eq!(encoded("Büro 1/x"), "B%C3%BCro%201%2Fx");
    }

    #[test]
    fn localized() {
        for tag in [0x35, 0x36] {
            let mut message = vec![0; 8];
            message.extend([PRINTER, tag]);
            message.extend(b"\0\x04name\0\x09\0\x02de\0\x03Rot\x03");
            assert_eq!(parse(&message).unwrap().1[0].1["name"], [Value::Text("Rot".into())]);
        }
    }

    #[test]
    fn http() {
        assert!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 60\r\n\r\nincomplete").is_err());
        assert_eq!(body(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nA: b\r\n\r\nabc").unwrap(), b"abc");
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0a;x\r\n0123456789\r\n0\r\n\r\n").unwrap(), b"abc0123456789");
        assert!(body(b"HTTP/1.1 401 Unauthorized\r\n\r\n").is_err() && body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc").is_err());
    }
}
