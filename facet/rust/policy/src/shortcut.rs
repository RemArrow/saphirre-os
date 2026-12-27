// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shortcuts that a window may have. A window rule can offer several, and the window gets the first free one:
//! `Meta+(ABC) - Alt+F1` is Meta+A, Meta+B, Meta+C or Alt+F1.

/// All of them in turn, in UTF-16 as Qt has it.
pub fn offered(text: &[u16]) -> Vec<Vec<u16>> {
    let mut all = Vec::new();
    for group in groups(text) {
        match choice(group) {
            Some((base, keys)) => all.extend(keys.iter().map(|key| [base, &[*key]].concat())),
            None => all.push(group.to_vec()),
        }
    }
    all
}

/// The parts between ` - `.
fn groups(text: &[u16]) -> Vec<&[u16]> {
    let between = b" - ".map(u16::from);
    let (mut all, mut rest) = (Vec::new(), text);
    while let Some(end) = rest.windows(3).position(|part| part == between) {
        all.push(&rest[..end]);
        rest = &rest[end + 3..];
    }
    all.push(rest);
    all
}

/// Takes `Meta+(ABC)` apart, into `Meta+` and the keys. It may be anywhere in the first line that has one.
fn choice(group: &[u16]) -> Option<(&[u16], &[u16])> {
    let [plus, open, close, newline] = b"+()\n".map(u16::from);
    group.split(|letter| *letter == newline).find_map(|line| {
        let end = line.iter().rposition(|letter| *letter == close)?;
        let start = line[..end].windows(2).rposition(|part| part == [plus, open])?;
        Some((&line[..=start], &line[start + 2..end]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<String> {
        offered(&text.encode_utf16().collect::<Vec<_>>()).iter().map(|one| String::from_utf16_lossy(one)).collect()
    }

    #[test]
    fn several_keys() {
        assert_eq!(all("Meta+(ABC) - Alt+F1"), ["Meta+A", "Meta+B", "Meta+C", "Alt+F1"]);
        assert_eq!(all("Meta+X"), ["Meta+X"]);
        assert_eq!(all("Meta+X,Meta+Y"), ["Meta+X,Meta+Y"]);
    }

    #[test]
    fn odd_ones() {
        assert_eq!(all(""), [""]);
        assert_eq!(all(" - "), ["", ""]);
        assert_eq!(all("A - - B"), ["A", "- B"]);
        assert_eq!(all("Meta+()"), [""; 0]);
        assert_eq!(all("Meta+(A"), ["Meta+(A"]);
        assert_eq!(all("(A)"), ["(A)"]);
        assert_eq!(all("Meta+(A)+(B)C"), ["Meta+(A)+B"]);
        assert_eq!(all("Meta+())"), ["Meta+)"]);
        assert_eq!(all("Meta+)("), ["Meta+)("]);
        assert_eq!(all("x\nMeta+(A)\nAlt+(B)"), ["Meta+A"]);
    }
}
