// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which form of a word a language uses for a number of things. Files with translations say it like the language C does:
//! `nplurals=2; plural=(n != 1);`

type Operator = (&'static str, fn(u64, u64) -> Option<u64>);

/// What binds least comes first.
const OPERATORS: [&[Operator]; 6] = [
    &[("||", |a, b| Some(u64::from(a != 0 || b != 0)))],
    &[("&&", |a, b| Some(u64::from(a != 0 && b != 0)))],
    &[("==", |a, b| Some(u64::from(a == b))), ("!=", |a, b| Some(u64::from(a != b)))],
    &[("<=", |a, b| Some(u64::from(a <= b))), (">=", |a, b| Some(u64::from(a >= b))), ("<", |a, b| Some(u64::from(a < b))), (">", |a, b| Some(u64::from(a > b)))],
    &[("+", u64::checked_add), ("-", u64::checked_sub)],
    &[("*", u64::checked_mul), ("/", u64::checked_div), ("%", u64::checked_rem)],
];

struct Rule<'a> {
    rest: &'a str,
    n: u64,
}

impl Rule<'_> {
    fn skip(&mut self, sign: &str) -> bool {
        let rest = self.rest.trim_start().strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn choice(&mut self) -> Option<u64> {
        let which = self.operators(0)?;
        if !self.skip("?") {
            return Some(which);
        }
        let first = self.choice()?;
        let second = self.skip(":").then(|| self.choice())??;
        Some(if which != 0 { first } else { second })
    }

    fn operators(&mut self, level: usize) -> Option<u64> {
        let Some(these) = OPERATORS.get(level) else { return self.one() };
        let mut left = self.operators(level + 1)?;
        while let Some((_, apply)) = these.iter().find(|(sign, _)| self.skip(sign)) {
            left = apply(left, self.operators(level + 1)?)?;
        }
        Some(left)
    }

    fn one(&mut self) -> Option<u64> {
        if self.skip("!") {
            return Some(u64::from(self.one()? == 0));
        }
        if self.skip("(") {
            let inside = self.choice()?;
            return self.skip(")").then_some(inside);
        }
        if self.skip("n") {
            return Some(self.n);
        }
        let text = self.rest.trim_start();
        let (digits, rest) = text.split_at(text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len()));
        self.rest = rest;
        digits.parse().ok()
    }
}

/// From 0. `header` is what a file says about itself. Without a rule it's like in English.
pub fn form(header: &str, n: u64) -> usize {
    let rule = header.lines().find_map(|l| l.strip_prefix("Plural-Forms:")?.split_once("plural=").map(|(_, rule)| rule));
    let found = rule.and_then(|rest| Rule { rest, n }.choice()).and_then(|f| usize::try_from(f).ok());
    found.unwrap_or(usize::from(n != 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms(rule: &str, numbers: &[u64]) -> Vec<usize> {
        let header = format!("Language: x\nPlural-Forms: {rule}\nOther: y\n");
        numbers.iter().map(|n| form(&header, *n)).collect()
    }

    #[test]
    fn languages() {
        assert_eq!(forms("nplurals=2; plural=(n != 1);", &[0, 1, 2]), [1, 0, 1]);
        assert_eq!(forms("nplurals=2; plural=n>1;", &[0, 1, 2]), [0, 0, 1]);
        assert_eq!(forms("nplurals=1; plural=0;", &[0, 1, 2]), [0, 0, 0]);
        let russian = "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);";
        assert_eq!(forms(russian, &[1, 2, 5, 11, 12, 21, 22, 25, 101, 111]), [0, 1, 2, 2, 2, 0, 1, 2, 0, 2]);
        let arabic = "nplurals=6; plural=n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 && n%100<=99 ? 4 : 5;";
        assert_eq!(forms(arabic, &[0, 1, 2, 3, 11, 100, 103]), [0, 1, 2, 3, 4, 5, 3]);
        let slovenian = "nplurals=4; plural=(n%100==1 ? 1 : n%100==2 ? 2 : n%100==3 || n%100==4 ? 3 : 0);";
        assert_eq!(forms(slovenian, &[1, 2, 3, 4, 5, 101]), [1, 2, 3, 3, 0, 1]);
    }

    #[test]
    fn arithmetic() {
        assert_eq!(forms("plural=1 + n * 2 - 1", &[0, 3]), [0, 6]);
        assert_eq!(forms("plural=!(n / 2 == 1)", &[2, 4]), [0, 1]);
    }

    #[test]
    fn nonsense() {
        for rule in ["", "plural=", "plural=(n", "plural=n ? 1", "plural=n % 0", "plural=x", "plural=0 - 1", "plural=99999999999999999999"] {
            assert_eq!(forms(rule, &[1, 7]), [0, 1], "{rule}");
        }
    }
}
