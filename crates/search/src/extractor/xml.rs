// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads XML as strictly as possible. What isn't quite right, or needs something from outside of the file, is for KDE's
//! program: other encodings, own entities, names that aren't plain letters. Then all the others have just one meaning.
use super::found::{Found, Stop, kind};
use std::borrow::Cow;

/// Nobody writes deeper documents than this, and whoever goes through a tree needs memory for each step.
const DEEPEST: usize = 256;
const MOST_ATTRIBUTES: usize = 256;
/// A tree needs much more memory than its text.
const MOST_NODES: usize = 1 << 20;
const XML: &str = "http://www.w3.org/XML/1998/namespace";

type Read<T> = Result<T, Stop>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Name<'a> {
    /// As it is written, with a short word for the group that it belongs to
    pub full: &'a str,
    /// The address that the short word stands for
    pub space: &'a str,
    pub local: &'a str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element<'a> {
    pub name: Name<'a>,
    pub attributes: Vec<(Name<'a>, Cow<'a, str>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event<'a> {
    Start(Element<'a>),
    End(Name<'a>),
    Text(Text<'a>),
}

/// Text between two elements, comments or anything else
#[derive(Clone, Debug, PartialEq)]
pub struct Text<'a> {
    pub text: Cow<'a, str>,
    /// Somebody has marked it as text to the last letter.
    is_exact: bool,
}

impl Text<'_> {
    /// Only space between two elements, so it doesn't mean anything
    pub fn is_blank(&self) -> bool { !self.is_exact && self.text.bytes().all(is_space) }

    /// In a tree, all other kinds of spaces are nothing, too.
    fn is_nothing(&self) -> bool { !self.is_exact && self.text.chars().all(char::is_whitespace) }
}

fn is_space(b: u8) -> bool { matches!(b, b' ' | b'\t' | b'\n' | b'\r') }

pub struct Reader<'a> {
    text: &'a str,
    at: usize,
    open: Vec<Name<'a>>,
    /// What the short words stand for, and how deep we were when somebody said so
    spaces: Vec<(usize, &'a str, &'a str)>,
    /// `<a/>` is also its end.
    is_closed: bool,
    is_started: bool,
    has_type: bool,
}

/// All that stands for a letter in a text
fn letter(name: &str) -> Read<char> {
    Ok(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let number = name.strip_prefix('#').ok_or(Stop::Theirs)?;
            let (digits, base) = number.strip_prefix('x').map_or((number, 10), |n| (n, 16));
            if digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Stop::Theirs);
            }
            let letter = u32::from_str_radix(digits, base).ok().and_then(char::from_u32).ok_or(Stop::Theirs)?;
            if is_wrong(letter) { return Err(Stop::Theirs) } else { letter }
        }
    })
}

