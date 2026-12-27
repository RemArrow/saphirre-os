// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which window of the last session a new X11 window is.

/// What a new window says about itself.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Newcomer {
    /// Its program takes part in the session, so it has a number there.
    pub id: bool,
    /// It has a name that is its own within the program.
    pub role: bool,
    pub command: bool,
}

/// What a saved window has in common with the new one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Saved {
    pub id: bool,
    pub role: bool,
    /// It had no role when it was saved.
    pub roleless: bool,
    pub class: bool,
    pub command: bool,
    pub kind: bool,
}

/// With a number in the session, only that and the role count, as the ICCCM suggests. Without, whatever looks the same has to do.
pub fn find(window: Newcomer, saved: &[Saved]) -> Option<usize> {
    saved.iter().position(|saved| saved.kind && match window {
        Newcomer { id: true, role: true, .. } => saved.id && saved.role,
        Newcomer { id: true, .. } => saved.id && saved.roleless && saved.class,
        Newcomer { command, .. } => saved.class && (saved.command || !command),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_for_oneself() {
        let all = Saved { id: true, role: true, roleless: true, class: true, command: true, kind: true };
        let (numbered, named) = (Newcomer { id: true, ..Default::default() }, Newcomer { id: true, role: true, command: true });
        assert_eq!(find(named, &[Saved { role: false, ..all }, Saved { id: false, ..all }, Saved { kind: false, ..all }, Saved { class: false, ..all }]), Some(3));
        assert_eq!(find(numbered, &[Saved { roleless: false, ..all }, Saved { class: false, ..all }, Saved { role: false, ..all }]), Some(2));
        let stranger = Newcomer { command: true, ..Default::default() };
        assert_eq!(find(stranger, &[Saved { command: false, ..all }, Saved { id: false, ..all }]), Some(1));
        assert_eq!(find(Newcomer::default(), &[Saved { kind: false, ..all }, Saved { command: false, ..all }]), Some(1));
        assert_eq!(find(named, &[]), None);
    }
}
