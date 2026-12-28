// SPDX-FileCopyrightText: 2004 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What people want for certain windows: which windows a rule is for, which of several rules decides, and for how long.
//! The page in System Settings takes names and numbers from here, too.

use std::ffi::CStr;

/// How strongly a rule wants something. The settings file has the same numbers. Others count as `APPLY`, and negative ones as
/// `LEAVE`.
pub mod strength {
    pub const UNUSED: i32 = 0;
    /// The window may do what it likes, and no other rule may say anything either.
    pub const LEAVE: i32 = 1;
    pub const FORCE: i32 = 2;
    /// Only when the window appears.
    pub const APPLY: i32 = 3;
    /// Like `APPLY`, and what the window has at the end is what the rule wants from then on.
    pub const REMEMBER: i32 = 4;
    /// Once and at once.
    pub const NOW: i32 = 5;
    /// Until the window is gone.
    pub const FORCE_FOR_NOW: i32 = 6;
}
use strength::*;

/// Everything that a rule can decide has a place in its list of strengths, first what it can only force or leave alone.
pub const ONLY_FORCED: usize = 14;
/// How strongly it can want those.
pub const FORCING: [i32; 3] = [FORCE, FORCE_FOR_NOW, LEAVE];
pub const COLOURS: usize = 5;
pub const SIZE: usize = 15;
pub const SUBJECTS: usize = 33;
/// What the settings file calls them. With `rule` after it, a name stands for the strength.
#[rustfmt::skip]
pub const NAMES: [&CStr; SUBJECTS] = [
    c"placement", c"minsize", c"maxsize", c"opacityactive", c"opacityinactive", c"decocolor", c"fsplevel", c"fpplevel", c"acceptfocus", c"closeable",
    c"disableglobalshortcuts", c"layer", c"adaptivesync", c"tearing",
    c"position", c"size", c"ignoregeometry", c"desktops", c"screen", c"activity", c"maximizevert", c"maximizehoriz", c"minimize", c"skiptaskbar",
    c"skippager", c"skipswitcher", c"above", c"below", c"fullscreen", c"decorationpolicy", c"shortcut", c"desktopfile", c"excludefromcapture",
];

/// Rules know a kind of window by its bit. Windows that don't say what they are count as normal ones.
pub fn kind_bit(kind: i32) -> u32 {
    match kind {
        -1 => 1,
        0..=18 => 1 << kind,
        _ => 0,
    }
}

/// Makes sense of what the settings file says.
pub fn tidy(strengths: &mut [i32; SUBJECTS], no_colours: bool, no_size: bool) {
    for strength in &mut strengths[..ONLY_FORCED] {
        if !FORCING.contains(strength) {
            *strength = UNUSED;
        }
    }
    if no_colours {
        strengths[COLOURS] = UNUSED;
    }
    // A rule that remembers the size has none before the first window is gone.
    if no_size && strengths[SIZE] != REMEMBER {
        strengths[SIZE] = UNUSED;
    }
}

/// Forgets what was only for once, and with the window also what was only for as long as it is there. Says if there was any.
pub fn spend(strengths: &mut [i32], gone: bool) -> bool {
    let mut spent = false;
    for strength in strengths {
        if *strength == NOW || gone && *strength == FORCE_FOR_NOW {
            (*strength, spent) = (UNUSED, true);
        }
    }
    spent
}

/// Whether a rule that wants something this strongly gets it, now or because the window is new.
fn wins(strength: i32, new: bool) -> bool { matches!(strength, FORCE | NOW | FORCE_FOR_NOW) || new && strength > LEAVE }

/// Which rule for a window decides, if one does. The first one that says anything ends the search, also if it doesn't apply.
pub fn decisive(strengths: &[i32], new: bool) -> Option<usize> {
    strengths.iter().position(|strength| *strength != UNUSED).filter(|rule| wins(strengths[*rule], new))
}

/// What a rule says about how much one sees of a window while people use it, or while they don't.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Opacity {
    pub strength: i32,
    /// For the other one of the two.
    pub other: i32,
    pub percent: i32,
}