/// No document can have these.
fn is_wrong(letter: char) -> bool { matches!(letter, '\0'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f' | '\u{fffe}' | '\u{ffff}') }

/// The text that is meant. In the value of an attribute, a new line is a space.
fn plain(text: &str, is_value: bool) -> Read<Cow<'_, str>> {
    if !text.bytes().any(|b| matches!(b, b'&' | b'\r') || is_value && matches!(b, b'\n' | b'\t')) {
        return Ok(text.into());
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = if is_value { text.replace(['\n', '\t'], " ") } else { text };
    let mut parts = text.split('&');
    let mut all = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(';').ok_or(Stop::Theirs)?;
        all.push(letter(name)?);
        all += rest;
    }
    Ok(all.into())
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Read<Self> {
        let text = str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(|_| Stop::Theirs)?;
        if text.chars().any(is_wrong) {
            return Err(Stop::Theirs);
        }
        let mut reader = Self { text, at: 0, open: Vec::new(), spaces: vec![(0, "xml", XML), (0, "", "")], is_closed: false, is_started: false, has_type: false };
        reader.declaration()?;
        Ok(reader)
    }

    fn rest(&self) -> &'a str { &self.text[self.at..] }

    fn take(&mut self, start: &str) -> bool {
        let is_there = self.rest().starts_with(start);
        self.at += if is_there { start.len() } else { 0 };
        is_there
    }

    fn need(&mut self, start: &str) -> Read<()> { if self.take(start) { Ok(()) } else { Err(Stop::Theirs) } }

    fn space(&mut self) -> bool {
        let count = self.rest().bytes().take_while(|b| is_space(*b)).count();
        self.at += count;
        count > 0
    }

    /// Everything up to `end`, which goes, too
    fn until(&mut self, end: &str) -> Read<&'a str> {
        let (text, _) = self.rest().split_once(end).ok_or(Stop::Theirs)?;
        self.at += text.len() + end.len();
        Ok(text)
    }

    fn name(&mut self) -> Read<&'a str> {
        let rest = self.rest();
        let size = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':')).count();
        let is_plain = !rest[size..].starts_with(|c: char| !c.is_ascii()) && rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        self.at += size;
        if is_plain { Ok(&rest[..size]) } else { Err(Stop::Theirs) }
    }

    fn quoted(&mut self) -> Read<&'a str> { if self.take("\"") { self.until("\"") } else { self.need("'").and_then(|()| self.until("'")) } }

    /// ` name="value"`, if that's what comes
    fn setting(&mut self, name: &str) -> Read<Option<&'a str>> {
        let start = self.at;
        if !(self.space() && self.take(name)) {
            self.at = start;
            return Ok(None);
        }
        self.space();
        self.need("=")?;
        self.space();
        self.quoted().map(Some)
    }

    fn declaration(&mut self) -> Read<()> {
        if !self.take("<?xml") {
            return Ok(());
        }
        let is_known = self.setting("version")? == Some("1.0");
        let is_ours = self.setting("encoding")?.is_none_or(|e| e.eq_ignore_ascii_case("utf-8"));
        let is_alone = self.setting("standalone")?.is_none_or(|s| matches!(s, "yes" | "no"));
        self.space();
        if is_known && is_ours && is_alone { self.need("?>") } else { Err(Stop::Theirs) }
    }

    /// `<!DOCTYPE` is gone already.
    fn kind(&mut self) -> Read<()> {
        if self.is_started || std::mem::replace(&mut self.has_type, true) || !self.space() {
            return Err(Stop::Theirs);
        }
        self.name()?;
        if self.space() && !self.rest().starts_with('>') {
            if self.take("PUBLIC") {
                let is_plain = self.space() && self.quoted()?.bytes().all(|b| b.is_ascii_alphanumeric() || b" -'()+,./:=?;!*#@$_%".contains(&b));
                if !is_plain {
                    return Err(Stop::Theirs);
                }
            } else {
                self.need("SYSTEM")?;
            }
            if !self.space() {
                return Err(Stop::Theirs);
            }
            self.quoted()?;
            self.space();
        }
        // More than that could say what the rest of the file means.
        self.need(">")
    }

    /// What a name belongs to. An attribute without a short word belongs to nobody.
    fn whole(&self, full: &'a str, is_attribute: bool) -> Read<Name<'a>> {
        let (prefix, local) = full.split_once(':').unwrap_or(("", full));
        let is_odd = local.is_empty() || local.contains(':') || full.starts_with(':') || !local.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        if is_odd {
            return Err(Stop::Theirs);
        }
        if is_attribute && prefix.is_empty() {
            return Ok(Name { full, space: "", local });
        }
        let space = self.spaces.iter().rev().find(|(_, name, _)| *name == prefix).ok_or(Stop::Theirs)?.2;
        Ok(Name { full, space, local })
    }

    /// `<` is gone already.
    fn start(&mut self) -> Read<Event<'a>> {
        let name = self.name()?;
        let depth = self.open.len() + 1;
        if depth > DEEPEST || self.open.is_empty() && std::mem::replace(&mut self.is_started, true) {
            return Err(Stop::Theirs);
        }
        let mut found = Vec::new();
        loop {
            let has_space = self.space();
            self.is_closed = self.take("/");
            if self.is_closed || self.rest().starts_with('>') {
                self.need(">")?;
                break;
            }
            if !has_space || found.len() == MOST_ATTRIBUTES {
                return Err(Stop::Theirs);
            }
            let name = self.name()?;
            self.space();
            self.need("=")?;
            self.space();
            let value = self.quoted()?;
            if value.contains('<') {
                return Err(Stop::Theirs);
            }
            let short = if name == "xmlns" { Some("") } else { name.strip_prefix("xmlns:") };
            if let Some(short) = short {
                let is_odd = value == XML || value.ends_with("/xmlns/") || value.contains(['&', '\r', '\n', '\t']) || !short.is_empty() && (value.is_empty() || matches!(short, "xml" | "xmlns") || short.contains(':'));
                if is_odd || self.spaces.iter().any(|(d, s, _)| *d == depth && *s == short) {
                    return Err(Stop::Theirs);
                }
                self.spaces.push((depth, short, value));
                continue;
            }
            found.push((name, value));
        }
        let name = self.whole(name, false)?;
        let mut attributes: Vec<(Name, Cow<str>)> = Vec::new();
        for (full, value) in found {
            let name = self.whole(full, true)?;
            if attributes.iter().any(|(n, _)| n.full == full || n.local == name.local && n.space == name.space) {
                return Err(Stop::Theirs);
            }
            attributes.push((name, plain(value, true)?));
        }
        self.open.push(name);
        Ok(Event::Start(Element { name, attributes }))
    }

    fn end(&mut self) -> Read<Event<'a>> {
        let depth = self.open.len();
        self.spaces.retain(|(d, ..)| *d < depth);
        self.open.pop().map(Event::End).ok_or(Stop::Theirs)
    }

    /// The next one, or nothing at the end of the document
    pub fn next(&mut self) -> Read<Option<Event<'a>>> {
        if std::mem::take(&mut self.is_closed) {
            return self.end().map(Some);
        }
        loop {
            if self.open.is_empty() {
                self.space();
            }
            if self.rest().is_empty() {
                return if self.open.is_empty() && self.is_started { Ok(None) } else { Err(Stop::Theirs) };
            }
            if self.take("<!--") {
                if self.until("--").is_err() || !self.take(">") {
                    return Err(Stop::Theirs);
                }
            } else if self.take("<?") {
                let name = self.name()?;
                if name.eq_ignore_ascii_case("xml") || name.contains(':') || !self.space() && !self.rest().starts_with("?>") {
                    return Err(Stop::Theirs);
                }
                self.until("?>")?;
            } else if self.take("<!DOCTYPE") {
                self.kind()?;
            } else if self.open.is_empty() {
                self.need("<")?;
                return self.start().map(Some);
            } else if self.take("<![CDATA[") {
                let text = self.until("]]>")?.replace("\r\n", "\n").replace('\r', "\n");
                return Ok(Some(Event::Text(Text { text: text.into(), is_exact: true })));
            } else if self.take("</") {
                let name = self.name()?;
                self.space();
                self.need(">")?;
                return if self.open.last().is_some_and(|open| open.full == name) { self.end().map(Some) } else { Err(Stop::Theirs) };
            } else if self.take("<") {
                return self.start().map(Some);
            } else {
                let size = self.rest().find('<').ok_or(Stop::Theirs)?;
                let text = &self.rest()[..size];
                if text.contains("]]>") {
                    return Err(Stop::Theirs);
                }
                self.at += size;
                return Ok(Some(Event::Text(Text { text: plain(text, false)?, is_exact: false })));
            }
        }
    }

    /// The next element inside of the one that we are in, or nothing at its end. Text in between is lost.
    pub fn next_element(&mut self) -> Read<Option<Element<'a>>> {
        loop {
            match self.next()? {
                Some(Event::Start(element)) => return Ok(Some(element)),
                Some(Event::Text(_)) => {}
                Some(Event::End(_)) | None => return Ok(None),
            }
        }
    }

    /// All text up to the end of this element. Only some may have others inside.
    pub fn text(&mut self, can_have_more: bool) -> Read<String> {
        let (mut all, mut depth) = (String::new(), 0);
        loop {
            match self.next()?.ok_or(Stop::Theirs)? {
                Event::Text(text) => all += &text.text,
                Event::Start(_) if can_have_more => depth += 1,
                Event::Start(_) => return Err(Stop::Theirs),
                Event::End(_) if depth == 0 => return Ok(all),
                Event::End(_) => depth -= 1,
            }
        }
    }

    /// Whether everything after this is in order, too. KDE's program would find out only sometimes.
    pub fn finish(mut self) -> Read<()> {
        while self.next()?.is_some() {}
        Ok(())
    }
}

