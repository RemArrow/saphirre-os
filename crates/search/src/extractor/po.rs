// SPDX-FileCopyrightText: 2011 Nick Shaforostoff <shaforostoff@kde.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Translations of programs: how many texts there are, how many are done, and who has done them
use super::found::{Found, Stop, kind, property};

/// What the last line was about
#[derive(Clone, Copy, PartialEq)]
enum Now {
    Nothing,
    Comment,
    Context,
    Text,
    Plural,
    Translation,
    /// It isn't what it should be. Nobody counts any more.
    Broken,
}

#[derive(Default)]
struct Counts {
    texts: i64,
    drafts: i64,
    missing: i64,
}

struct Reader {
    now: Now,
    is_draft: bool,
    is_done: bool,
    counts: Counts,
}

const FIRST: [(&[u8], u32); 3] = [(b"\"POT-Creation-Date: ", property::TEMPLATE), (b"\"PO-Revision-Date: ", property::REVISED), (b"\"Last-Translator: ", property::TRANSLATOR)];

impl Reader {
    fn end(&mut self) {
        self.counts.texts += 1;
        self.counts.drafts += i64::from(self.is_draft);
        self.counts.missing += i64::from(!self.is_done);
        (self.is_draft, self.is_done, self.now) = (false, false, Now::Nothing);
    }

    fn comment(&mut self, line: &[u8]) {
        self.now = Now::Comment;
        self.is_draft |= line.starts_with(b"#, fuzzy");
    }

    fn line(&mut self, line: &[u8]) {
        let is_longer = |start: &[u8]| line.len() > start.len() && line.starts_with(start);
        if self.now == Now::Translation && line.first().is_none_or(|b| matches!(b, b'#' | b'm') && !(line.len() > 8 && line.starts_with(b"msgstr"))) {
            self.end();
            if line.is_empty() {
                return;
            }
            // Some have no empty line in between.
            self.now = Now::Comment;
        }
        self.now = match self.now {
            Now::Nothing if line.is_empty() => Now::Nothing,
            Now::Nothing | Now::Comment => match line.first() {
                None => Now::Nothing,
                Some(b'#') => return self.comment(line),
                _ if is_longer(b"msgctxt") => Now::Context,
                _ if is_longer(b"msgid \"") => Now::Text,
                _ => Now::Broken,
            },
            Now::Broken => Now::Broken,
            // A long text goes on.
            now if line.len() > 1 && line[0] == b'"' && line.ends_with(b"\"") => {
                self.is_done = now == Now::Translation && line.len() > 2;
                now
            }
            Now::Context if is_longer(b"msgid \"") => Now::Text,
            Now::Text if is_longer(b"msgid_plural \"") => Now::Plural,
            Now::Text | Now::Plural | Now::Translation if line.len() > 8 && line.starts_with(b"msgstr") => {
                self.is_done = !line.ends_with(b" \"\"");
                Now::Translation
            }
            _ => Now::Broken,
        };
    }
}

pub fn read(bytes: &[u8]) -> Result<Found, Stop> {
    let mut found = Found::default();
    let mut reader = Reader { now: Now::Nothing, is_draft: false, is_done: false, counts: Counts::default() };
    let mut lines = 0;
    for line in bytes.strip_suffix(b"\n").unwrap_or(bytes).split(|b| *b == b'\n').filter(|_| !bytes.is_empty()) {
        reader.line(line);
        lines += 1;
        // The first text is about the file.
        let first = FIRST.iter().find(|(start, _)| line.starts_with(start)).filter(|_| reader.counts.texts <= 1 && reader.now == Now::Translation);
        if let Some((start, property)) = first {
            // Without the quote at the end
            let value = line.get(start.len()..line.len() - 1).ok_or(Stop::Theirs)?;
            found.say(*property, str::from_utf8(value).map_err(|_| Stop::Theirs)?)?;
        }
    }
    reader.line(b"");
    let Counts { texts, drafts, missing } = reader.counts;
    // One of them is about the file.
    found.kind(kind::TEXT);
    found.count(property::UNITS, texts - 1)?;
    found.count(property::TRANSLATED, texts - 1 - missing)?;
    found.count(property::DRAFTS, drafts)?;
    found.count(property::LINES, lines)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::*;

    #[test]
    fn counts() {
        let text = "msgid \"\"\nmsgstr \"\"\n\"Last-Translator: Zoë <a@b.org>\\n\"\n\"PO-Revision-Date: 2024-01-02\\n\"\n\n#: a.c:1\nmsgid \"one\"\nmsgstr \"eins\"\n\n#, fuzzy\nmsgctxt \"x\"\nmsgid \"two\"\nmsgid_plural \"twos\"\nmsgstr[0] \"zwei\"\nmsgstr[1] \"\"\n#~ old\nmsgid \"three\"\nmsgstr \"\"";
        let (words, about) = show(read(text.as_bytes()).unwrap());
        assert_eq!(about, r#"{"20":18,"52":3,"53":1,"54":1,"55":"Zoë <a@b.org>\\n","56":"2024-01-02\\n","M":"a/b"}"#);
        assert!(words.starts_with("T8, X20-18, X52-3, X53-1, X54-1, X55-"), "{words}");
        assert_eq!(show(read(b"nothing of that\n").unwrap()).1, r#"{"20":1,"52":-1,"53":-1,"54":0,"M":"a/b"}"#);
        assert_eq!(read(b"msgid \"\"\nmsgstr \"\"\n\"Last-Translator: \xff\"").err(), Some(Stop::Theirs));
    }
}
