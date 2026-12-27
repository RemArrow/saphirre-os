// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Addresses of files, as Qt's QUrl reads and writes them for people
use saphirre_kde::qt;

/// Nothing if it isn't the address of a file. On another computer, it begins with two slashes and its name.
pub fn path(url: &str) -> Option<String> {
    let rest = url.get(..5).filter(|s| s.eq_ignore_ascii_case("file:")).map(|_| &url[5..])?;
    // What a page would be asked, and the place in it
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (host, path) = rest.strip_prefix("//").map_or(("", rest), |r| r.split_at(r.find('/').unwrap_or(r.len())));
    let path = decoded(path);
    Some(if host.is_empty() { path } else { format!("//{}{path}", host.to_lowercase()) })
}

/// The other way round. A path that doesn't begin with a slash stays recognisable.
pub fn url(path: &str) -> String {
    let start = if path.starts_with('/') && !path.starts_with("//") { "file://" } else { "file:" };
    let mut out = start.to_owned();
    for c in path.chars() {
        match c {
            '\0'..' ' | '\x7f' | '%' | '#' | '?' | '"' | '<' | '>' | '[' | ']' | '\\' | '^' | '`' | '{' | '|' | '}' => out += &format!("%{:02X}", u32::from(c)),
            _ => out.push(c),
        }
    }
    out
}

fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let Some((&first, later)) = rest.split_first() {
        let digit = |at: usize| later.get(at).and_then(|b| char::from(*b).to_digit(16));
        if let (b'%', Some(high), Some(low)) = (first, digit(0), digit(1)) {
            out.push((high * 16 + low) as u8);
            rest = &later[2..];
        } else {
            out.push(first);
            rest = later;
        }
    }
    qt::text(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for (address, there, back) in [
            ("file:///a%20b%25%C3%A4?x#y", "/a b%ä", "file:///a b%25ä"),
            ("FILE:/a/%5B%zz", "/a/[%zz", "file:///a/%5B%25zz"),
            ("file://Host/a", "//host/a", "file://host/a"),
            ("file:a", "a", "file:a"),
        ] {
            assert_eq!((path(address).as_deref(), &*url(there)), (Some(there), back));
        }
        assert_eq!((path("file:"), path("http://a/b"), path("fil")), (Some(String::new()), None, None));
    }
}