/// Who wants only one of the two wants the window solid in the other case.
pub fn opacity(rules: &[Opacity], own: f64) -> f64 {
    let Some(rule) = rules.iter().find(|rule| rule.strength != UNUSED || rule.other != UNUSED) else { return own };
    if wins(rule.strength, false) {
        f64::from(rule.percent) / 100.0
    } else if wins(rule.other, false) {
        1.0
    } else {
        own
    }
}

/// What a rule asks of one of a window's texts.
#[derive(Clone, Copy, Debug)]
pub struct Pattern<'a> {
    pub text: &'a [u16],
    /// 0 for nothing, 1 for exactly this text, 2 for this text somewhere, 3 for a regular expression
    pub how: u32,
}

/// Whether a regular expression is found in a text. Qt knows those that people write into their rules.
pub type Finds<'a> = &'a dyn Fn(&[u16], &[u16]) -> bool;

impl Pattern<'_> {
    fn fits(&self, text: &[u16], finds: Finds) -> bool {
        match self.how {
            1 => text == self.text,
            2 => self.text.is_empty() || text.windows(self.text.len()).any(|part| part == self.text),
            3 => finds(self.text, text),
            _ => true,
        }
    }
}

/// Which windows a rule is for.
#[derive(Clone, Copy, Debug)]
pub struct Rule<'a> {
    pub enabled: bool,
    /// One bit for each kind of window, or all
    pub kinds: u32,
    pub class: Pattern<'a>,
    /// Whether the name comes before the class
    pub with_name: bool,
    pub role: Pattern<'a>,
    pub machine: Pattern<'a>,
    pub title: Pattern<'a>,
    pub tag: Pattern<'a>,
    /// Whether the window has to belong to another one, or mustn't
    pub parent: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    pub kind: i32,
    pub name: &'a [u16],
    pub class: &'a [u16],
    pub role: &'a [u16],
    pub machine: &'a [u16],
    /// Whether that is this computer
    pub local: bool,
    pub title: &'a [u16],
    pub tag: &'a [u16],
    pub has_parent: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub fits: bool,
    /// The title matters, so another one can change the answer.
    pub by_title: bool,
}

