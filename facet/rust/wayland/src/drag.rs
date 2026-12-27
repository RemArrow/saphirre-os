// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens to something that is dragged from one program to another. Actions are the bits of `DnDAction`.
pub const COPY: u32 = 1;
pub const MOVE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Wishes {
    /// What the program that it comes from allows, and the one where it goes.
    pub source: u32,
    pub target: u32,
    /// The one that the target likes best, or 0.
    pub preferred: u32,
    /// The source insists on `exclusive`.
    pub insists: bool,
    pub exclusive: u32,
    pub control: bool,
    pub shift: bool,
}

/// The one action that it comes to, or 0.
pub fn action(wishes: &Wishes) -> u32 {
    let both = wishes.source & wishes.target;
    let within = |all: u32, action: u32| if all & action == action { action } else { 0 };
    if wishes.insists {
        return within(both, wishes.exclusive);
    }
    let keys = [(wishes.control, COPY), (wishes.shift, MOVE)];
    if let Some(key) = keys.iter().find(|(pressed, action)| *pressed && both & action != 0) {
        return key.1;
    }
    match within(wishes.source, wishes.preferred) {
        0 => both.isolate_lowest_one(), // copy before move before ask
        preferred => preferred,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ASK: u32 = 4;

    #[test]
    fn one_for_both() {
        let all = Wishes { source: 7, target: 7, ..Wishes::default() };
        assert_eq!(action(&all), COPY);
        assert_eq!(action(&Wishes { source: MOVE | ASK, ..all }), MOVE);
        assert_eq!(action(&Wishes { source: MOVE, target: COPY, ..all }), 0);
        assert_eq!(action(&Wishes { preferred: ASK, ..all }), ASK);
        // The source can't do what the target would like.
        assert_eq!(action(&Wishes { source: 3, preferred: ASK, ..all }), COPY);
    }

    #[test]
    fn keys_come_first() {
        let all = Wishes { source: 7, target: 7, preferred: ASK, ..Wishes::default() };
        assert_eq!(action(&Wishes { shift: true, ..all }), MOVE);
        assert_eq!(action(&Wishes { shift: true, control: true, ..all }), COPY);
        assert_eq!(action(&Wishes { shift: true, control: true, target: MOVE, ..all }), MOVE);
        assert_eq!(action(&Wishes { shift: true, target: COPY, ..all }), ASK);
    }

    #[test]
    fn insisting() {
        let all = Wishes { source: 7, target: 7, insists: true, control: true, ..Wishes::default() };
        assert_eq!(action(&Wishes { exclusive: MOVE, ..all }), MOVE);
        assert_eq!(action(&Wishes { exclusive: MOVE, target: COPY, ..all }), 0);
        assert_eq!(action(&all), 0);
    }
}
