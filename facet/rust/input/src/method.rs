// SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2017 Martin Flöser <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 Kristen McWilliam <kristen@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The on-screen keyboard: when it comes up, the room it takes, and what goes between its program and a text field.
use facet_geometry::Rect;

/// Which ways to a text field are open. A program can use both versions of the protocol at once. The internal one is for
/// windows of the compositor itself.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Fields {
    pub v2: bool,
    pub v3: bool,
    pub internal: bool,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Focus {
    /// The program could have text fields for the keyboard.
    pub supports: bool,
    /// One of them has the focus.
    pub active: bool,
}

/// What has changed for the keyboard's program.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Update {
    /// It gets to know everything about the text field.
    Adopt,
    Surrounding,
    Content,
}

/// What the keyboard's program is told, and from which of the fields.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    End,
    Surrounding2, Surrounding3, SurroundingInternal, NoSurrounding,
    Language2, Content2, Content3,
    /// Plain letters, because we don't get more than that to a program without a text field, as key presses.
    Latin,
    /// With the next serial number.
    Commit,
}

/// What a text field is told.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Action {
    #[default]
    End,
    Commit2, Cursor2, Clear2,
    Clear3, Commit3, Done3,
    ClearInternal, CommitInternal,
    /// There is no field. Whoever has the focus gets the text as key presses.
    Keys,
    Preedit2, Preedit3, PreeditInternal,
    Delete2, Delete3, DeleteInternal,
}

/// The first and last number are the selection in a text that isn't final, or how much to delete before and after the
/// cursor.
#[repr(C)]
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub order: [Action; 4],
    pub first: u32,
    pub last: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// For version 3, or 0.
    pub hint: u32,
    pub end: u32,
    /// Older programs only know a selection, so this range counts for one.
    pub highlight: bool,
}

impl Fields {
    pub fn focus(self, supports2: bool, supports3: bool) -> Focus {
        Focus { supports: self.internal || supports2 || supports3, active: self.internal || supports2 && self.v2 || supports3 && self.v3 }
    }

    /// The first open field counts, except that a new kind of content is reported for both versions.
    pub fn update(self, what: Update) -> [Message; 4] {
        use Message::*;
        let surrounding = match self {
            Fields { v2: true, .. } => Surrounding2,
            Fields { v3: true, .. } => Surrounding3,
            Fields { internal: true, .. } => SurroundingInternal,
            _ => NoSurrounding,
        };
        match what {
            Update::Adopt if self.v2 => [surrounding, Language2, Content2, Commit],
            Update::Adopt => [surrounding, if self.v3 { Content3 } else { Latin }, Commit, End],
            Update::Surrounding if surrounding == NoSurrounding => [End; 4],
            Update::Surrounding => [surrounding, End, End, End],
            Update::Content => match (self.v2, self.v3) {
                (true, true) => [Content2, Content3, End, End],
                (true, false) => [Content2, End, End, End],
                (false, true) => [Content3, End, End, End],
                (false, false) => [End; 4],
            },
        }
    }

    /// Where the cursor is on the screen. Unlike everywhere else, version 3 comes first.
    pub fn cursor(self, v2: Rect<f64>, v3: Rect<f64>, window: Rect<f64>) -> Rect<f64> {
        let local = if self.v3 { v3 } else if self.v2 { v2 } else { Rect::default() };
        local.translated(window.left, window.top)
    }

    /// The styles of version 1, which the keyboard's program speaks, as hints of version 3.
    pub fn style(self, index: u32, length: u32, style: u32) -> Style {
        let hint = match style {
            2 => 4, // active is a prefix
            3 => 5, // inactive is a suffix
            4 => 3, // a highlight is a prediction
            5 => 1, // underlined is the whole text
            6 => 2, // a selection
            7 => 7, // incorrect is an error in composing
            _ => 0,
        };
        Style { hint: if self.v3 { hint } else { 0 }, end: index.wrapping_add(length), highlight: self.v3 && matches!(style, 4 | 6) }
    }

    /// Only one field gets a finished text.
    pub fn commit(self) -> Changes {
        use Action::*;
        let order = match self {
            Fields { v2: true, .. } => [Commit2, Cursor2, Clear2, End],
            Fields { v3: true, .. } => [Clear3, Commit3, Done3, End],
            Fields { internal: true, .. } => [ClearInternal, CommitInternal, End, End],
            _ => [Keys, End, End, End],
        };
        Changes { order, ..Changes::default() }
    }

