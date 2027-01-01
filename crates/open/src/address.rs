// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody types to open something: the name of a file, a link, or a link without its beginning. Qt has many rules
//! for this. Here are those for what is usual, and everything else is left to KDE's program: a link that comes out a
//! little different leads somewhere else.
use std::env;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Address {
    /// Its whole path, with the dots that somebody has typed
    File(String),
    Link(Link),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub scheme: String,
    /// As programs get it: what can be read is written plainly.
    pub shown: String,
    /// As it is in lists, all in plain ASCII
    pub encoded: String,
    /// What comes after the computer's name, up to a question mark
    pub path: String,
}

impl Address {
    /// As it is in lists
    pub fn encoded(&self) -> String {
        match self {
            Self::File(path) => format!("file://{}", encoded(path.as_bytes())),
            Self::Link(link) => link.encoded.clone(),
        }
    }

    /// Something whose name tells what it is, or nothing where names say nothing
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::File(path) => Some(path),
            Self::Link(link) => (!link.scheme.starts_with("http") && link.scheme != "mailto").then_some(&*link.path),
        }
    }
}

/// Nothing if only KDE's program knows what is meant
pub fn read(typed: &str) -> Option<Address> {
    // Two slashes are the beginning of another computer's name.
    if typed.is_empty() || typed.starts_with("//") {
        return None;
    } else if Path::new(typed).exists() {
        let folder = env::current_dir().ok()?.into_os_string().into_string().ok()?;
        return Some(Address::File(if typed.starts_with('/') { typed.into() } else { format!("{}/{typed}", folder.trim_end_matches('/')) }));
    } else if typed.starts_with('/') {
        return None;
    }
    // What follows is no computer, but Qt would write it in small letters.
    let is_own = ["thunderlink://", "slack://", "zoommtg://"].iter().any(|s| typed.starts_with(s));
    let typed = &if is_own { typed.replacen('/', "//", 1) } else { typed.into() };
    far(typed)
}

/// The same, but a name alone is that of a computer, and never that of a file
pub fn far(typed: &str) -> Option<Address> {
    match scheme(typed) {
        Some("file") => file(&typed[5..]).filter(|f| Path::new(f).exists()).map(Address::File),
        _ => link(typed).map(Address::Link),
    }
}

/// Only with everything that belongs to a link. The file doesn't have to be there.
pub fn whole(typed: &str) -> Option<Address> {
    match scheme(typed)? {
        "file" => file(&typed[5..]).map(Address::File),
        name => with_scheme(&name.to_ascii_lowercase(), &typed[name.len() + 1..]).map(Address::Link),
    }
}

/// A file or folder that may also not be there yet, with a slash at the end if somebody has typed one. Nothing if Qt takes
/// it for something else.
pub fn place(typed: &str) -> Option<String> {
    let is_there = Path::new(typed).exists();
    let address = match typed {
        _ if is_there => read(typed),
        // Qt leaves out blanks at the ends.
        _ if typed.starts_with('/') => (typed.trim() == typed).then(|| Address::File(typed.into())),
        // A name alone is that of a computer if there is no such file.
        _ => whole(typed),
    };
    let Some(Address::File(path)) = address else { return None };
    let clean = cleaned(&path);
    // Qt takes `..` out of the name before anybody looks. After a link that is another folder.
    let about = |p: &str| fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino()));
    (path == clean || is_there && about(&path) == about(&clean)).then_some(clean)
}

/// The whole path of something that is not there yet, if somebody has typed its name without that. Only for where something
/// goes: anywhere else such a name is that of a computer. With a colon it can be a link, and stays as it is.
pub fn new_place(typed: &str) -> Option<String> {
    if typed.is_empty() || typed.starts_with('/') || typed.contains(':') || Path::new(typed).exists() {
        return None;
    }
    let here = env::current_dir().ok()?.into_os_string().into_string().ok()?;
    place(&format!("{}/{typed}", here.trim_end_matches('/'))).or_else(|| {
        // With dots in it. Only the system knows where `..` leads after a link.
        let plain = typed.trim_end_matches('/');
        let (folder, name) = plain.rsplit_once('/').unwrap_or((".", plain));
        let folder = fs::canonicalize(folder).ok().filter(|_| name != "." && name != "..")?;
        place(&format!("{}/{name}{}", folder.to_str()?.trim_end_matches('/'), &typed[plain.len()..]))
    })
}

