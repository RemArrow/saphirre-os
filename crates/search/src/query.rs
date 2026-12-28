// SPDX-FileCopyrightText: 2014 Denis Steckelmacher <steckdenis@yahoo.fr>
// SPDX-FileCopyrightText: 2014-2015 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What people type into a search, such as `cat type:image (rating>5 OR tag:pets)`. After Baloo's `QueryParser`, with its
//! habits, because Dolphin still asks that one.
use std::mem::take;

/// How a value is compared
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum How {
    #[default]
    Contains,
    Equal,
    Less,
    AtMost,
    More,
    AtLeast,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Term {
    #[default]
    Nothing,
    /// Without a property, it's looked for everywhere. Without a value, nothing fits.
    Word { property: String, how: How, value: String },
    All(Vec<Term>),
    Any(Vec<Term>),
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Join {
    #[default]
    All,
    Any,
}

impl Term {
    fn join(self, join: Join, other: Self) -> Self {
        if self == Self::Nothing || other == Self::Nothing {
            return if self == Self::Nothing { other } else { self };
        }
        let mut all = Vec::new();
        for one in [self, other] {
            match (one, join) {
                (Self::All(list), Join::All) | (Self::Any(list), Join::Any) => all.extend(list),
                (one, _) => all.push(one),
            }
        }
        if join == Join::All { Self::All(all) } else { Self::Any(all) }
    }
}

/// So many lists in other lists, and no more. Whoever goes through them does so for one inside of the other, and nobody types that.
const MOST: usize = 1000;

/// Words, brackets and signs. What is between quotation marks is one word.
fn tokens(text: &str) -> Vec<String> {
    let (mut all, mut token, mut in_quotes) = (Vec::new(), String::new(), false);
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c == '"' {
            // Also an empty one
            if in_quotes {
                all.push(take(&mut token));
            }
            in_quotes = !in_quotes;
        } else if in_quotes || !(c.is_whitespace() || "()<>:=".contains(c)) {
            token.push(c);
        } else {
            if !token.is_empty() {
                all.push(take(&mut token));
            }
            if "<>:=".contains(c) {
                all.push(if letters.next_if_eq(&'=').is_some() { format!("{c}=") } else { c.into() });
            } else if "()".contains(c) {
                all.push(c.into());
            }
        }
    }
    if !token.is_empty() {
        all.push(token);
    }
    all
}

/// The sign that a token is. Those between quotation marks count, too.
fn sign(token: &str) -> Option<How> {
    match token.as_bytes() {
        [b':', ..] => Some(How::Contains),
        [b'=', ..] => Some(How::Equal),
        [b'<'] => Some(How::Less),
        [b'<', b'=', ..] => Some(How::AtMost),
        [b'>'] => Some(How::More),
        [b'>', b'=', ..] => Some(How::AtLeast),
        _ => None,
    }
}

/// One pair of brackets: what is in it so far, and what comes next
#[derive(Default)]
struct Level {
    term: Term,
    join: Join,
    /// How many lists are in others, at most
    nested: usize,
}

impl Level {
    fn add(&mut self, term: Term) {
        let is_other = |t: &Term| matches!((t, self.join), (Term::All(_), Join::Any) | (Term::Any(_), Join::All));
        self.nested += usize::from(is_other(&self.term)) + usize::from(is_other(&term));
        self.term = take(&mut self.term).join(self.join, term);
    }

    /// `join` is meant for only one term.
    fn end(&mut self, term: Term) {
        if term != Term::Nothing {
            self.add(term);
            self.join = Join::All;
        }
    }
}

pub fn parse(text: &str) -> Term {
    let (mut level, mut outside) = (Level::default(), Vec::new());
    let mut term = Term::Nothing;
    // After a sign comes a value, whatever it is.
    let mut wants_value = false;
    for token in tokens(text) {
        if level.nested > MOST {
            return Term::Nothing;
        }
        if wants_value {
            let Term::Word { property, value, .. } = &mut term else { return Term::Nothing };
            if value.is_empty() {
                return Term::Nothing;
            }
            *property = std::mem::replace(value, token);
            wants_value = false;
            continue;
        }
        if let "AND" | "OR" = &*token {
            if term != Term::Nothing {
                level.add(take(&mut term));
            }
            level.join = if token == "AND" { Join::All } else { Join::Any };
        } else if let Some(sign) = sign(&token) {
            let value = if let Term::Word { value, .. } = term { value } else { String::new() };
            term = Term::Word { property: String::new(), how: sign, value };
            wants_value = true;
        } else if token.starts_with('(') {
            level.end(take(&mut term));
            let nested = level.nested;
            outside.push(take(&mut level));
            level.nested = nested;
        } else if token.starts_with(')') {
            // More of them than were opened don't matter.
            if let Some(mut above) = outside.pop() {
                level.end(take(&mut term));
                above.nested = level.nested;
                above.add(take(&mut level.term));
                above.join = Join::All;
                level = above;
            }
        } else {
            level.end(take(&mut term));
            term = Term::Word { property: String::new(), how: How::Contains, value: token };
        }
    }
    if wants_value && let Term::Word { property, how, value } = &mut term {
        (*property, *how) = (take(value), How::Contains);
    }
    if term != Term::Nothing {
        level.add(term);
    }
    // Brackets that nobody has closed
    while let Some(mut above) = outside.pop().filter(|_| level.nested <= MOST) {
        above.nested = level.nested;
        above.add(level.term);
        level = above;
    }
    if level.nested > MOST { Term::Nothing } else { level.term }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(property: &str, how: How, value: &str) -> Term { Term::Word { property: property.into(), how, value: value.into() } }

    fn plain(value: &str) -> Term { word("", How::Contains, value) }

    #[test]
    fn words_and_signs() {
        assert_eq!(parse(""), Term::Nothing);
        assert_eq!(parse("cat"), plain("cat"));
        assert_eq!(parse(" cat  dog"), Term::All(vec![plain("cat"), plain("dog")]));
        assert_eq!(parse("\"cat dog\""), plain("cat dog"));
        assert_eq!(parse("rating>=5"), word("rating", How::AtLeast, "5"));
        assert_eq!(parse("a:b c=d e<f"), Term::All(vec![word("a", How::Contains, "b"), word("c", How::Equal, "d"), word("e", How::Less, "f")]));
        // Not finished yet
        assert_eq!(parse("tag:"), word("tag", How::Contains, ""));
        assert_eq!(parse(":cat"), Term::Nothing);
        assert_eq!(parse("(cat) :"), Term::All(vec![plain("cat"), plain("")]));
        assert_eq!(parse("\"\""), plain(""));
    }

    #[test]
    fn far_too_much() {
        for (text, is_fine) in [("a OR b ".repeat(400), true), ("a OR b ".repeat(20_000), false), ("(a OR (b ".repeat(400), true), ("(a OR (b ".repeat(5000), false), ("a OR (b ".repeat(5000) + &") ".repeat(5000), false), ("a ".repeat(5000), true), ("a OR ".repeat(5000), true)] {
            assert_eq!(parse(&text) != Term::Nothing, is_fine, "{}", &text[..20]);
        }
    }

    #[test]
    fn brackets() {
        assert_eq!(parse("a OR b c"), Term::All(vec![Term::Any(vec![plain("a"), plain("b")]), plain("c")]));
        assert_eq!(parse("a (b OR c)"), Term::All(vec![plain("a"), Term::Any(vec![plain("b"), plain("c")])]));
        assert_eq!(parse("a ((b OR c"), parse("a ((b OR c))"));
        assert_eq!(parse("a))) b"), parse("a b"));
        assert_eq!(parse("()"), Term::Nothing);
    }
}
