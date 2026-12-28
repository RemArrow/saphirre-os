// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Translations, from the files that KDE's programs bring along.
use crate::plural;
use std::collections::BTreeSet;
use std::ffi::{CStr, c_int};
use std::path::PathBuf;
use std::{env, fs};

/// The user's languages, most wanted first. Texts are in American English, so what comes after that doesn't matter.
pub fn languages() -> Vec<String> {
    let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
    let locales: Vec<_> = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().filter_map(set).collect();
    // The first one decides if there are translations at all.
    if locales.first().is_none_or(|l| l == "POSIX" || l.split(['.', '@']).next() == Some("C")) {
        return Vec::new();
    }
    let list = set("LANGUAGE").unwrap_or_default();
    pick(list.split(':').chain(locales.iter().map(|l| &**l)))
}

fn pick<'a>(wanted: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in wanted {
        let (name, variant) = one.split_once('@').unwrap_or((one, ""));
        let name = name.split('.').next().unwrap_or(name);
        let language = name.split('_').next().unwrap_or(name);
        let mut add = |place: &str, variant: &str| all.push(if variant.is_empty() { place.into() } else { format!("{place}@{variant}") });
        add(name, variant);
        add(language, variant);
        add(name, "");
        add(language, "");
    }
    if let Some(end) = all.iter().position(|l| matches!(&**l, "en" | "en_US")) {
        all.truncate(end);
    }
    let mut seen = BTreeSet::new();
    all.retain(|l| !l.is_empty() && seen.insert(l.clone()));
    all
}

fn files(name: &str) -> Vec<Vec<u8>> {
    let folders = env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let read = |language: &String| folders.split(':').find_map(|f| fs::read(PathBuf::from(f).join("locale").join(language).join("LC_MESSAGES").join(name)).ok());
    languages().iter().filter_map(read).collect()
}

fn part(file: &[u8], at: usize, len: usize) -> Option<&[u8]> { file.get(at..at.checked_add(len)?) }

/// Of one of KDE's programs or libraries.
#[derive(Default)]
pub struct Texts(Vec<Vec<u8>>);

impl Texts {
    pub fn load(domain: &str) -> Self { Self(files(&format!("{domain}.mo"))) }

    pub fn get(&self, context: &str, text: &str) -> String {
        let key = key(context, text);
        let found = self.0.iter().filter_map(|f| find(f, key.as_bytes())).find(|t| !t.is_empty());
        found.map_or_else(|| text.into(), |t| String::from_utf8_lossy(t).into())
    }

    /// The form for `n` things. %1 is still in it.
    pub fn count(&self, context: &str, one: &str, many: &str, n: u64) -> String {
        let key = key(context, &format!("{one}\0{many}"));
        let found = self.0.iter().find_map(|f| {
            let header = String::from_utf8_lossy(find(f, b"").unwrap_or_default());
            find(f, key.as_bytes())?.split(|b| *b == 0).nth(plural::form(&header, n)).filter(|t| !t.is_empty())
        });
        found.map_or_else(|| if n == 1 { one } else { many }.into(), |t| String::from_utf8_lossy(t).into())
    }
}

fn key(context: &str, text: &str) -> String { if context.is_empty() { text.into() } else { format!("{context}\x04{text}") } }

/// The keys are sorted.
fn find<'a>(file: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let number = |at| part(file, at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let entry = |table: usize, i: usize| part(file, number(table + 8 * i + 4)?, number(table + 8 * i)?);
    if number(0)? != 0x9504_12de {
        return None;
    }
    let (mut low, mut high, keys, texts) = (0, number(8)?, number(12)?, number(16)?);
    while low < high {
        let middle = usize::midpoint(low, high);
        match entry(keys, middle)?.cmp(key) {
            std::cmp::Ordering::Equal => return entry(texts, middle),
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
        }
    }
    None
}

mod raw {
    use std::ffi::{c_char, c_int};

    /// The start of the C library's structure. More follows.
    #[repr(C)]
    pub struct Numbers {
        pub point: *const c_char,
        pub group: *const c_char,
    }

    unsafe extern "C" {
        pub fn setlocale(category: c_int, name: *const c_char) -> *const c_char;
        pub fn localeconv() -> *const Numbers;
        pub fn nl_langinfo(item: c_int) -> *const c_char;
    }
}

/// What the user's country puts before the digits after the comma, and between thousands. To be called at the start.
pub fn separators() -> (String, String) {
    const NUMERIC: c_int = 1;
    // SAFETY: nothing else in our programs looks at the C library's locale, and the texts are copied at once.
    unsafe {
        let text = |t| CStr::from_ptr(t).to_string_lossy().into_owned();
        raw::setlocale(NUMERIC, c"".as_ptr());
        let (point, group) = raw::localeconv().as_ref().map(|n| (text(n.point), text(n.group))).unwrap_or_default();
        // Rust's own numbers don't depend on it, but those of other libraries do.
        raw::setlocale(NUMERIC, c"C".as_ptr());
        (if point.is_empty() { ".".into() } else { point }, group)
    }
}