/// Without dots and double slashes
fn cleaned(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." { _ = parts.pop() } else { parts.push(part) }
    }
    format!("/{}{}", parts.join("/"), if path.ends_with('/') && !parts.is_empty() { "/" } else { "" })
}

/// What comes before the first colon, if it can be one
fn scheme(typed: &str) -> Option<&str> {
    let (name, _) = typed.split_once(':')?;
    (name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))).then_some(name)
}

/// Only if it is written as Qt would do it
fn file(rest: &str) -> Option<String> {
    let path = rest.strip_prefix("//localhost").or(rest.strip_prefix("//")).unwrap_or(rest);
    let bytes = path.starts_with('/').then(|| decoded(path))??;
    let file = String::from_utf8(bytes).ok()?;
    (!file.starts_with("//") && !file.contains('\0') && encoded(file.as_bytes()) == path).then_some(file)
}

fn link(typed: &str) -> Option<Link> {
    // `h.org:80` could begin with the name of a scheme or of a computer. If it can be a computer, Qt takes that.
    let place = typed.split(['/', '?', '#']).next().unwrap_or_default();
    let number = place.rsplit_once(':').map_or("", |(_, n)| n);
    let is_number = !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit());
    match scheme(typed) {
        Some(name) if !is_number || number.parse::<u64>().map_or(true, |n| n > 65535) => with_scheme(&name.to_ascii_lowercase(), &typed[name.len() + 1..]),
        None if typed.contains(':') && !is_number => None,
        _ if typed.to_ascii_lowercase().starts_with("ftp.") => None,
        _ => with_scheme("http", &format!("//{typed}")),
    }
}

fn with_scheme(scheme: &str, rest: &str) -> Option<Link> {
    let is_web = scheme.starts_with("http");
    // Qt changes these in its own way.
    if matches!(scheme, "ftp" | "file") || rest.is_empty() || is_web && !rest.starts_with("//") {
        return None;
    }
    let (place, tail) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let place = if end == 0 { None } else { Some(computer(&after[..end])?) };
            // Without a computer there has to be something else.
            if place.is_none() && (is_web || !after.starts_with('/')) {
                return None;
            }
            (format!("//{}", place.unwrap_or_default()), &after[end..])
        }
        None => (String::new(), rest),
    };
    let (shown, encoded) = written(tail)?;
    let path = String::from_utf8(decoded(tail.split(['?', '#']).next()?)?).ok()?;
    Some(Link { scheme: scheme.into(), shown: format!("{scheme}:{place}{shown}"), encoded: format!("{scheme}:{place}{encoded}"), path })
}

/// The name of a computer, maybe with a number after it. Names in other alphabets have rules of their own.
fn computer(text: &str) -> Option<String> {
    let (name, port) = text.split_once(':').map_or((text, None), |(n, p)| (n, Some(p)));
    let is_port = |p: &str| !p.is_empty() && !p.starts_with('0') && p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok();
    let is_part = |p: &str| !p.is_empty() && p.len() < 64 && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    let name = name.to_ascii_lowercase();
    let parts: Vec<_> = name.split('.').collect();
    // Qt also reads `1`, `0x7f.1` and the like as the numbers of a computer.
    let is_byte = |p: &&str| p.parse::<u8>().is_ok_and(|n| n.to_string() == **p);
    let is_fine = if name.starts_with(|c: char| c.is_ascii_digit()) && parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_hexdigit() || c == b'x')) { parts.len() == 4 && parts.iter().all(is_byte) } else { true };
    (is_fine && name.len() < 254 && parts.iter().all(|p| is_part(p) && !p.starts_with("xn--")) && port.is_none_or(is_port)).then(|| text.to_ascii_lowercase())
}

