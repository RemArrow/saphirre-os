// SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody finds who types into the search field: windows and desktops, and what to do with them. Texts are UTF-16.

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How { Starts, Ends, Has }

/// Qt's way to compare texts, for which small letters and capital ones are the same.
pub trait Compare {
    fn matches(&self, text: &[u16], how: How, part: &[u16]) -> bool;
    /// The number that a text says, or 0.
    fn number(&self, text: &[u16]) -> u32;
}

/// What can be done with a window. The last one is for desktops, and the numbers are in the answers that others send back.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action { Activate, Close, Minimize, Maximize, FullScreen, Shade, KeepAbove, KeepBelow, GoToDesktop }

/// The words that mean something, in the language of whoever types.
#[repr(usize)]
#[derive(Clone, Copy)]
enum Word { Window = 10, Name, App, Desktop }
pub const WORDS: usize = 14;
/// What the first words do, and the order in which to look for them.
const ACTIONS: [Action; Word::Window as usize] = [
    Action::Activate, Action::Close, Action::Minimize, Action::Minimize, Action::Maximize, Action::Maximize, Action::FullScreen, Action::Shade,
    Action::KeepAbove, Action::KeepBelow,
];

pub struct Window<'a> {
    pub title: &'a [u16],
    pub app: &'a [u16],
    /// A bit for each action that it allows
    pub allows: u32,
    /// A bit for each desktop that it is on
    pub desktops: u64,
}

impl Window<'_> {
    fn allows(&self, action: Action) -> bool { self.allows >> action as u32 & 1 != 0 }
    fn is_on(&self, desktop: usize) -> bool { desktop < 64 && self.desktops >> desktop & 1 != 0 }
}

pub struct Desktop<'a> {
    pub name: &'a [u16],
    pub number: u32,
}

/// A window, or a desktop if that is where to go
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub action: Action,
    /// Whether it is one of the best, which are above everything that others find.
    pub is_best: bool,
    pub place: usize,
    pub relevance: f64,
}

/// What to do is the last word. As in the original, it stays in the text if there is nothing before it, or if it is there
/// only with other capitals.
fn split_action<'a>(term: &'a [u16], words: &[&[u16]; WORDS], qt: &impl Compare) -> (Action, &'a [u16]) {
    let Some((action, word)) = ACTIONS.into_iter().zip(words).find(|(_, word)| qt.matches(term, How::Ends, word)) else {
        return (Action::Activate, term);
    };
    let begin = if word.is_empty() { Some(term.len()) } else { term.windows(word.len()).rposition(|part| part == *word) };
    (action, &term[..begin.and_then(|at| at.checked_sub(1)).unwrap_or(term.len())])
}

const SPACE: u16 = b' ' as u16;
const EQUALS: u16 = b'=' as u16;

/// Which windows somebody wants to see
#[derive(Default)]
struct Wish<'a> {
    title: &'a [u16],
    app: &'a [u16],
    desktop: Option<usize>,
}

impl<'a> Wish<'a> {
    fn new(term: &'a [u16], words: &[&[u16]; WORDS], desktops: &[Desktop], qt: &impl Compare) -> Self {
        let mut wish = Self::default();
        for part in term.split(|letter| *letter == SPACE).filter(|part| part.last() != Some(&EQUALS)) {
            let is = |word: Word| qt.matches(part, How::Starts, &[words[word as usize], &[EQUALS]].concat());
            let value = part.split(|letter| *letter == EQUALS).nth(1).unwrap_or_default();
            if is(Word::Name) {
                wish.title = value;
            } else if is(Word::App) {
                wish.app = value;
            } else if is(Word::Desktop) {
                let number = qt.number(value);
                wish.desktop = desktops.iter().rposition(|desktop| qt.matches(desktop.name, How::Has, value) || desktop.number == number).or(wish.desktop);
            } else if wish.title.is_empty() && !part.contains(&EQUALS) && (!wish.app.is_empty() || wish.desktop.is_some()) {
                wish.title = part;
            }
        }
        wish
    }

    /// Without any wish, the rest of what was typed has to be in the title or in the name of the program.
    fn fits(&self, window: &Window, rest: &[u16], qt: &impl Compare) -> bool {
        (self.title.is_empty() || qt.matches(window.title, How::Starts, self.title))
            && (self.app.is_empty() || qt.matches(window.app, How::Has, self.app))
            && self.desktop.is_none_or(|desktop| window.is_on(desktop))
            && (!self.title.is_empty() || !self.app.is_empty() || self.desktop.is_some()
                || qt.matches(window.title, How::Has, rest) || qt.matches(window.app, How::Has, rest))
    }
}