/// Hours and minutes the way the user's country writes them
pub fn time(time: jiff::civil::Time) -> String {
    const TIME: c_int = 2;
    const MORNING: c_int = 0x2_0026;
    const EVENING: c_int = 0x2_0027;
    const FORMAT: c_int = 0x2_002a;
    // SAFETY: as above
    let [morning, evening, format] = unsafe {
        raw::setlocale(TIME, c"".as_ptr());
        let all = [MORNING, EVENING, FORMAT].map(|item| CStr::from_ptr(raw::nl_langinfo(item)).to_string_lossy().into_owned());
        raw::setlocale(TIME, c"C".as_ptr());
        all
    };
    let is_half = ["%r", "%I", "%l", "%p"].iter().any(|part| format.contains(part));
    if !is_half || morning.is_empty() {
        return format!("{:02}:{:02}", time.hour(), time.minute());
    }
    format!("{}:{:02} {}", (time.hour() + 11) % 12 + 1, time.minute(), if time.hour() < 12 { morning } else { evening })
}

/// A whole number the way the user's country writes it
pub fn number(n: i64, group: &str) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut text = String::from(if n < 0 { "-" } else { "" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push_str(group);
        }
        text.push(digit);
    }
    text
}

/// What comes from somebody else must not look like a part of our message.
pub fn html(text: &str) -> String { text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

/// Puts the first text where it says %1, and so on.
pub fn fill(text: &str, with: &[&str]) -> String {
    let mut parts = text.split('%');
    let mut all = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let known = part.chars().next().and_then(|c| c.to_digit(10)).and_then(|n| with.get((n as usize).checked_sub(1)?));
        match known {
            Some(word) => all.extend([word, &part[1..]]),
            None => all.extend(["%", part]),
        }
    }
    all
}

/// Of a library that has its texts in Qt's format.
#[derive(Default)]
pub struct QtTexts(Vec<Vec<u8>>);

impl QtTexts {
    pub fn load(domain: &str) -> Self { Self(files(&format!("{domain}.qm"))) }

    /// Those of Qt itself, which has a folder of its own for them
    pub fn of_qt() -> Self { Self(languages().iter().filter_map(|l| fs::read(format!("/usr/share/qt6/translations/qtbase_{l}.qm")).ok()).collect()) }

    /// Everything in English
    pub fn none() -> Self { Self(Vec::new()) }

    /// `comment` is what the program says to translators. It belongs to the key, but most files leave it out.
    pub fn get(&self, comment: &str, text: &str) -> String {
        self.0.iter().find_map(|f| find_qt(f, None, comment, text).or_else(|| find_qt(f, None, "", text))).unwrap_or_else(|| text.into())
    }

    /// The same word can mean something else in another part of the library. The files only say which part it is if they have
    /// to.
    pub fn get_in(&self, class: &str, text: &str) -> String { self.0.iter().find_map(|f| find_qt(f, Some(class), "", text)).unwrap_or_else(|| text.into()) }
}

