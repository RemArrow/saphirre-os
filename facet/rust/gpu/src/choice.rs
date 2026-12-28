// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which of several graphics cards draws.
use std::cmp::Reverse;

/// A graphics card, and how many displays it has a cable to.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Card {
    /// The processor pretends to be one.
    pub software: bool,
    /// The one of a laptop.
    pub internal: u32,
    /// No headsets.
    pub desktop: u32,
    pub displays: u32,
}

/// The first one of the best. The fewer pictures go from one card to another, the better.
pub fn best(cards: &[Card]) -> usize {
    let order = |card: &Card| (card.software, Reverse(card.internal), Reverse(card.desktop), Reverse(card.displays));
    (0..cards.len()).min_by_key(|&index| order(&cards[index])).unwrap_or(0)
}

/// A card that the kernel knows.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Found {
    /// It hangs on a cable, so it can be gone at any time.
    pub pluggable: bool,
    /// The computer has started with it.
    pub boot: bool,
}

/// The order in which to try the cards, because the first one becomes the most important one. The kernel can say of several that the
/// computer has started with them: then it's the last one of those, as ever.
pub fn order(cards: &[Found]) -> Vec<usize> {
    let mut order: Vec<_> = (0..cards.len()).collect();
    order.sort_by_key(|&i| match cards[i] {
        Found { pluggable: true, .. } => (2, i),
        Found { boot: true, .. } => (0, cards.len() - i),
        _ => (1, i),
    });
    order
}

/// Splits what somebody wrote into an environment variable: paths with `:` between them, and `\:` for one that has it in its name.
pub fn paths(text: &[u8], mut found: impl FnMut(&[u8])) {
    let mut path: Vec<u8> = Vec::new();
    for (i, &letter) in text.iter().enumerate() {
        if letter != b':' {
            path.push(letter);
        } else if i > 0 && text[i - 1] == b'\\' {
            path.pop();
            path.push(letter);
        } else if !path.is_empty() {
            found(&path);
            path.clear();
        }
    }
    if !path.is_empty() {
        found(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_with_the_displays() {
        let card = |software, internal, desktop, displays| Card { software, internal, desktop, displays };
        assert_eq!(best(&[]), 0);
        assert_eq!(best(&[card(true, 1, 1, 1), card(false, 0, 0, 0)]), 1);
        assert_eq!(best(&[card(false, 0, 2, 2), card(false, 1, 1, 1)]), 1);
        assert_eq!(best(&[card(false, 0, 1, 2), card(false, 0, 2, 2)]), 1);
        assert_eq!(best(&[card(false, 0, 1, 1), card(false, 0, 1, 2)]), 1);
        assert_eq!(best(&[card(true, 0, 0, 0), card(false, 0, 1, 1), card(false, 0, 1, 1)]), 1);
    }

    #[test]
    fn the_most_important_card() {
        let [plain, boot, usb] = [(false, false), (false, true), (true, false)].map(|(pluggable, boot)| Found { pluggable, boot });
        assert_eq!(order(&[usb, plain, boot, plain]), [2, 1, 3, 0]);
        assert_eq!(order(&[usb, Found { boot: true, ..usb }, plain]), [2, 0, 1]);
        assert_eq!(order(&[plain, boot, boot]), [2, 1, 0]);
        assert!(order(&[]).is_empty());
    }

    #[test]
    fn splitting_paths() {
        let split = |text: &str| {
            let mut list = Vec::new();
            paths(text.as_bytes(), |path| list.push(String::from_utf8(path.to_vec()).unwrap()));
            list
        };
        assert_eq!(split("/dev/dri/card1:/dev/dri/card0"), ["/dev/dri/card1", "/dev/dri/card0"]);
        assert_eq!(split("::/pci-0000\\:03\\:00.0:"), ["/pci-0000:03:00.0"]);
        assert_eq!(split("a\\::b"), ["a:", "b"]);
        assert!(split("").is_empty() && split(":").is_empty());
    }
}
