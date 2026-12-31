// SPDX-FileCopyrightText: 2008 Dmitry Suzdalev <dimsuz@gmail.com>
// SPDX-FileCopyrightText: 2017 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2018-2019 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later AND GPL-3.0-or-later

//! The text of a notification may have a few tags in it. Everything else is taken out before anybody gets to see it. The
//! rules are KDE's, and what comes out stays the same if KDE's programs clean it once more. As with KDE's, everything
//! after the first mistake is lost, because nobody can say what it was meant to be.
use std::fmt::Write;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::{ffi::OsString, fs};

const ALLOWED: [&str; 10] = ["b", "i", "u", "img", "a", "html", "br", "table", "tr", "td"];
/// No name of a tag or an attribute is longer.
const LONGEST: usize = 4096;
/// Pictures that programs name in the text
const LARGEST: u64 = 40 << 20;
const BREAK: &str = "<br/>";

/// One space for all white space in a row, and none at the ends
pub fn simple(text: &str) -> String { text.split_whitespace().collect::<Vec<_>>().join(" ") }

/// Writes these letters another way if the one next to them says that they are no tag.
fn escaped(text: &str) -> String {
    let is_part = |c: char| c.is_ascii_alphabetic() || matches!(c, '/' | ',');
    let mut out = String::with_capacity(text.len() + 16);
    let mut letters = text.char_indices().peekable();
    while let Some((at, c)) = letters.next() {
        match c {
            // What is known, and numbers of letters
            '&' if !["&apos;", "&quot;", "&gt;", "&lt;", "&amp;", "&#"].iter().any(|known| text[at..].starts_with(known)) => out.push_str("&amp;"),
            '<' => match letters.next_if(|(_, next)| !is_part(*next)) {
                Some((at, next)) => {
                    out.push_str("&lt;");
                    // It has been looked at with this one, but it can begin something else.
                    out.push_str(if next == '&' && !["&apos;", "&quot;", "&gt;", "&lt;", "&amp;", "&#"].iter().any(|known| text[at..].starts_with(known)) { "&amp;" } else { &text[at..at + next.len_utf8()] });
                }
                None => out.push('<'),
            },
            _ => out.push(c),
        }
    }
    let text = std::mem::take(&mut out);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        out.push(c);
        if !is_part(c) && !matches!(c, '"' | '\'') && letters.next_if_eq(&'>').is_some() {
            out.push_str("&gt;");
        }
    }
    out
}

/// Several line breaks count as one, and white space after them doesn't count.
fn join_breaks(text: &str) -> String {
    let mut parts = text.split(BREAK);
    let mut out = String::from(parts.next().unwrap_or_default());
    let mut is_after = false;
    for part in parts {
        if !is_after {
            out.push_str(BREAK);
        }
        let part = part.trim_start_matches(' ');
        out.push_str(part);
        is_after = part.is_empty();
    }
    out
}

/// `<br> </br>` and `<br>` are what `<br/>` is.
fn with_breaks(text: &str) -> String {
    let mut parts = text.split("<br>");
    let mut out = String::from(parts.next().unwrap_or_default());
    for part in parts {
        out.push_str(BREAK);
        out.push_str(part.trim_start_matches(' ').strip_prefix("</br>").unwrap_or(part));
    }
    out
}

/// The file that a link means, if it is one
pub fn local(url: &str) -> Option<PathBuf> {
    let (scheme, rest) = url.split_once(':')?;
    let rest = rest.split(['?', '#']).next().filter(|_| scheme.eq_ignore_ascii_case("file"))?;
    let path = rest.strip_prefix("//").unwrap_or(rest);
    let (mut out, mut bytes) = (Vec::with_capacity(path.len()), path.as_bytes().iter());
    while let Some(&byte) = bytes.next() {
        let two = bytes.as_slice().get(..2).filter(|t| byte == b'%' && t.iter().all(u8::is_ascii_hexdigit)).and_then(|t| u8::from_str_radix(str::from_utf8(t).ok()?, 16).ok());
        out.push(two.unwrap_or(byte));
        if two.is_some() {
            bytes.nth(1);
        }
    }
    Some(PathBuf::from(OsString::from_vec(out))).filter(|p| p.is_absolute())
}

