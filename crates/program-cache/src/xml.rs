// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A file in XML as a tree, as Qt's `QDomDocument` makes it. If there is a mistake in it, what comes before that counts:
//! KDE's goes on with this part of a menu.
use std::collections::HashSet;

pub type Node = usize;
/// What stands beside the name of an element
type Marks = Vec<(String, String)>;

/// The whole of a document, above its first element
pub const TOP: Node = 0;
/// Menus inside menus. More would be a joke, and each one needs room while it is worked on.
const DEEPEST: usize = 200;
/// No name is longer with Qt.
const MOST: usize = 4096;
/// Qt reads this much of a file at once.
const PIECE: usize = 8192;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Element(String, Marks),
    Text(String),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Good,
    Broken,
    /// Nobody writes menus with rules of their own in them, or with other letters. Only Qt reads those.
    Foreign,
}

struct Place {
    what: What,
    up: Option<Node>,
    before: Option<Node>,
    after: Option<Node>,
    first: Option<Node>,
    last: Option<Node>,
}

pub struct Tree(Vec<Place>);

impl Default for Tree {
    fn default() -> Self {
        let mut tree = Self(Vec::new());
        tree.make(What::Other);
        tree
    }
}

impl Tree {
    pub fn make(&mut self, what: What) -> Node {
        self.0.push(Place { what, up: None, before: None, after: None, first: None, last: None });
        self.0.len() - 1
    }

    pub fn first(&self, node: Node) -> Option<Node> { self.0[node].first }

    pub fn after(&self, node: Node) -> Option<Node> { self.0[node].after }

    pub fn all(&self, node: Node) -> impl Iterator<Item = Node> { std::iter::successors(self.first(node), |n| self.after(*n)) }

    /// Only the elements
    pub fn elements(&self, node: Node) -> impl Iterator<Item = Node> { self.all(node).filter(|n| !self.name(*n).is_empty()) }

    pub fn what(&self, node: Node) -> &What { &self.0[node].what }

    /// Nothing if it isn't an element
    pub fn name(&self, node: Node) -> &str { if let What::Element(name, _) = self.what(node) { name } else { "" } }

    pub fn has(&self, node: Node, key: &str) -> Option<&str> { if let What::Element(_, all) = self.what(node) { all.iter().find(|(k, _)| k == key).map(|(_, v)| &**v) } else { None } }

    pub fn attribute(&self, node: Node, key: &str) -> &str { self.has(node, key).unwrap_or_default() }

    pub fn set(&mut self, node: Node, key: &str, value: &str) {
        if let What::Element(_, all) = &mut self.0[node].what {
            all.retain(|(k, _)| k != key);
            all.push((key.into(), value.into()));
        }
    }

    pub fn text(&self, node: Node) -> String {
        let mut out = String::new();
        for n in self.all(node) {
            match self.what(n) {
                What::Text(text) => out += text,
                What::Element(..) => out += &self.text(n),
                What::Other => {}
            }
        }
        out
    }

