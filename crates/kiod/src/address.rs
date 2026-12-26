// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of an address, as programs with Qt send it
use std::fmt::Write;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Address {
    pub scheme: String,
    pub user: String,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let Some((first, more)) = rest.split_first() {
        let byte = more.first_chunk::<2>().filter(|_| *first == b'%').and_then(|h| u8::from_str_radix(str::from_utf8(h).ok()?, 16).ok());
        out.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &more[2..] } else { more };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Qt writes and reads it like this: only what could mean something else in an address
fn encoded(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if !c.is_ascii() || c.is_ascii_alphanumeric() || " -._~!$&'()*+,;=".contains(c) { out.push(c) } else { _ = write!(out, "%{:02X}", u32::from(c)) }
        out
    })
}

/// What comes before the user, the user with the password, and everything from the server on
fn split(text: &str) -> Option<(&str, Option<&str>, &str)> {
    let start = text.find("://")? + 3;
    let end = text[start..].find(['/', '?', '#']).map_or(text.len(), |i| start + i);
    Some(match text[start..end].rfind('@') {
        Some(at) => (&text[..start], Some(&text[start..start + at]), &text[start + at + 1..]),
        None => (&text[..start], None, &text[start..]),
    })
}

impl Address {
    pub fn new(text: &str) -> Option<Self> {
        let (scheme, rest) = text.split_once(':')?;
        if !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
            return None;
        }
        let scheme = scheme.to_ascii_lowercase();
        let path = |text: &str| decoded(text.split(['?', '#']).next().unwrap_or_default());
        let Some((_, user, server)) = split(text).filter(|_| rest.starts_with("//")) else { return Some(Self { scheme, path: path(rest), ..Self::default() }) };
        let end = server.find(['/', '?', '#']).unwrap_or(server.len());
        let (place, rest) = server.split_at(end);
        let (host, port) = match place.rsplit_once(':') {
            Some((host, port)) if !port.contains(']') => (host, if port.is_empty() { None } else { Some(port.parse().ok()?) }),
            _ => (place, None),
        };
        let user = decoded(user.unwrap_or_default().split(':').next().unwrap_or_default());
        Some(Self { scheme, user, host: decoded(host.trim_matches(['[', ']'])).to_lowercase(), port, path: path(rest) })
    }

    /// Under what KDE's programs keep passwords in the wallet. They write -1 if there is no port.
    pub fn key(&self) -> String {
        let user = if self.user.is_empty() { String::new() } else { format!("{}@", self.user) };
        let port = match self.port {
            Some(0) => String::new(),
            Some(port) => format!(":{port}"),
            None => ":-1".into(),
        };
        format!("{}-{user}{}{port}", self.scheme, self.host)
    }

    /// KDE's looks for the first slash, so that's all of a path that counts.
    pub fn folder(&self) -> &str { self.path.find('/').map_or("", |i| &self.path[..=i]) }
}

/// The same address for somebody else
pub fn with_user(text: &str, user: &str) -> String {
    split(text).map_or_else(|| text.into(), |(start, old, rest)| {
        let password = old.and_then(|o| o.split_once(':')).map(|(_, p)| format!(":{p}")).unwrap_or_default();
        format!("{start}{}{password}@{rest}", encoded(user))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts() {
        let one = Address::new("smb://WORK%3BAnna%40home:pw@Server.lan:445/share/a%20b?x#y").unwrap();
        assert_eq!((&*one.scheme, &*one.user, &*one.host, one.port, &*one.path), ("smb", "WORK;Anna@home", "server.lan", Some(445), "/share/a b"));
        assert_eq!((one.key(), one.folder()), ("smb-WORK;Anna@home@server.lan:445".into(), "/"));
        assert_eq!(Address::new("ftp://[::1]").unwrap().key(), "ftp-::1:-1");
        assert_eq!(Address::new("ftp://[::1]:21/a").unwrap().key(), "ftp-::1:21");
        assert_eq!(Address::new("sftp://host").unwrap().folder(), "");
        assert_eq!(Address::new("fish:/a/b").unwrap().key(), "fish-:-1");
        assert_eq!(["", "a", "1a://b", "ftp://a:port/"].map(Address::new), [const { None }; 4]);
    }

    #[test]
    fn somebody_else() {
        assert_eq!(with_user("ftp://a@host/x@y", "b c@d"), "ftp://b c%40d@host/x@y");
        assert_eq!(with_user("ftp://a:p@host:1", "ü"), "ftp://ü:p@host:1");
        assert_eq!(with_user("ftp://host", "a"), "ftp://a@host");
    }
}