fn is_picture(url: &str) -> bool { local(url).and_then(|f| fs::metadata(f).ok()).is_some_and(|m| m.is_file() && (1..=LARGEST).contains(&m.len())) }

/// What a program wrote, letter by letter. Nothing means that it's a mistake.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn take(&mut self, what: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(what)?;
        Some(())
    }

    fn until(&mut self, ends: impl Fn(char) -> bool) -> &'a str {
        let (one, rest) = self.0.split_at(self.0.find(ends).unwrap_or(self.0.len()));
        self.0 = rest;
        one
    }

    fn space(&mut self) -> bool { !self.until(|c| c != ' ').is_empty() }

    /// The names of KDE's rules have no `:` in them. Only a text that says itself what is before one could use it.
    fn name(&mut self) -> Option<&'a str> {
        let name = self.until(|c| " &#'\"<>[]=%/;()|+*?,:".contains(c));
        let is_name = name.len() <= LONGEST && name.starts_with(|c: char| c.is_alphabetic() || c == '_') && !name.contains(is_wrong);
        (is_name && !self.0.starts_with(':')).then_some(name)
    }

    /// A letter that is written as a number or a name. White space means nothing here, except what keeps words together.
    fn letter(&mut self, to: &mut String) -> Option<()> {
        self.take("&")?;
        let name = self.until(|c| c == ';' || c == '<');
        self.take(";")?;
        let c = match name {
            "apos" => '\'',
            "quot" => '"',
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            _ => {
                let number = name.strip_prefix('#')?;
                let (digits, base) = number.strip_prefix('x').map_or((number, 10), |hex| (hex, 16));
                let c = Some(digits).filter(|d| d.chars().all(|c| c.is_digit(base))).and_then(|d| char::from_u32(u32::from_str_radix(d, base).ok()?))?;
                Some(c).filter(|c| matches!(c, '\t' | '\n' | '\r') || !is_wrong(*c))?
            }
        };
        match c {
            ' ' | '\t' | '\n' | '\r' => to.push(' '),
            _ if c.is_whitespace() => _ = write!(to, "&#{};", u32::from(c)),
            _ => push(to, c),
        }
        Some(())
    }

    /// In quotes, ready to be written
    fn value(&mut self) -> Option<String> {
        let quote = self.0.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        self.0 = &self.0[1..];
        let mut out = String::new();
        loop {
            self.until(|c| c == quote || c == '&' || c == '<').chars().try_for_each(|c| (!is_wrong(c)).then(|| push(&mut out, c)))?;
            if self.0.starts_with('&') {
                self.letter(&mut out)?;
            } else {
                self.0 = self.0.strip_prefix(quote)?;
                return Some(out);
            }
        }
    }
}