    /// With everything in it. Whatever isn't in the tree any more stays away.
    pub fn below(&self, node: Node) -> Vec<Node> {
        let mut all = Vec::new();
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            for n in self.all(node) {
                all.push(n);
                open.push(n);
            }
        }
        all
    }

    /// Only if it is in there
    pub fn remove(&mut self, up: Node, node: Node) {
        if self.0[node].up != Some(up) {
            return;
        }
        let (before, after) = (self.0[node].before.take(), self.0[node].after.take());
        match before {
            Some(n) => self.0[n].after = after,
            None => self.0[up].first = after,
        }
        match after {
            Some(n) => self.0[n].before = before,
            None => self.0[up].last = before,
        }
        self.0[node].up = None;
    }

    /// At the beginning if there is nothing before it
    fn put(&mut self, up: Node, node: Node, before: Option<Node>) {
        let after = before.map_or(self.0[up].first, |n| self.0[n].after);
        (self.0[node].up, self.0[node].before, self.0[node].after) = (Some(up), before, after);
        match before {
            Some(n) => self.0[n].after = Some(node),
            None => self.0[up].first = Some(node),
        }
        match after {
            Some(n) => self.0[n].before = Some(node),
            None => self.0[up].last = Some(node),
        }
    }

    pub fn add(&mut self, up: Node, node: Node) { self.put(up, node, self.0[up].last); }

    fn take_out(&mut self, node: Node) {
        if let Some(up) = self.0[node].up {
            self.remove(up, node);
        }
    }

    pub fn insert_after(&mut self, up: Node, node: Node, before: Node) {
        if node != before && self.0[before].up == Some(up) {
            self.take_out(node);
            self.put(up, node, Some(before));
        }
    }

    /// At the beginning if there is nothing after it
    pub fn insert_before(&mut self, up: Node, node: Node, after: Option<Node>) {
        if after == Some(node) || after.is_some_and(|n| self.0[n].up != Some(up)) {
            return;
        }
        self.take_out(node);
        self.put(up, node, after.and_then(|n| self.0[n].before));
    }

    /// The nodes of a file, in a document of their own
    pub fn read(&mut self, bytes: &[u8]) -> (Node, End) {
        let top = self.make(What::Other);
        let Some((text, is_whole)) = decode(bytes) else { return (top, End::Foreign) };
        let mut reader = Reader { left: &text, is_open_end: false, is_alone: false, is_unknown: false, is_foreign: false };
        let is_good = reader.document(self, top).is_some() && is_whole;
        // Qt doesn't see an element if there is nothing else at all.
        if let Some(only) = self.first(top).filter(|n| bytes.strip_prefix(b"<").and_then(|b| b.strip_suffix(b">")) == Some(self.name(*n).as_bytes())) {
            self.remove(top, only);
        }
        (top, if reader.is_foreign { End::Foreign } else if is_good { End::Good } else { End::Broken })
    }
}

/// Only for files in UTF-8 and Latin-1. If something in it isn't, only the pieces before that count.
fn decode(bytes: &[u8]) -> Option<(String, bool)> {
    if [b"\xff\xfe", b"\xfe\xff"].iter().any(|m| bytes.starts_with(*m)) || bytes.iter().take(4).any(|b| *b == 0) {
        return None;
    }
    let plain = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = plain.strip_prefix(b"<?xml").and_then(|b| b.split(|c| *c == b'>').next()).map(|h| String::from_utf8_lossy(h).to_lowercase()).unwrap_or_default();
    let is_latin = match head.split_once("encoding").map(|(_, l)| l.trim_start_matches([' ', '=', '"', '\''])) {
        Some(l) if l.strip_prefix("iso-8859-1").is_some_and(|l| l.starts_with(['"', '\''])) && plain.len() == bytes.len() => true,
        Some(l) if !l.strip_prefix("utf-8").is_some_and(|l| l.starts_with(['"', '\''])) => return None,
        _ => false,
    };
    let (text, is_whole) = if is_latin {
        (bytes.iter().map(|b| char::from(*b)).collect(), true)
    } else {
        match std::str::from_utf8(plain) {
            Ok(text) => (text.into(), true),
            Err(e) => {
                let good = e.valid_up_to();
                let end = e.error_len().map_or(good, |n| {
                    // Of a letter with several bytes, the first wrong one is meant.
                    let wrong = good + if (0xc2..0xf5).contains(&plain[good]) { n } else { 0 };
                    let before = bytes.len() - plain.len();
                    ((before + wrong) / PIECE * PIECE).saturating_sub(before).min(good)
                });
                // Half a letter at the end of the file isn't a mistake.
                (String::from_utf8_lossy(&plain[..end]).into_owned(), e.error_len().is_none())
            }
        }
    };
    Some((text.replace("\r\n", "\n").replace('\r', "\n"), is_whole))
}

fn is_blank(c: char) -> bool { matches!(c, ' ' | '\t' | '\n') }

fn is_allowed(c: char) -> bool { matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..) }

fn can_begin(c: char) -> bool { c.is_ascii_alphabetic() || c == '_' }

struct Reader<'a> {
    left: &'a str,
    /// Whether names like `&this;` can be in a file on the net, so that an unknown one isn't a mistake
    is_open_end: bool,
    /// Whether the file says that there is no other one
    is_alone: bool,
    /// Whether the last mistake was such a name
    is_unknown: bool,
    is_foreign: bool,
}