/// An element with everything in it. Space between elements is left out.
#[derive(Debug, Default)]
pub struct Tree<'a> {
    pub element: Element<'a>,
    pub inside: Vec<Node<'a>>,
}

#[derive(Debug)]
pub enum Node<'a> {
    Element(Tree<'a>),
    Text(Text<'a>),
}

impl<'a> Tree<'a> {
    pub fn read(bytes: &'a [u8]) -> Read<Self> {
        let mut reader = Reader::new(bytes)?;
        let (mut open, mut count) = (Vec::<Self>::new(), 0);
        loop {
            count += 1;
            match reader.next()?.filter(|_| count < MOST_NODES).ok_or(Stop::Theirs)? {
                Event::Start(element) => open.push(Self { element, inside: Vec::new() }),
                Event::Text(text) if !text.is_nothing() => open.last_mut().ok_or(Stop::Theirs)?.inside.push(Node::Text(text)),
                Event::Text(_) => {}
                Event::End(_) => {
                    let done = open.pop().ok_or(Stop::Theirs)?;
                    match open.last_mut() {
                        Some(above) => above.inside.push(Node::Element(done)),
                        None => return reader.finish().map(|()| done),
                    }
                }
            }
        }
    }

    pub fn name(&self) -> Name<'a> { self.element.name }

    pub fn is(&self, space: &str, local: &str) -> bool { self.name().space == space && self.name().local == local }

    pub fn elements(&self) -> impl DoubleEndedIterator<Item = &Self> { self.inside.iter().filter_map(|n| if let Node::Element(e) = n { Some(e) } else { None }) }

    /// The first element with this name in it
    pub fn first(&self, local: &str) -> Option<&Self> { self.elements().find(|e| e.name().local == local) }

    /// All text, also from inside of others
    pub fn text(&self) -> String {
        let (mut all, mut ahead) = (String::new(), vec![self.inside.iter()]);
        while let Some(next) = ahead.last_mut() {
            match next.next() {
                Some(Node::Text(text)) => all += &text.text,
                Some(Node::Element(e)) => ahead.push(e.inside.iter()),
                None => drop(ahead.pop()),
            }
        }
        all
    }

    pub fn attribute(&self, space: &str, local: &str) -> Option<&str> { self.element.attributes.iter().find(|(n, _)| n.space == space && n.local == local).map(|(_, value)| &**value) }
}

/// Any document that nobody knows more about: each text in it
pub fn read(bytes: &[u8]) -> Read<Found> {
    let mut found = Found::default();
    found.kind(kind::TEXT);
    let mut reader = Reader::new(bytes)?;
    while let Some(event) = reader.next()? {
        if let Event::Text(text) = event {
            found.text(text.text.trim())?;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(text: &str) -> Read<String> {
        let mut reader = Reader::new(text.as_bytes())?;
        let mut all = Vec::new();
        while let Some(event) = reader.next()? {
            all.push(match event {
                Event::Start(e) => format!("<{}|{}{}", e.name.space, e.name.local, e.attributes.iter().map(|(n, v)| format!(" {}|{}={v}", n.space, n.local)).collect::<String>()),
                Event::End(n) => format!("/{}", n.full),
                Event::Text(t) => format!("{:?}{}{}", t.text, if t.is_exact { "!" } else { "" }, if t.is_blank() { "_" } else { "" }),
            });
        }
        Ok(all.join(" "))
    }

    #[test]
    fn events() -> Read<()> {
        assert_eq!(show("<?xml version=\"1.0\" encoding='utf-8' ?>\n<!-- a - b --><!DOCTYPE a PUBLIC \"-//X//Y\" 'http://z'>\n<?p x?><a>caf&#233;s &amp; more&lt;b <b>in</b>  <c/> tail\r\n</a>\n<!---->")?, "<|a \"cafés & more<b \" <|b \"in\" /b \"  \"_ <|c /c \" tail\\n\" /a");
        assert_eq!(show("<a>one<!-- c -->two<![CDATA[th<r&amp;ee ]]>five]] <?pi x?>&#x1F408;</a >")?, "<|a \"one\" \"two\" \"th<r&amp;ee \"! \"five]] \" \"🐈\" /a");
        assert_eq!(show("<x:a xmlns:x='u' xmlns='v' x:b=' 1\n2&#10;' c=\"'\"><d xmlns=''><x:e/></d><d/></x:a>")?, "<u|a u|b= 1 2\n |c=' <|d <u|e /x:e /d <v|d /d /x:a");
        assert_eq!(show("\u{feff}<a xml:lang='de'/>")?, "<|a http://www.w3.org/XML/1998/namespace|lang=de /a");
        Ok(())
    }

    #[test]
    fn whatever_is_odd() {
        for text in [
            "", "text", "<a>", "<a></b>", "<a/><b/>", "<a/>text", "</a>", "<a><b></a></b>", "<a b=1/>", "<a b='1'c='2'/>", "<a b='1' b='2'/>", "<a b='<'/>", "<a b/>", "<x:a/>", "<a x:b='1'/>",
            "<a>&nbsp;</a>", "<a>& </a>", "<a>&#0;</a>", "<a>&#xD800;</a>", "<a>&#-5;</a>", "<a>&#+5;</a>", "<a>&;</a>", "<a>\u{1}</a>", "<a>\u{ffff}</a>", "<a>]]></a>", "<a><!-- -- --></a>", "<a><!-- ---></a>", "<ä/>", "<aä/>", "<a:b:c xmlns:a='u'/>",
            "<!DOCTYPE a [<!ENTITY e 'x'>]><a/>", "<a><!DOCTYPE a></a>", "<!DOCTYPE a><!DOCTYPE a><a/>", "<?xml version='1.1'?><a/>", "<?xml version='1.0' encoding='latin1'?><a/>", " <?xml version='1.0'?><a/>", "<a><![CDATA[x</a>", "<a xmlns:x=''/>",
            "<a xmlns:xml='x'/>", "<a xmlns:x='u' xmlns:y='u' x:b='1' y:b='2'/>", "<a xmlns:x='u'/ >", "<a", "<a b='", "<", "<!", "<?", "<a><", "<1/>", "<-a/>", "<x: xmlns:x='u'/>", "<a xmlns:x='u' xmlns:x='v'/>",
        ] {
            assert_eq!(show(text), Err(Stop::Theirs), "{text}");
        }
        assert!(show(&("<a>".repeat(DEEPEST) + &"</a>".repeat(DEEPEST))).is_ok());
        assert_eq!(show(&("<a>".repeat(DEEPEST + 1) + &"</a>".repeat(DEEPEST + 1))), Err(Stop::Theirs));
        // Nowhere it goes beyond the end, or into the middle of a letter.
        let text = "<?xml version='1.0'?><!DOCTYPE a SYSTEM 'x'><a xmlns:x='ü' x:b='ä&amp;'><!-- é --><![CDATA[ß]]>ö&#233;<b/></a>";
        for end in 0..text.len() {
            assert!(text.get(..end).is_none_or(|t| show(t).is_err()), "{end}");
        }
    }

    #[test]
    fn trees() -> Read<()> {
        let tree = Tree::read(b"<x:a xmlns:x='u'>one<x:b/> <x:c a='1' x:t='2'>  two </x:c>\n<![CDATA[ ]]>&#32;<d>  </d> x<e>\xc2\xa0</e></x:a>")?;
        assert_eq!((tree.text(), tree.is("u", "a"), tree.elements().count()), ("one  two   x".into(), true, 4));
        let c = tree.elements().nth(1).unwrap();
        assert_eq!((c.attribute("", "a"), c.attribute("u", "t"), c.attribute("", "t")), (Some("1"), Some("2"), None));
        assert_eq!(tree.elements().skip(2).map(|d| d.inside.len()).collect::<Vec<_>>(), [0, 0]);
        Ok(())
    }
}
