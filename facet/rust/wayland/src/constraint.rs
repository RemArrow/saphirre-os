// SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Programs that hold the pointer in one place, or keep it inside a part of their surface.

/// What is wrong with a wish to hold the pointer.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    None,
    /// A surface can hold the pointer only once.
    Taken,
    /// It lasts either once or until the program lets go, and this number means neither.
    Lifetime,
}

/// `still`: held in one place, not only kept inside. The two look at the mistakes in different orders, which only shows
/// when a program makes both at once.
pub fn refusal(still: bool, taken: bool, lifetime: u32) -> Refusal {
    let endless = !matches!(lifetime, 1 | 2);
    match (taken, endless) {
        (false, false) => Refusal::None,
        (true, false) => Refusal::Taken,
        (false, true) => Refusal::Lifetime,
        (true, true) if still => Refusal::Taken,
        (true, true) => Refusal::Lifetime,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_mistake() {
        for still in [false, true] {
            assert_eq!((refusal(still, false, 1), refusal(still, false, 2)), (Refusal::None, Refusal::None));
            assert_eq!(refusal(still, true, 1), Refusal::Taken);
            assert_eq!([0, 3, u32::MAX].map(|lifetime| refusal(still, false, lifetime)), [Refusal::Lifetime; 3]);
        }
    }

    #[test]
    fn both_mistakes() {
        assert_eq!(refusal(true, true, 0), Refusal::Taken);
        assert_eq!(refusal(false, true, 0), Refusal::Lifetime);
    }
}