impl Rule<'_> {
    fn fits_kind(&self, kind: i32) -> bool { self.kinds == u32::MAX || self.kinds & kind_bit(kind) != 0 }

    fn fits_class(&self, window: &Window, finds: Finds) -> bool {
        if self.with_name && self.class.how != 0 {
            self.class.fits(&[window.name, window.class].join(&u16::from(b' ')), finds)
        } else {
            self.class.fits(window.class, finds)
        }
    }

    /// This computer has two names.
    fn fits_machine(&self, window: &Window, finds: Finds) -> bool {
        window.local && self.machine.fits(&b"localhost".map(u16::from), finds) || self.machine.fits(window.machine, finds)
    }

    pub fn fits(&self, window: &Window, finds: Finds) -> Match {
        if !(self.enabled && self.fits_kind(window.kind) && self.fits_class(window, finds) && self.role.fits(window.role, finds) && self.fits_machine(window, finds)) {
            return Match { fits: false, by_title: false };
        }
        let fits = self.title.fits(window.title, finds) && self.tag.fits(window.tag, finds) && self.parent.is_none_or(|parent| parent == window.has_parent);
        Match { fits, by_title: self.title.how != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_decides() {
        assert_eq!(decisive(&[], true), None);
        assert_eq!(decisive(&[UNUSED, UNUSED, FORCE, FORCE], false), Some(2));
        // Somebody who wants to leave a window alone keeps other rules away.
        assert_eq!(decisive(&[UNUSED, LEAVE, FORCE], true), None);
        // So does somebody who only cares about new windows.
        assert_eq!(decisive(&[APPLY, FORCE], false), None);
        assert_eq!(decisive(&[REMEMBER, FORCE], true), Some(0));
        assert_eq!(decisive(&[NOW], false), Some(0));
        assert_eq!(decisive(&[99], false), None);
        assert_eq!(decisive(&[99], true), Some(0));
        assert_eq!(decisive(&[-1, FORCE], true), None);
    }

    #[test]
    fn how_solid() {
        let rule = |strength, other, percent| Opacity { strength, other, percent };
        assert_eq!(opacity(&[], 0.4), 0.4);
        assert_eq!(opacity(&[rule(UNUSED, UNUSED, 10), rule(FORCE, UNUSED, 70)], 0.4), 0.7);
        assert_eq!(opacity(&[rule(UNUSED, FORCE, 10), rule(FORCE, UNUSED, 70)], 0.4), 1.0);
        assert_eq!(opacity(&[rule(LEAVE, UNUSED, 10), rule(FORCE, UNUSED, 70)], 0.4), 0.4);
        assert_eq!(opacity(&[rule(LEAVE, FORCE_FOR_NOW, 10)], 0.4), 1.0);
    }

    #[test]
    fn what_ends() {
        let mut strengths = [NOW, FORCE_FOR_NOW, FORCE, REMEMBER];
        assert!(spend(&mut strengths, false));
        assert_eq!(strengths, [UNUSED, FORCE_FOR_NOW, FORCE, REMEMBER]);
        assert!(!spend(&mut strengths, false));
        assert!(spend(&mut strengths, true));
        assert_eq!(strengths, [UNUSED, UNUSED, FORCE, REMEMBER]);
    }

    #[test]
    fn tidy_strengths() {
        let mut strengths = [REMEMBER; SUBJECTS];
        strengths[0] = FORCE_FOR_NOW;
        strengths[COLOURS] = FORCE;
        tidy(&mut strengths, false, true);
        assert_eq!((strengths[0], strengths[1], strengths[COLOURS], strengths[SIZE]), (FORCE_FOR_NOW, UNUSED, FORCE, REMEMBER));
        strengths[SIZE] = FORCE;
        tidy(&mut strengths, true, false);
        assert_eq!((strengths[COLOURS], strengths[SIZE]), (UNUSED, FORCE));
        tidy(&mut strengths, true, true);
        assert_eq!(strengths[SIZE], UNUSED);
        assert_eq!(strengths[ONLY_FORCED], REMEMBER);
    }

    #[test]
    fn which_windows() {
        let texts = ["", "mail", "org.kde.mail", "Inbox", "localhost", "box", "mail org.kde.mail"].map(|text| text.encode_utf16().collect::<Vec<u16>>());
        let [none, mail, class, inbox, localhost, computer, both] = &texts;
        let any = Pattern { text: none, how: 0 };
        let exactly = |text| Pattern { text, how: 1 };
        let window = Window { kind: -1, name: mail, class, role: none, machine: computer, local: true, title: inbox, tag: none, has_parent: false };
        let rule = Rule { enabled: true, kinds: u32::MAX, class: exactly(class), with_name: false, role: any, machine: any, title: any, tag: any, parent: None };
        let fits = |rule: Rule| rule.fits(&window, &|expression, text| expression.len() == text.len());
        let (yes, no) = (Match { fits: true, by_title: false }, Match { fits: false, by_title: false });
        assert_eq!(fits(rule), yes);
        assert_eq!(fits(Rule { enabled: false, ..rule }), no);
        assert_eq!(fits(Rule { with_name: true, ..rule }), no);
        assert_eq!(fits(Rule { with_name: true, class: exactly(both), ..rule }), yes);
        assert_eq!(fits(Rule { class: Pattern { text: mail, how: 2 }, ..rule }), yes);
        assert_eq!(fits(Rule { class: Pattern { text: both, how: 2 }, ..rule }), no);
        assert_eq!(fits(Rule { class: Pattern { text: none, how: 2 }, ..rule }), yes);
        assert_eq!(fits(Rule { machine: exactly(localhost), ..rule }), yes);
        assert_eq!(fits(Rule { machine: exactly(computer), ..rule }), yes);
        assert_eq!(fits(Rule { machine: exactly(mail), ..rule }), no);
        assert_eq!(fits(Rule { title: exactly(mail), ..rule }), Match { fits: false, by_title: true });
        assert_eq!(fits(Rule { title: Pattern { text: inbox, how: 3 }, ..rule }), Match { fits: true, by_title: true });
        // The title doesn't matter as long as something else is wrong.
        assert_eq!(fits(Rule { title: exactly(mail), role: exactly(mail), ..rule }), no);
        assert_eq!(fits(Rule { kinds: 1, ..rule }), yes);
        assert_eq!(fits(Rule { kinds: !1, ..rule }), no);
        assert_eq!(fits(Rule { parent: Some(true), ..rule }), no);
        assert_eq!(fits(Rule { parent: Some(false), ..rule }), yes);
    }
}