/// What stands for itself everywhere in a link
pub const fn is_plain(c: u8) -> bool { c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') }

fn put(out: &mut String, byte: u8) { *out += &format!("%{byte:02X}"); }

/// The bytes that are meant, unless a `%` stands for nothing
pub fn decoded(text: &str) -> Option<Vec<u8>> {
    let mut rest = text.as_bytes();
    let mut out = Vec::new();
    while let [first, after @ ..] = rest {
        rest = after;
        out.push(if *first == b'%' {
            let digits = after.get(..2).filter(|d| d.iter().all(u8::is_ascii_hexdigit))?;
            rest = &after[2..];
            u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()?
        } else {
            *first
        });
    }
    Some(out)
}

/// The path of a file in a link
pub fn encoded(path: &[u8]) -> String {
    let mut out = String::new();
    for &c in path {
        if is_plain(c) || b"/!$&'()*+,;=:@".contains(&c) { out.push(c.into()) } else { put(&mut out, c) }
    }
    out
}

/// The path of a file in a link that people can read
pub fn shown(path: &[u8]) -> String {
    let link = encoded(path);
    written(&link).map_or(link, |(shown, _)| shown)
}

/// Everything after the computer's name, for programs and for lists. What has a meaning in a link stays as it was typed.
fn written(text: &str) -> Option<(String, String)> {
    let (mut shown, mut listed) = (String::new(), String::new());
    let (mut at, mut in_fragment) = (0, false);
    while let Some(c) = text[at..].chars().next() {
        let mut end = at + c.len_utf8();
        // One letter can be several of these.
        let mut bytes = Vec::new();
        while text[at..].starts_with('%') {
            bytes.push(decoded(text.get(at..at + 3)?)?[0]);
            at += 3;
            end = at;
            if bytes[0] < 0x80 || str::from_utf8(&bytes).is_ok() || !text[at..].starts_with('%') {
                break;
            }
        }
        match bytes[..] {
            [] if c.is_control() || !c.is_ascii() && is_odd(c) => return None,
            [] if c == ' ' => (shown.push(c), put(&mut listed, b' ')).0,
            [] if c == '#' && in_fragment => (shown.push(c), put(&mut listed, b'#')).0,
            [] if !c.is_ascii() => (shown.push(c), c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| put(&mut listed, b))).0,
            [] => {
                let both = [&mut shown, &mut listed];
                if b"\"<>\\^`{|}".contains(&(c as u8)) { both.into_iter().for_each(|t| put(t, c as u8)) } else { both.into_iter().for_each(|t| t.push(c)) }
                in_fragment |= c == '#';
            }
            [b' '] => (shown.push(' '), put(&mut listed, b' ')).0,
            [byte] if byte < 0x80 => [&mut shown, &mut listed].into_iter().for_each(|t| if is_plain(byte) { t.push(byte.into()) } else { put(t, byte) }),
            _ => {
                let letters = str::from_utf8(&bytes).ok().filter(|t| !t.chars().any(is_odd))?;
                shown += letters;
                bytes.iter().for_each(|b| put(&mut listed, *b));
            }
        }
        at = end;
    }
    Some((shown, listed))
}