/// Not allowed in any text, not even as a number
fn is_wrong(c: char) -> bool { c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') }

fn push(to: &mut String, c: char) {
    match c {
        '<' => to.push_str("&lt;"),
        '>' => to.push_str("&gt;"),
        '&' => to.push_str("&amp;"),
        '"' => to.push_str("&quot;"),
        _ => to.push(c),
    }
}

/// The same as it is in quotes, without what `push` did
fn plain(text: &str) -> String { text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&") }

/// Tags that are open, and what comes out
#[derive(Default)]
struct Writer<'a> {
    open: Vec<(&'a str, bool)>,
    out: String,
    /// Where the last tag began, as long as there is nothing in it
    is_empty: bool,
}

impl<'a> Writer<'a> {
    fn begin(&mut self, name: &'a str, attributes: &[(&str, String)]) {
        let is_allowed = ALLOWED.contains(&name);
        self.open.push((name, is_allowed));
        if !is_allowed {
            return;
        }
        self.fill();
        let value = |key: &str| attributes.iter().find(|(k, _)| *k == key).map(|(_, v)| &**v);
        let _ = write!(self.out, "<{name}");
        if name == "img" {
            if let Some(from) = value("src").filter(|from| is_picture(&plain(from))) {
                let _ = write!(self.out, " src=\"{from}\"");
            }
            let _ = write!(self.out, " alt=\"{}\"", value("alt").unwrap_or_default());
        } else if name == "a" {
            let _ = write!(self.out, " href=\"{}\"", value("href").unwrap_or_default());
        }
        self.is_empty = true;
    }

    /// Something comes into the last tag.
    fn fill(&mut self) {
        if std::mem::take(&mut self.is_empty) {
            self.out.push('>');
        }
    }

    fn end(&mut self) -> Option<&'a str> {
        let (name, is_allowed) = self.open.pop()?;
        if is_allowed && std::mem::take(&mut self.is_empty) {
            self.out.push_str("/>");
        } else if is_allowed {
            let _ = write!(self.out, "</{name}>");
        }
        Some(name)
    }
}

fn tag<'a>(from: &mut Reader<'a>, to: &mut Writer<'a>) -> Option<()> {
    from.take("<")?;
    if from.take("/").is_some() {
        let name = from.name()?;
        from.space();
        from.take(">")?;
        // The end of the text belongs to nobody.
        to.open.last().filter(|(open, _)| *open == name)?;
        to.end();
        return Some(());
    }
    let name = from.name()?;
    let mut attributes: Vec<(&str, String)> = Vec::new();
    while from.space() && !from.0.starts_with(['>', '/']) {
        let key = from.name()?;
        from.space();
        from.take("=")?;
        from.space();
        let value = from.value()?;
        if attributes.iter().any(|(k, _)| *k == key) {
            return None;
        }
        attributes.push((key, value));
    }
    let is_over = from.take("/").is_some();
    from.take(">")?;
    to.begin(name, &attributes);
    if is_over {
        to.end();
    }
    Some(())
}

/// Text between tags. With a mistake in it, nothing of it counts.
fn words<'a>(from: &mut Reader<'a>, to: &mut Writer<'a>) -> Option<()> {
    let mut all = String::new();
    while !from.0.is_empty() && !from.0.starts_with('<') {
        if from.0.starts_with('&') {
            from.letter(&mut all)?;
            continue;
        }
        for c in from.until(|c| c == '&' || c == '<').chars() {
            if is_wrong(c) || c == '>' && all.ends_with("]]") {
                return None;
            }
            push(&mut all, c);
        }
    }
    to.fill();
    to.out.push_str(&all);
    Some(())
}