    /// In version 1 the range starts anywhere, counted from the cursor. Later versions only know how much goes before
    /// and after the cursor, so nothing happens if the range doesn't touch it.
    pub fn delete(self, index: i32, length: u32) -> Changes {
        let before = index.unsigned_abs();
        if index > 0 || before > length {
            return Changes::default();
        }
        Changes { order: self.all(Action::Delete2, Action::Delete3, Action::DeleteInternal), first: before, last: length - before }
    }

    /// A text that isn't final yet, in every open field. Puts the ranges in order.
    pub fn preedit(self, cursor: i32, empty: bool, ranges: &mut [[u32; 2]]) -> Changes {
        let first = if self.v3 && !empty { cursor.max(0) as u32 } else { 0 };
        let last = if self.v3 && !empty { selection(first, ranges) } else { 0 };
        Changes { order: self.all(Action::Preedit2, Action::Preedit3, Action::PreeditInternal), first, last }
    }

    fn all(self, two: Action, three: Action, internal: Action) -> [Action; 4] {
        use Action::{Done3, End};
        let last = if self.internal { internal } else { End };
        match (self.v2, self.v3) {
            (true, true) => [two, three, Done3, last],
            (true, false) => [two, last, End, End],
            (false, true) => [three, Done3, last, End],
            (false, false) => [last, End, End, End],
        }
    }
}

/// Where the selection ends that starts at the cursor. The ranges have to follow each other without a gap, otherwise
/// nothing is selected.
fn selection(cursor: u32, ranges: &mut [[u32; 2]]) -> u32 {
    ranges.sort_unstable();
    let Some((&[start, mut end], rest)) = ranges.split_first() else { return cursor };
    if start != cursor {
        return cursor;
    }
    for &[left, right] in rest {
        if left > end {
            return cursor;
        }
        end = end.max(right);
    }
    end
}

/// Where a key goes that the keyboard's program sends as a symbol.
#[repr(u8)]
#[derive(Debug, PartialEq)]
pub enum Symbol {
    Nowhere,
    /// Version 2 has messages for this.
    Press, Release,
    /// Effects have the keyboard for themselves.
    Effects,
    /// The window with the focus gets a press and a release.
    Window,
}

/// `state` is 0 for a key that is let go, 1 for a press and 2 for repeating.
pub fn symbol(state: i32, v2: bool, effects: bool) -> Symbol {
    match state {
        0 if v2 => Symbol::Release,
        _ if v2 => Symbol::Press,
        _ if effects => Symbol::Effects,
        1 => Symbol::Window,
        _ => Symbol::Nowhere,
    }
}

/// How often the keyboard's program repeats a key that is held. Not at all if we do that for the program with the focus.
pub fn repeat(rate: i32, focused: bool, by_us: bool) -> i32 { if focused && !by_us { rate } else { 0 } }

/// Whether the keyboard comes up by itself, by the setting and by what was used last: only for a finger or a pen,
/// and not after a real key or the mouse, unless the setting says always. Unknown numbers mean always, too.
pub fn automatic(setting: i32, touch: bool, pen: bool) -> bool {
    match setting {
        0 => false,
        1 => touch || pen,
        _ => true,
    }
}

/// The window of the keyboard's program.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    Missing = -1,
    /// It hasn't said yet what it is.
    New,
    Keyboard,
    /// Suggestions next to the cursor.
    Suggestions,
}

impl Panel {
    /// Whether it may be seen. Suggestions always may. The keyboard has to be allowed once, by a finger, a pen or a
    /// program that insists, and asked for.
    pub fn wanted(self, allowed: bool, requested: bool) -> bool { self == Panel::Suggestions || self == Panel::Keyboard && allowed && requested }

    pub fn room(self, shown: bool, ready: bool) -> Room {
        let docked = matches!(self, Panel::New | Panel::Keyboard);
        Room { visible: self == Panel::Keyboard && shown && ready, taken: docked && shown, docked }
    }
}

/// What the window with the text field has to know about the keyboard.
#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Room {
    /// What others are told. New windows and suggestions are no visible keyboard.
    pub visible: bool,
    /// Windows make room for it.
    pub taken: bool,
    /// It has a place at the edge of the screen, even while it's hidden. Version 2 hears how much of the window is there.
    pub docked: bool,
}