fn find_qt(file: &[u8], class: Option<&str>, comment: &str, text: &str) -> Option<String> {
    let number = |b: &[u8], at| part(b, at, 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let section = |wanted: u8| {
        let mut at = 16;
        loop {
            let (tag, len) = (*file.get(at)?, number(file, at + 1)?);
            if tag == wanted {
                return part(file, at + 5, len);
            }
            at += 5 + len;
        }
    };
    let (hashes, messages) = (section(0x42)?, section(0x69)?);
    let hash = text.bytes().chain(comment.bytes()).fold(0u32, |h, b| {
        let h = (h << 4).wrapping_add(b.into());
        (h ^ ((h & 0xf000_0000) >> 24)) & 0x0fff_ffff
    }).max(1) as usize;
    for entry in hashes.as_chunks::<8>().0.iter().filter(|e| number(*e, 0) == Some(hash)) {
        let (mut at, mut same, mut found) = (number(entry, 4)?, true, None);
        loop {
            let tag = *messages.get(at)?;
            if !matches!(tag, 3 | 6 | 7 | 8) {
                break;
            }
            let data = part(messages, at + 5, number(messages, at + 1)?)?;
            match tag {
                3 => found = found.or(Some(String::from_utf16_lossy(&data.as_chunks().0.iter().map(|&c| u16::from_be_bytes(c)).collect::<Vec<_>>()))),
                6 => same &= data == text.as_bytes(),
                7 => same &= class.is_none_or(|c| data == c.as_bytes()),
                8 => same &= data == comment.as_bytes(),
                _ => {}
            }
            at += 5 + data.len();
        }
        if same && found.as_ref().is_some_and(|f| !f.is_empty()) {
            return found;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_texts() {
        assert_eq!([0, 999, 1000, 1_234_567, -1234].map(|n| number(n, ".")), ["0", "999", "1.000", "1.234.567", "-1.234"]);
        assert_eq!(number(12345, ""), "12345");
        assert_eq!(fill("Your %1 has %2 MiB (%3%).", &["%2 %", "1,000", "7"]), "Your %2 % has 1,000 MiB (7%).");
        assert_eq!(fill("100% of %1, %4%", &["it"]), "100% of it, %4%");
        assert_eq!((fill("", &[]), fill("%", &["x"]), fill("%0", &["x"])), (String::new(), "%".into(), "%0".into()));
    }

    #[test]
    fn order_of_languages() {
        let pick = |all: &[&str]| pick(all.iter().copied());
        assert_eq!(pick(&["", "de_AT.UTF-8"]), ["de_AT", "de"]);
        assert_eq!(pick(&["sr_RS@latin", "fr", "en_US", "de"]), ["sr_RS@latin", "sr@latin", "sr_RS", "sr", "fr"]);
        assert_eq!(pick(&["pt", "pt_BR.UTF-8", "pt_BR.UTF-8"]), ["pt", "pt_BR"]);
        assert_eq!(pick(&["en_GB", "en", "de"]), ["en_GB"]);
        assert!(pick(&["", "en_US.UTF-8", "de_DE.UTF-8"]).is_empty());
    }

    #[test]
    fn catalog() {
        // Two entries: "a" is "x", and "b" with the context "c" is "y".
        let mut file: Vec<u8> = [0x9504_12de_u32, 0, 2, 28, 44, 0, 0, 1, 60, 3, 62, 1, 66, 1, 68].iter().flat_map(|n| n.to_le_bytes()).collect();
        file.extend(b"a\0c\x04b\0x\0y\0");
        let texts = Texts(vec![file]);
        assert_eq!([texts.get("", "a"), texts.get("c", "b"), texts.get("", "b"), texts.get("c", "a")], ["x", "y", "b", "a"]);
        assert_eq!(Texts(vec![b"short".into()]).get("", "a"), "a");
        // Without the header, and with "a" for one and "b" for several
        let mut file: Vec<u8> = [0x9504_12de_u32, 0, 1, 28, 36, 0, 0, 3, 44, 4, 48].iter().flat_map(|n| n.to_le_bytes()).collect();
        file.extend(b"a\0b\0x\0yz\0");
        let texts = Texts(vec![file]);
        assert_eq!([1, 2].map(|n| texts.count("", "a", "b", n)), ["x", "yz"]);
        assert_eq!([1, 2].map(|n| texts.count("c", "a", "b", n)), ["a", "b"]);
    }

    #[test]
    fn qt_catalog() {
        let part = |tag: u8, data: &[u8]| [&[tag], &(data.len() as u32).to_be_bytes()[..], data].concat();
        // "a" with the comment "c" is "ä", and "a" alone is "b".
        let first = [part(3, &[0, 0xe4]), part(8, b"c"), part(6, b"a"), part(7, b"Class"), vec![1]].concat();
        let second = [part(3, b"\0b"), part(8, b""), part(6, b"a"), vec![1]].concat();
        let hashes: Vec<u8> = [0x61, first.len(), 0x673, 0].iter().flat_map(|&n| (n as u32).to_be_bytes()).collect();
        let texts = QtTexts(vec![[vec![0; 16], part(0x42, &hashes), part(0x69, &[first, second].concat())].concat()]);
        assert_eq!([texts.get("c", "a"), texts.get("", "a"), texts.get("other", "a"), texts.get("", "b")], ["ä", "b", "b", "b"]);
        assert_eq!(QtTexts(vec![vec![0; 40]]).get("", "a"), "a");
        // The same word in two parts
        let [first, second] = [("Print", b"\0x"), ("Shortcut", b"\0y")].map(|(class, text)| [part(3, text), part(6, b"a"), part(7, class.as_bytes()), vec![1]].concat());
        let hashes: Vec<u8> = [0x61, 0, 0x61, first.len()].iter().flat_map(|&n| (n as u32).to_be_bytes()).collect();
        let texts = QtTexts(vec![[vec![0; 16], part(0x42, &hashes), part(0x69, &[first, second].concat())].concat()]);
        assert_eq!([texts.get_in("Shortcut", "a"), texts.get_in("Print", "a"), texts.get_in("Other", "a"), texts.get("", "a")], ["y", "x", "a", "x"]);
    }
}