/// The text without everything that isn't allowed. Takes a time that only grows with its length.
pub fn clean(text: &str) -> String {
    let text = escaped(&join_breaks(&with_breaks(&simple(&text.trim().replace('\n', BREAK)))));
    let (mut from, mut to) = (Reader(&text), Writer::default());
    while !from.0.is_empty() {
        let done = if from.0.starts_with('<') { tag(&mut from, &mut to) } else { words(&mut from, &mut to) };
        if done.is_none() {
            break;
        }
    }
    while to.end().is_some() {}
    // Where a tag has gone, things can stand next to each other that didn't before.
    join_breaks(&simple(&to.out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_tags_stay() {
        let picture = std::env::temp_dir().join(format!("picture {}.png", std::process::id()));
        fs::write(&picture, "x").unwrap();
        let url = format!("file://{}", picture.display()).replace(' ', "%20");
        // KDE's own examples
        for (before, after) in [
            ("I am a notification", "I am a notification"),
            ("      I am a   notification  ", "I am a notification"),
            ("I am <i><b>the</b></i> notification", "I am <i><b>the</b></i> notification"),
            ("I am <blink>the</blink> notification", "I am the notification"),
            ("I am <b style=\"font-weight:20\">the</b> notification", "I am <b>the</b> notification"),
            ("I am\n\nthe\n\n\nnotification", "I am<br/>the<br/>notification"),
            ("I am<br/> <br/> the<br/> <br/> <br/> notification", "I am<br/>the<br/>notification"),
            ("I am<br/>the<br />notification", "I am<br/>the<br/>notification"),
            ("Newline printer goes<br> </br><br>\nbr<br/>  <br><br>br<br><br></br>br", "Newline printer goes<br/>br<br/>br<br/>br"),
            ("me&you", "me&amp;you"),
            ("foo &amp; &lt;bar&gt;", "foo &amp; &lt;bar&gt;"),
            ("&apos;foo&apos;", "'foo'"),
            (&format!("This is <img src=\"{url}\" alt=\"cheese\"/> and more text"), &format!("This is <img src=\"{url}\" alt=\"cheese\"/> and more text")),
            (&format!("This is <img src=\"{url}\" alt=\"cheese\"> and more text"), &format!("This is <img src=\"{url}\" alt=\"cheese\"> and more text</img>")),
            ("This is <img src=\"http://foo.com/boo.png\" alt=\"cheese\" /> and more text", "This is <img alt=\"cheese\"/> and more text"),
            ("This is <img src=\"http://foo.com/boo.png>\" alt=\"cheese\">  and more text", "This is <img alt=\"cheese\"> and more text</img>"),
            ("This is <<img src=\"http://foo.com/boo.png>\"  and more text", "This is &lt;"),
            ("This is <img src=\"http://foo.com/boo.png\"  and more text", "This is"),
            ("This is < img src=\"http://foo.com/boo.png\" alt=\"cheese\" /> and more text", "This is &lt; img src=&quot;http://foo.com/boo.png&quot; alt=&quot;cheese&quot; /&gt; and more text"),
            ("This is a link <a href=\"http://foo.com/boo\"/> and more text", "This is a link <a href=\"http://foo.com/boo\"/> and more text"),
            ("This is a link <a href='http://foo.com/boo'>kde</a> and more text", "This is a link <a href=\"http://foo.com/boo\">kde</a> and more text"),
            ("i <3 KDE", "i &lt;3 KDE"),
            ("<a href=\"http://foo.com/boo\">kde</a> <3>", "<a href=\"http://foo.com/boo\">kde</a> &lt;3&gt;"),
        ] {
            assert_eq!(clean(before), after);
            assert_eq!(clean(after), after);
        }
        fs::remove_file(picture).unwrap();
        assert!(["", " \n ", "<script></script>", "<b", "</b>x"].iter().all(|t| ["", "<br/>"].contains(&&*clean(t))));
    }

    #[test]
    fn broken_and_huge() {
        let start = std::time::Instant::now();
        let many = "<b>".repeat(20_000);
        assert_eq!(clean(&many), format!("{}<b/>{}", "<b>".repeat(19_999), "</b>".repeat(19_999)));
        for text in ["<".repeat(100_000), "&".repeat(100_000), "\n ".repeat(100_000), format!("<a {}>", "a='' ".repeat(3000)), "<br>".repeat(100_000), "&#".repeat(100_000)] {
            clean(&text);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        assert_eq!(clean("a&#160;&#x41;b&#10;c"), "a&#160;Ab c");
        for wrong in ["a&#0;b", "a&#xD800;b", "a&#99999999999;b", "a&#;b", "a\u{1}b"] {
            assert_eq!(clean(wrong), "", "{wrong}");
        }
        for wrong in ["a<b c='1' c='2'>b", "a<x:b>b"] {
            assert_eq!(clean(wrong), "a", "{wrong}");
        }
    }

    #[test]
    fn files_and_links() {
        let is = |url: &str, path: Option<&str>| assert_eq!(local(url).as_deref(), path.map(std::path::Path::new), "{url}");
        is("file:///a%20b/%zz%4", Some("/a b/%zz%4"));
        is("FILE:/a?b#c", Some("/a"));
        is("file://host/a", None);
        is("http:///a", None);
        is("/a", None);
        is("file:///%C3%A9", Some("/é"));
    }
}
