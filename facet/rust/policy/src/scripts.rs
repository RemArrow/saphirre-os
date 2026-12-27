// SPDX-FileCopyrightText: 2010 Rohan Prabhu <rohan@rohanprabhu.com>
// SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which scripts run, and which windows a script's list has.

/// What happens to an installed script when the settings are read.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Nothing,
    Unload,
    JavaScript,
    Qml,
}

/// `setting` is what the settings say about it, if they say anything. `kind` is its own word for what it's written in.
pub fn plan(setting: Option<&[u16]>, by_default: bool, kind: &[u16], is_loaded: bool) -> Plan {
    let load = if is(kind, "javascript") {
        Plan::JavaScript
    } else if is(kind, "declarativescript") {
        Plan::Qml
    } else {
        return Plan::Nothing;
    };
    if setting.map_or(by_default, is_yes) {
        load
    } else if is_loaded {
        Plan::Unload
    } else {
        Plan::Nothing
    }
}

fn is(text: &[u16], word: &str) -> bool { text.iter().copied().eq(word.encode_utf16()) }

/// Qt takes every text for a yes that isn't empty, `0` or `false`.
fn is_yes(text: &[u16]) -> bool {
    let is_false = || char::decode_utf16(text.iter().copied()).map(|letter| letter.map_or('?', |l| l.to_ascii_lowercase())).eq("false".chars());
    !(text.is_empty() || is(text, "0") || is_false())
}

/// What a filter asks for
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Filter {
    /// One bit for each of [`KINDS`], if it asks for any
    pub kinds: u32,
    pub has_kinds: bool,
    pub has_text: bool,
    pub minimized: bool,
}

/// A window and how it fits. It's everywhere if the filter doesn't ask for a place.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    /// As in `WindowType`
    pub kind: i32,
    pub is_client: bool,
    pub on_activity: bool,
    pub on_desktop: bool,
    pub on_screen: bool,
    pub has_text: bool,
    pub minimized: bool,
}

/// Normal windows, dialogs, panels, desktops, notifications and critical ones, as in `WindowType`
const KINDS: [i32; 6] = [0, 5, 2, 1, 13, 17];

impl Filter {
    pub fn accepts(&self, window: &Candidate) -> bool {
        // Windows of any other kind are in no list that asks for kinds.
        let kind = KINDS.iter().position(|kind| *kind == window.kind).map_or(0, |bit| 1 << bit);
        window.is_client
            && window.on_activity
            && window.on_desktop
            && window.on_screen
            && (!self.has_kinds || self.kinds & kind != 0)
            // Somebody who looks for a name finds minimized windows, too.
            && if self.has_text { window.has_text } else { self.minimized || !window.minimized }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    #[test]
    fn scripts() {
        let (javascript, qml) = (utf16("javascript"), utf16("declarativescript"));
        assert_eq!(plan(None, true, &javascript, false), Plan::JavaScript);
        assert_eq!(plan(None, false, &javascript, false), Plan::Nothing);
        assert_eq!(plan(Some(&utf16("true")), false, &qml, true), Plan::Qml);
        assert_eq!(plan(Some(&utf16("false")), true, &qml, true), Plan::Unload);
        assert_eq!(plan(Some(&utf16("false")), true, &utf16("Javascript"), true), Plan::Nothing);
        for (text, yes) in [("", false), ("0", false), ("False", false), ("00", true), ("no", true), ("false ", true)] {
            assert_eq!(is_yes(&utf16(text)), yes, "{text}");
        }
    }

    #[test]
    fn windows() {
        let all = Filter { kinds: 0, has_kinds: false, has_text: false, minimized: true };
        let window = Candidate { kind: 0, is_client: true, on_activity: true, on_desktop: true, on_screen: true, has_text: false, minimized: true };
        assert!(all.accepts(&window));
        for other in [Candidate { is_client: false, ..window }, Candidate { on_activity: false, ..window }, Candidate { on_desktop: false, ..window }, Candidate { on_screen: false, ..window }] {
            assert!(!all.accepts(&other));
        }
        assert!(!Filter { minimized: false, ..all }.accepts(&window));
        assert!(!Filter { has_text: true, ..all }.accepts(&window));
        assert!(Filter { has_text: true, minimized: false, ..all }.accepts(&Candidate { has_text: true, ..window }));
        let kinds = |kinds, kind| Filter { kinds, has_kinds: true, ..all }.accepts(&Candidate { kind, ..window });
        assert!(kinds(1, 0) && kinds(2, 5) && kinds(4, 2) && kinds(8, 1) && kinds(16, 13) && kinds(32, 17));
        assert!(!kinds(0, 0) && !kinds(63, 3) && !kinds(63, -1) && !kinds(1, 5));
    }
}