/// Letters that nobody can see, or that will never be any
fn is_odd(c: char) -> bool { c.is_control() || c as u32 & 0xfffe == 0xfffe || ('\u{fdd0}'..='\u{fdef}').contains(&c) }

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(typed: &str) -> Option<String> { link(typed).map(|l| l.shown) }

    #[test]
    fn links() {
        for (typed, wanted) in [
            ("HTTP://H.Org/A", "http://h.org/A"),
            ("www.h.org", "http://www.h.org"),
            ("nofile.txt", "http://nofile.txt"),
            ("h.org:8080/x", "http://h.org:8080/x"),
            ("tel:12345", "http://tel:12345"),
            ("tel:123456789", "tel:123456789"),
            ("tel:+49123", "tel:+49123"),
            ("mailto:A@B.org?subject=a%20b&body=c%0ad%26", "mailto:A@B.org?subject=a b&body=c%0Ad%26"),
            ("http://127.0.0.1:80/?a#b#c", "http://127.0.0.1:80/?a#b#c"),
            ("http://h.org/%C3%BC\u{fc}<%7e", "http://h.org/\u{fc}\u{fc}%3C~"),
            ("foo:///a", "foo:///a"),
            ("foo://Bar", "foo://bar"),
        ] {
            assert_eq!(shown(typed).as_deref(), Some(wanted), "{typed}");
        }
    }

    #[test]
    fn left_to_kde() {
        for typed in [
            "ftp.h.org", "ftp://h.org", "http://h.org:0/", "http://h.org:99999/", "http://127.1/", "http://1/", "http://0x10/", "http://-a.org/", "http://a..b/", "http://xn--tda.de/", "http://\u{fc}.de/",
            "http://user@h.org/", "http://[::1]/", "http://h.org/%", "http://h.org/%zz", "http://h.org/%ff", "http://h.org/%EF%BF%BF", "http://h.org/a\nb", " http://h.org", "http:h.org", "http://", "foo:", "foo://", "a_b:c", "tel:0123",
        ] {
            assert_eq!(shown(typed), None, "{typed}");
        }
    }

    #[test]
    fn places() {
        for (path, wanted) in [("/", "/"), ("/..", "/"), ("/a/./b//c/", "/a/b/c/"), ("/a/../b", "/b"), ("/a/b/../", "/a/"), ("/a/..b/...", "/a/..b/...")] {
            assert_eq!(cleaned(path), wanted, "{path}");
        }
        let folder = std::env::temp_dir().join(format!("saphirre-place-{}", std::process::id()));
        let at = |name: &str| format!("{}/{name}", folder.display());
        fs::create_dir_all(folder.join("other/deep")).unwrap();
        std::os::unix::fs::symlink("other/deep", folder.join("link")).unwrap();
        for (typed, wanted) in [("other/", Some("other/")), ("other/../other", Some("other")), ("new", Some("new")), ("link", Some("link")), ("new/../new", None), ("link/..", None), ("link/.", None), ("new ", None)] {
            assert_eq!(place(&at(typed)), wanted.map(at), "{typed}");
        }
        assert_eq!(place(&format!("file://{}", at("new%20one"))), Some(at("new one")));
        assert!(["", "nofile.txt", "http://h.org/a", "trash:/a", "//h/a", "file:a"].iter().all(|t| place(t).is_none()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn new_places() {
        // Tests start in the folder of their crate.
        let here = env!("CARGO_MANIFEST_DIR");
        let above = Path::new(here).parent().unwrap().display();
        for (typed, wanted) in [("new", "new"), ("new.org", "new.org"), ("new one/", "new one/"), ("./new", "new"), ("src/new", "src/new"), ("src/../new", "new"), ("no/new", "no/new")] {
            assert_eq!(new_place(typed), Some(format!("{here}/{wanted}")), "{typed}");
        }
        assert_eq!(new_place("../new"), Some(format!("{above}/new")));
        assert!(["", "src", "/new", "new:80/a", "http://h.org/a", "file:new", "trash:/", "no/..", "no/../new", "new "].iter().all(|t| new_place(t).is_none()));
    }

    #[test]
    fn files() {
        assert_eq!(file("///a/sp%20ace%25.txt").as_deref(), Some("/a/sp ace%.txt"));
        assert_eq!((file("/a").as_deref(), file("//localhost/a").as_deref()), (Some("/a"), Some("/a")));
        for odd in ["a", "//host/a", "///a?b", "///a#b", "///a b", "///%61", "///a%2Fb", "///a%00", "////a", "///a%", "///%ff"] {
            assert_eq!(file(odd), None, "{odd}");
        }
        assert_eq!(Address::File("/a b/[\u{fc}]#?\n&'".into()).encoded(), "file:///a%20b/%5B%C3%BC%5D%23%3F%0A&'");
        assert_eq!(super::shown("/a b/[\u{fc}]#?\n&'%".as_bytes()), "/a b/%5B\u{fc}%5D%23%3F%0A&'%25");
        assert_eq!(link("http://h.org/a b#c#\u{fc}").unwrap().encoded, "http://h.org/a%20b#c%23%C3%BC");
    }
}
