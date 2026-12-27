// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The order of names in lists for people. Without a language Qt goes by the numbers of the letters, otherwise it asks ICU.
//! This knows what ICU does with everything that is on a keyboard with Latin letters. What languages do differently from
//! each other (in Swedish, ä comes after z) is left out.
use saphirre_kde::config::place;
use std::env;
use std::sync::LazyLock;

/// In this order. Capital letters count like small ones.
const SIGNS: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";
/// What a letter with something above or below stands for. Among themselves they are in this order.
const LETTERS: [(&str, &str); 23] = [
    ("a", "áàăâåäãąā"), ("ae", "æ"), ("c", "ćĉčċç"), ("d", "ďđ"), ("e", "éèĕêěëėęē"), ("g", "ğĝġģ"), ("h", "ĥħ"), ("i", "íìĭîïĩįī"), ("j", "ĵ"), ("k", "ķ"), ("l", "ĺľļł"), ("n", "ńňñņ"),
    ("o", "óòŏôöőõøō"), ("oe", "œ"), ("r", "ŕřŗ"), ("s", "śŝšşſ"), ("ss", "ß"), ("t", "ťţ"), ("u", "úùŭûůüűũųū"), ("w", "ŵ"), ("y", "ýŷÿ"), ("z", "źžż"), ("ij", "ĳ"),
];

/// Equal ones compare as equal here.
pub fn key(name: &str) -> (Vec<u32>, Vec<usize>) {
    static IS_PLAIN: LazyLock<bool> = LazyLock::new(|| {
        let set = ["LC_ALL", "LC_COLLATE", "LANG"].into_iter().find_map(|name| env::var(name).ok().filter(|v| !v.is_empty()));
        place(&set.unwrap_or_default()) == "C"
    });
    if *IS_PLAIN { (name.to_lowercase().encode_utf16().map(u32::from).collect(), Vec::new()) } else { by_language(name) }
}

fn by_language(name: &str) -> (Vec<u32>, Vec<usize>) {
    let (mut letters, mut marks) = (Vec::new(), Vec::new());
    for c in name.chars().flat_map(char::to_lowercase) {
        let found = LETTERS.iter().find_map(|(plain, all)| Some((*plain, all.chars().position(|a| a == c)? + 1)));
        let mut own = [0; 4];
        let (plain, mark) = found.unwrap_or((c.encode_utf8(&mut own), 0));
        for p in plain.chars() {
            letters.push(SIGNS.chars().position(|s| s == p).map_or(100 + u32::from(p), |n| n as u32));
            marks.push(mark);
        }
    }
    (letters, marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_people_expect() {
        let sorted = ["a b", "a_b", "a-b", "a1", "a10", "a2", "AB", "äb", "abc", "é", "ea", "straße", "strassen", "z", "ω"];
        assert!(sorted.is_sorted_by_key(|n| by_language(n)));
        assert_eq!(by_language("Breeze"), by_language("bREEZE"));
    }
}