/// The part of the window below the keyboard, counted from the window's corner. Even an empty part moves there.
pub fn covered(window: Rect<f64>, panel: Rect<f64>, buffer: Rect<f64>) -> Rect<f64> {
    let part = window.intersected(&panel);
    let (x, y) = (part.left - buffer.left, part.top - buffer.top);
    // Rounded like Qt's moveTo.
    Rect::new(x, y, part.right + (x - part.left), part.bottom + (y - part.top))
}

#[repr(u8)]
#[derive(Debug, PartialEq)]
pub enum Reaction {
    Nothing, Adopt, Reset,
}

/// What follows when a field of version 2 says that it has changed, by the reason that it gives. Unknown reasons do
/// nothing.
pub fn changed(reason: u32) -> Reaction {
    match reason {
        1 | 3 => Reaction::Adopt, // everything again, after the focus or the field in the window has changed
        2 => Reaction::Reset,
        _ => Reaction::Nothing,
    }
}

/// After that long without a crash, the keyboard's program starts over with a clean record.
pub const QUIET_MS: i32 = 20_000;

/// Whether the keyboard's program is started again after a crash. The fifth is one too many.
pub fn restart(crashes: &mut u32) -> bool {
    *crashes = crashes.wrapping_add(1);
    *crashes < 5
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Fields = Fields { v2: false, v3: false, internal: false };
    const TWO: Fields = Fields { v2: true, ..NONE };
    const THREE: Fields = Fields { v3: true, ..NONE };
    const INTERNAL: Fields = Fields { internal: true, ..NONE };
    const ALL: Fields = Fields { v2: true, v3: true, internal: true };

    #[test]
    fn who_has_the_focus() {
        assert_eq!(NONE.focus(true, true), Focus { supports: true, active: false });
        assert_eq!(TWO.focus(true, false), Focus { supports: true, active: true });
        // The field belongs to another program
        assert_eq!(TWO.focus(false, true), Focus { supports: true, active: false });
        assert_eq!(THREE.focus(false, true), Focus { supports: true, active: true });
        assert_eq!(ALL.focus(false, false), Focus { supports: true, active: true });
        assert_eq!(NONE.focus(false, false), Focus { supports: false, active: false });
    }

    #[test]
    fn the_program_hears_about_the_field() {
        use Message::*;
        assert_eq!(ALL.update(Update::Adopt), [Surrounding2, Language2, Content2, Commit]);
        assert_eq!(THREE.update(Update::Adopt), [Surrounding3, Content3, Commit, End]);
        assert_eq!(INTERNAL.update(Update::Adopt), [SurroundingInternal, Latin, Commit, End]);
        assert_eq!(NONE.update(Update::Adopt), [NoSurrounding, Latin, Commit, End]);
        assert_eq!(ALL.update(Update::Surrounding), [Surrounding2, End, End, End]);
        assert_eq!(INTERNAL.update(Update::Surrounding), [SurroundingInternal, End, End, End]);
        assert_eq!(NONE.update(Update::Surrounding), [End; 4]);
        assert_eq!(ALL.update(Update::Content), [Content2, Content3, End, End]);
        assert_eq!(THREE.update(Update::Content), [Content3, End, End, End]);
        assert_eq!(INTERNAL.update(Update::Content), [End; 4]);
    }

    #[test]
    fn cursor_on_the_screen() {
        let (two, three, window) = (Rect::new(1., 2., 3., 4.), Rect::new(5., 6., 7., 8.), Rect::new(100., 200., 900., 800.));
        assert_eq!(ALL.cursor(two, three, window), Rect::new(105., 206., 107., 208.));
        assert_eq!(TWO.cursor(two, three, window), Rect::new(101., 202., 103., 204.));
        assert_eq!(INTERNAL.cursor(two, three, window), Rect::new(100., 200., 100., 200.));
    }

    #[test]
    fn selection_without_a_gap() {
        let range = |cursor, ranges: &mut [[u32; 2]]| {
            let changes = THREE.preedit(cursor, false, ranges);
            (changes.first, changes.last)
        };
        assert_eq!(range(2, &mut [[4, 7], [2, 5], [7, 9]]), (2, 9));
        assert_eq!(range(2, &mut [[3, 4], [2, 8]]), (2, 8));
        assert_eq!(range(2, &mut [[4, 7], [2, 3]]), (2, 2));
        assert_eq!(range(3, &mut [[2, 5]]), (3, 3));
        assert_eq!(range(-1, &mut [[0, 4]]), (0, 4));
        assert_eq!(range(6, &mut []), (6, 6));
        assert_eq!(THREE.preedit(7, true, &mut [[7, 8]]), Changes { order: [Action::Preedit3, Action::Done3, Action::End, Action::End], first: 0, last: 0 });
        assert_eq!(TWO.preedit(7, false, &mut [[7, 8]]).last, 0);
    }

    #[test]
    fn styles() {
        assert_eq!(THREE.style(u32::MAX, 4, 6), Style { hint: 2, end: 3, highlight: true });
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8].map(|style| THREE.style(0, 2, style).hint), [0, 0, 4, 5, 3, 1, 2, 7, 0]);
        assert!(THREE.style(0, 2, 4).highlight && !THREE.style(0, 2, 7).highlight);
        assert_eq!(TWO.style(3, 2, 6), Style { hint: 0, end: 5, highlight: false });
    }

    #[test]
    fn commit_once_and_delete_everywhere() {
        use Action::*;
        assert_eq!(ALL.commit().order, [Commit2, Cursor2, Clear2, End]);
        assert_eq!(THREE.commit().order, [Clear3, Commit3, Done3, End]);
        assert_eq!(INTERNAL.commit().order, [ClearInternal, CommitInternal, End, End]);
        assert_eq!(NONE.commit().order, [Keys, End, End, End]);
        assert_eq!(ALL.delete(-3, 5), Changes { order: [Delete2, Delete3, Done3, DeleteInternal], first: 3, last: 2 });
        assert_eq!(TWO.delete(0, 0), Changes { order: [Delete2, End, End, End], first: 0, last: 0 });
        assert_eq!(THREE.delete(-3, 3).last, 0);
        // Away from the cursor
        assert_eq!(ALL.delete(-3, 2), Changes::default());
        assert_eq!(ALL.delete(1, 4), Changes::default());
        let most = ALL.delete(i32::MIN, u32::MAX);
        assert_eq!((most.first, most.last), (1 << 31, i32::MAX as u32));
    }

    #[test]
    fn keys() {
        assert_eq!([0, 1, 2].map(|state| symbol(state, true, true)), [Symbol::Release, Symbol::Press, Symbol::Press]);
        assert_eq!([0, 1, 2].map(|state| symbol(state, false, true)), [Symbol::Effects, Symbol::Effects, Symbol::Effects]);
        assert_eq!([0, 1, 2].map(|state| symbol(state, false, false)), [Symbol::Nowhere, Symbol::Window, Symbol::Nowhere]);
        assert_eq!([repeat(25, true, false), repeat(25, true, true), repeat(25, false, false)], [25, 0, 0]);
    }

    #[test]
    fn coming_up() {
        assert!(automatic(1, true, false) && automatic(1, false, true));
        assert!(!automatic(1, false, false) && !automatic(0, true, true));
        assert!(automatic(2, false, false) && automatic(-1, false, false));
        assert!(Panel::Keyboard.wanted(true, true));
        assert!(!Panel::Keyboard.wanted(false, true) && !Panel::Keyboard.wanted(true, false));
        assert!(Panel::Suggestions.wanted(false, false));
        assert!(!Panel::New.wanted(true, true) && !Panel::Missing.wanted(true, true));
    }

    #[test]
    fn room_for_the_keyboard() {
        assert_eq!(Panel::Keyboard.room(true, true), Room { visible: true, taken: true, docked: true });
        assert_eq!(Panel::Keyboard.room(true, false), Room { visible: false, taken: true, docked: true });
        assert_eq!(Panel::Keyboard.room(false, true), Room { visible: false, taken: false, docked: true });
        assert_eq!(Panel::New.room(true, true), Room { visible: false, taken: true, docked: true });
        for panel in [Panel::Suggestions, Panel::Missing] {
            assert_eq!(panel.room(true, true), Room { visible: false, taken: false, docked: false });
        }
        let window = Rect::new(100., 50., 900., 650.);
        assert_eq!(covered(window, Rect::new(0., 500., 1000., 700.), window), Rect::new(0., 450., 800., 600.));
        assert_eq!(covered(window, Rect::new(0., 700., 1000., 900.), window), Rect::new(-100., -50., -100., -50.));
    }

    #[test]
    fn reasons_and_crashes() {
        use Reaction::*;
        assert_eq!([0, 1, 2, 3, 4].map(changed), [Nothing, Adopt, Reset, Adopt, Nothing]);
        let mut count = 0;
        assert_eq!([(); 6].map(|()| restart(&mut count)), [true, true, true, true, false, false]);
    }
}