/// Tells about everything that fits, in this order.
pub fn search(term: &[u16], words: &[&[u16]; WORDS], windows: &[Window], desktops: &[Desktop], current: Option<usize>, qt: &impl Compare, mut found: impl FnMut(Found)) {
    let (action, term) = split_action(term, words, qt);
    if qt.matches(term, How::Starts, words[Word::Window as usize]) {
        let wish = Wish::new(term, words, desktops, qt);
        let first = term.iter().position(|letter| *letter == SPACE).unwrap_or(term.len());
        let rest = term.get(first + 1..).unwrap_or_default();
        let mut any = false;
        for (place, _) in windows.iter().enumerate().filter(|(_, window)| wish.fits(window, rest, qt) && window.allows(action)) {
            found(Found { action, is_best: true, place, relevance: 1.0 });
            any = true;
        }
        if any {
            return;
        }
    }

    let wants_desktops = qt.matches(term, How::Starts, words[Word::Desktop as usize]) && !term.contains(&SPACE);
    if wants_desktops {
        (0..desktops.len()).for_each(|place| found(Found { action: Action::GoToDesktop, is_best: true, place, relevance: 1.0 }));
    }
    for (place, window) in windows.iter().enumerate() {
        let any = |how| qt.matches(window.title, how, term) || qt.matches(window.app, how, term);
        // The original offers these even if the window doesn't allow it.
        if any(How::Starts) {
            found(Found { action, is_best: true, place, relevance: 0.8 });
        } else if any(How::Has) && window.allows(action) {
            found(Found { action, is_best: false, place, relevance: 0.7 });
        }
    }
    for (desktop, _) in desktops.iter().enumerate().filter(|(_, desktop)| qt.matches(desktop.name, How::Has, term)) {
        if !wants_desktops && current != Some(desktop) {
            found(Found { action: Action::GoToDesktop, is_best: true, place: desktop, relevance: 0.8 });
        }
        for (place, _) in windows.iter().enumerate().filter(|(_, window)| window.is_on(desktop) && window.allows(action)) {
            found(Found { action, is_best: false, place, relevance: 0.5 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Small;
    impl Compare for Small {
        fn matches(&self, text: &[u16], how: How, part: &[u16]) -> bool {
            let [text, part] = [text, part].map(|text| String::from_utf16_lossy(text).to_lowercase());
            match how {
                How::Starts => text.starts_with(&part),
                How::Ends => text.ends_with(&part),
                How::Has => text.contains(&part),
            }
        }
        fn number(&self, text: &[u16]) -> u32 { String::from_utf16_lossy(text).parse().unwrap_or(0) }
    }

    fn letters(text: &str) -> Vec<u16> { text.encode_utf16().collect() }

    /// Two windows of an editor, the second of them can't be closed, and a browser on both desktops
    fn found(term: &str) -> Vec<(Action, usize, f64)> {
        let words = ["activate", "close", "min", "minimize", "max", "maximize", "fullscreen", "shade", "keep above", "keep below", "window", "name", "appname", "desktop"].map(letters);
        let texts = [("Notes", "editor"), ("Letter", "editor"), ("News", "browser")].map(|(title, app)| (letters(title), letters(app)));
        let windows: Vec<_> = texts.iter().zip([(!0, 1), (!2, 2), (!0, 3)]).map(|((title, app), (allows, desktops))| Window { title, app, allows, desktops }).collect();
        let names = ["Work", "Play"].map(letters);
        let desktops: Vec<_> = names.iter().zip(1..).map(|(name, number)| Desktop { name, number }).collect();
        let mut all = Vec::new();
        search(&letters(term), &words.each_ref().map(Vec::as_slice), &windows, &desktops, Some(0), &Small, |one| all.push((one.action, one.place, one.relevance)));
        all
    }

    #[test]
    fn plain_words() {
        assert_eq!(found("ne"), [(Action::Activate, 2, 0.8)]);
        assert_eq!(found("ETTE"), [(Action::Activate, 1, 0.7)]);
        assert_eq!(found("play"), [(Action::GoToDesktop, 1, 0.8), (Action::Activate, 1, 0.5), (Action::Activate, 2, 0.5)]);
        assert_eq!(found("desktop"), [(Action::GoToDesktop, 0, 1.0), (Action::GoToDesktop, 1, 1.0)]);
        assert_eq!(found("work"), [(Action::Activate, 0, 0.5), (Action::Activate, 2, 0.5)]);
    }

    #[test]
    fn what_to_do_comes_last() {
        assert_eq!(found("editor close"), [(Action::Close, 0, 0.8), (Action::Close, 1, 0.8)]);
        assert_eq!(found("dito close"), [(Action::Close, 0, 0.7)]);
        assert_eq!(found("notes keep above"), [(Action::KeepAbove, 0, 0.8)]);
        // Nothing before it, or other capitals: it stays in the text.
        assert_eq!(found("close"), []);
        assert_eq!(found("notes CLOSE"), []);
    }

    #[test]
    fn wishes() {
        let all = |places: &[usize]| places.iter().map(|place| (Action::Activate, *place, 1.0)).collect::<Vec<_>>();
        assert_eq!(found("window"), all(&[0, 1, 2]));
        assert_eq!(found("window note"), all(&[0]));
        assert_eq!(found("window appname=edit"), all(&[0, 1]));
        assert_eq!(found("window appname=edit le"), all(&[1]));
        assert_eq!(found("window desktop=2"), all(&[1, 2]));
        assert_eq!(found("window desktop=play name=new"), all(&[2]));
        assert_eq!(found("window name= appname=browser"), all(&[2]));
        assert_eq!(found("window close"), [(Action::Close, 0, 1.0), (Action::Close, 2, 1.0)]);
        assert_eq!(found("window name=nothing"), []);
    }

    #[test]
    fn more_desktops_than_bits() {
        let window = Window { title: &[], app: &[], allows: 0, desktops: !0 };
        assert!(window.is_on(63) && !window.is_on(64) && !window.is_on(1 << 33));
    }
}