impl<'a> Reader<'a> {
    fn eat(&mut self, what: &str) -> Option<()> {
        self.left = self.left.strip_prefix(what)?;
        Some(())
    }

    fn until(&mut self, end: &str) -> Option<&'a str> {
        let (text, left) = self.left.split_once(end)?;
        self.left = left;
        text.chars().all(is_allowed).then_some(text)
    }

    /// Whether there was a space
    fn skip(&mut self) -> bool {
        let left = self.left.trim_start_matches(is_blank);
        let had = left.len() < self.left.len();
        self.left = left;
        had
    }

    fn name(&mut self) -> Option<&'a str> {
        let end = self.left.find(|c| is_blank(c) || "!\"#%&'()*+,/;<=>?[]|".contains(c)).unwrap_or(self.left.len());
        let (name, left) = self.left.split_at(end);
        self.left = left;
        // Which other letters Qt takes depends on the place.
        self.is_foreign |= name.contains(|c: char| !c.is_ascii_alphanumeric() && !"_:-.".contains(c)) || name.len() > MOST;
        // One colon can be in there, with something before and after it.
        (!self.is_foreign && name.starts_with(can_begin) && name.split_once(':').is_none_or(|(_, b)| b.starts_with(can_begin) && !b.contains(':'))).then_some(name)
    }

    fn quoted(&mut self) -> Option<&'a str> {
        let mark = if self.left.starts_with('"') { "\"" } else { "'" };
        self.eat(mark)?;
        self.until(mark)
    }

    fn comment(&mut self) -> Option<()> {
        self.until("--")?;
        self.eat(">")
    }

    /// `<?name something?>`
    fn instruction(&mut self) -> Option<()> {
        let name = self.name().filter(|n| !n.contains(':'))?;
        let text = self.until("?>")?;
        (!name.eq_ignore_ascii_case("xml") && (text.is_empty() || text.starts_with(is_blank))).then_some(())
    }

    fn declaration(&mut self) -> Option<()> {
        let mut wanted = ["version", "encoding", "standalone"].iter();
        let mut is_first = true;
        loop {
            let had = self.skip();
            if self.eat("?>").is_some() {
                return (!is_first).then_some(());
            }
            let name = self.name().filter(|_| had)?;
            wanted.find(|w| **w == name).filter(|w| !is_first || **w == "version")?;
            self.skip();
            self.eat("=")?;
            self.skip();
            let value = self.quoted()?;
            match name {
                "version" if value != "1.0" => return None,
                "standalone" if !["yes", "no"].contains(&value) => return None,
                "standalone" => self.is_alone = value == "yes",
                _ => is_first = false,
            }
        }
    }

    fn kind(&mut self) -> Option<()> {
        self.skip().then_some(())?;
        let name = self.name()?;
        self.is_foreign |= name.contains(':');
        let had = self.skip();
        if had && self.eat("PUBLIC").is_some() {
            self.skip().then_some(())?;
            self.quoted().filter(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || " \n-'()+,./:=?;!*#@$_%".contains(c)))?;
            self.other_file()?;
        } else if had && self.eat("SYSTEM").is_some() {
            self.other_file()?;
        }
        self.skip();
        self.is_foreign |= self.left.starts_with('[');
        self.eat(">")
    }

    /// Where there are more rules
    fn other_file(&mut self) -> Option<()> {
        self.skip().then_some(())?;
        self.is_foreign |= self.quoted()?.contains(['<', '&']);
        self.is_open_end = !self.is_alone;
        Some(())
    }

    /// What comes after a `&`. Nothing is a mistake, and nothing inside is a name that nobody knows.
    fn reference(&mut self) -> Option<Option<String>> {
        if self.eat("#").is_some() {
            let is_hex = self.eat("x").is_some();
            self.is_foreign |= self.left.split(';').next().is_some_and(|d| !d.chars().all(is_allowed));
            let digits = self.until(";")?;
            let is_number = !digits.is_empty() && digits.chars().all(|c| if is_hex { c.is_ascii_hexdigit() } else { c.is_ascii_digit() });
            let c = u32::from_str_radix(digits, if is_hex { 16 } else { 10 }).ok().filter(|_| is_number).and_then(char::from_u32).filter(|c| is_allowed(*c))?;
            return Some(Some(c.into()));
        }
        let name = self.name().filter(|n| !n.contains(':'))?;
        self.eat(";")?;
        if let Some((_, c)) = [("lt", "<"), ("gt", ">"), ("amp", "&"), ("quot", "\""), ("apos", "'")].iter().find(|(n, _)| *n == name) {
            return Some(Some((*c).into()));
        }
        self.is_unknown = !self.is_open_end;
        self.is_open_end.then_some(None)
    }

    fn value(&mut self) -> Option<String> {
        let mark = self.left.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        self.left = &self.left[1..];
        let mut out = String::new();
        loop {
            let c = self.left.chars().next().filter(|c| *c != '<' && is_allowed(*c))?;
            self.left = &self.left[c.len_utf8()..];
            match c {
                '&' => {
                    let before = self.left;
                    match self.reference()? {
                        Some(text) => out += &text,
                        None => out += &format!("&{}", &before[..before.len() - self.left.len()]),
                    }
                }
                c if c == mark => return Some(out),
                c => out.push(if is_blank(c) { ' ' } else { c }),
            }
        }
    }

    /// What comes after a `<`, and whether it is already closed
    fn element(&mut self) -> Option<(String, Marks, bool)> {
        let name = self.name()?.to_owned();
        let (mut all, mut keys): (Marks, _) = (Vec::new(), HashSet::new());
        loop {
            let had = self.skip();
            if self.eat("/>").is_some() {
                return Some((name, all, true));
            } else if self.eat(">").is_some() {
                return Some((name, all, false));
            }
            let key = self.name().filter(|_| had)?;
            self.skip();
            self.eat("=")?;
            self.skip();
            let value = self.value()?;
            if !keys.insert(key) {
                return None;
            }
            all.push((key.into(), value));
        }
    }

    fn document(&mut self, tree: &mut Tree, top: Node) -> Option<()> {
        if self.left.strip_prefix("<?xml").is_some_and(|l| l.starts_with(is_blank)) {
            self.eat("<?xml")?;
            self.declaration()?;
        }
        let (mut open, mut had_kind, mut had_root) = (vec![top], false, false);
        loop {
            let is_outside = open.len() == 1;
            let now = *open.last()?;
            if is_outside {
                self.skip();
                if self.left.is_empty() {
                    return had_root.then_some(());
                }
            } else if !self.left.starts_with('<') {
                self.letters(tree, now)?;
                continue;
            }
            if self.eat("<!--").is_some() {
                self.comment()?;
            } else if self.eat("<?").is_some() {
                self.instruction()?;
            } else if !is_outside && self.eat("<![CDATA[").is_some() {
                let text = self.until("]]>")?;
                let node = tree.make(What::Text(text.into()));
                tree.add(now, node);
            } else if is_outside && !had_kind && !had_root && self.eat("<!DOCTYPE").is_some() {
                self.kind()?;
                had_kind = true;
            } else if !is_outside && self.eat("</").is_some() {
                let name = self.name()?;
                self.skip();
                self.eat(">")?;
                if tree.name(now) != name {
                    return None;
                }
                open.pop();
            } else {
                self.eat("<")?;
                let (name, all, is_closed) = self.element()?;
                if is_outside && had_root || open.len() > DEEPEST {
                    return None;
                }
                had_root = true;
                let node = tree.make(What::Element(name, all));
                tree.add(now, node);
                if !is_closed {
                    open.push(node);
                }
            }
        }
    }

    /// Text up to the next element. Only spaces don't count. Before a letter that must not be there it does, and before a
    /// name that nobody knows, but not before other mistakes or the end of the file.
    fn letters(&mut self, tree: &mut Tree, now: Node) -> Option<()> {
        let mut out = String::new();
        let mut finish = |out: &mut String| {
            if !out.trim().is_empty() {
                let node = tree.make(What::Text(std::mem::take(out)));
                tree.add(now, node);
            }
            out.clear();
        };
        while let Some(c) = self.left.chars().next().filter(|c| *c != '<') {
            if self.left.starts_with("]]>") {
                return None;
            } else if !is_allowed(c) {
                finish(&mut out);
                return None;
            }
            self.left = &self.left[c.len_utf8()..];
            if c != '&' {
                out.push(c);
                continue;
            }
            match self.reference() {
                Some(Some(text)) => out += &text,
                Some(None) => finish(&mut out),
                None => {
                    if self.is_unknown {
                        finish(&mut out);
                    }
                    return None;
                }
            }
        }
        if self.left.is_empty() {
            return None;
        }
        finish(&mut out);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(tree: &Tree, node: Node) -> String {
        tree.all(node).map(|n| match tree.what(n) {
            What::Element(name, all) => format!("{name}{}({})", all.iter().map(|(k, v)| format!(" {k}={v}")).collect::<String>(), shown(tree, n)),
            What::Text(text) => format!("'{text}'"),
            What::Other => "?".into(),
        }).collect::<Vec<_>>().join(",")
    }

    fn read(text: &str) -> (String, End) {
        let mut tree = Tree::default();
        let (top, end) = tree.read(text.as_bytes());
        (shown(&tree, top), end)
    }

    #[test]
    fn documents() {
        assert_eq!(read("<?xml version=\"1.0\"?>\n<!DOCTYPE a>\n<a x='1\n2'> <!-- - --> <b/>e&amp;&#100;<![CDATA[ <]]></a>\n"), ("a x=1 2(b(),'e&d',' <')".into(), End::Good));
        for (text, wanted) in [("<a><b>c</b><d></a>", "a(b('c'),d())"), ("<a>b&c;", "a('b')"), ("<a>b&#0;", "a()"), ("<a>b\u{1}</a>", "a('b')"), ("<a>b", "a()"), ("<a>", ""), ("<a><b>", "a(b())"), ("<a>b]]></a>", "a()")] {
            assert_eq!(read(text), (wanted.into(), End::Broken), "{text}");
        }
        for bad in ["", "<a/><b/>", "<a b='1' b='2'/>", "a", " <?xml version='1.0'?><a/>", "<a b=c/>"] {
            assert_eq!(read(bad).1, End::Broken, "{bad}");
        }
        for foreign in ["<!DOCTYPE a [<!ENTITY b 'c'>]><a/>", "<?xml version='1.0' encoding='koi8-r'?><a/>", "<\0a\0"] {
            assert_eq!(read(foreign).1, End::Foreign, "{foreign}");
        }
        assert_eq!(read("<!DOCTYPE a SYSTEM 'x'><a>b&c;d</a>"), ("a('b','d')".into(), End::Good));
        assert_eq!(read(&"<a>".repeat(100_000)).1, End::Broken);
    }

    #[test]
    fn pieces() {
        for (length, bytes, wanted) in [(PIECE - 1, "\u{e4}<".as_bytes(), true), (10, b"\xff<", false), (PIECE, b"\xff<", true), (PIECE - 1, b"\xc3<", true), (PIECE - 2, b"\xc3<", false)] {
            let mut tree = Tree::default();
            let (top, end) = tree.read(&[b"<a>".to_vec(), vec![b' '; length - 3], bytes.to_vec()].concat());
            assert_eq!((tree.first(top).is_some(), end), (wanted, End::Broken), "{length} {bytes:?}");
        }
    }

    #[test]
    fn moves() {
        let mut tree = Tree::default();
        let (top, _) = tree.read(b"<a><b/><c/><d/></a>");
        let (other, _) = tree.read(b"<e><f/></e>");
        let ([a, e], find) = ([top, other].map(|t| tree.first(t).unwrap()), |tree: &Tree, name: &str| (0..tree.0.len()).find(|n| tree.name(*n) == name).unwrap());
        let [b, c, d, f] = ["b", "c", "d", "f"].map(|n| find(&tree, n));
        tree.insert_after(a, f, b);
        tree.remove(e, f);
        tree.insert_before(a, d, None);
        tree.insert_before(a, b, Some(c));
        tree.insert_after(a, c, c);
        assert_eq!((shown(&tree, top), shown(&tree, other)), ("a(d(),f(),b(),c())".into(), "e()".into()));
        tree.remove(a, d);
        tree.remove(a, c);
        tree.set(f, "x", "y");
        assert_eq!((shown(&tree, top), tree.below(top).len(), tree.attribute(f, "x")), ("a(f x=y(),b())".into(), 3, "y"));
    }
}
