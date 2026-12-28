// SPDX-FileCopyrightText: 2022 David Redondo <kde@david-redono.de>
// SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the buttons of mice and drawing tablets do instead of what they were made for. Keys are Qt's, with their
//! modifiers, and codes are those of Linux.
use crate::symbols;

const SHIFT: u32 = 0x0200_0000;
const CONTROL: u32 = 0x0400_0000;
const ALT: u32 = 0x0800_0000;
const META: u32 = 0x1000_0000;
const KEYPAD: u32 = 0x2000_0000;
const MODIFIERS: u32 = 0xfe00_0000;
/// In the order in which they are pressed.
const CODES: [(u32, u32); 4] = [(SHIFT, 42), (CONTROL, 29), (ALT, 56), (META, 125)];

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Pointer,
    Pad,
    /// A button on a pen
    Tool,
    Dial,
    Ring,
}

#[derive(Debug, PartialEq, Eq)]
struct Trigger {
    source: Source,
    /// The name of the tablet. A mouse has none.
    device: Box<[u16]>,
    button: u32,
    /// Rings can have several.
    mode: u32,
}

impl Trigger {
    fn is(&self, source: Source, device: &[u16], button: u32, mode: u32) -> bool {
        self.source == source && self.button == button && self.mode == mode && *self.device == *device
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Key(u32),
    /// One key for each direction, once it's turned far enough.
    Turn { up: u32, down: u32, threshold: i32 },
    /// The modifiers are those of Qt.
    Button { button: u32, modifiers: u32 },
    ToolButton(u32),
    Scroll,
    Nothing,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum What {
    /// Nobody wants something else. The others keep the event from everybody after us.
    #[default]
    Pass,
    Swallow,
    Key,
    /// Pressed and released at once
    Tap,
    Button,
    ToolButton,
    Scroll,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub what: What,
    /// The pointer goes to the pen first.
    pub place: bool,
    /// The key or the button
    pub number: u32,
    /// Keys to press before a button of the mouse. For a key, whoever finds it on the keyboard writes it here.
    pub codes: Codes,
}

/// Keys that go together, in this order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Codes {
    pub all: [u32; 5],
    pub count: u32,
}

impl FromIterator<u32> for Codes {
    /// No more than five
    fn from_iter<I: IntoIterator<Item = u32>>(from: I) -> Self {
        let mut codes = Codes::default();
        for (place, code) in codes.all.iter_mut().zip(from) {
            *place = code;
            codes.count += 1;
        }
        codes
    }
}

fn modifiers(all: u32) -> impl Iterator<Item = u32> { CODES.into_iter().filter(move |(modifier, _)| all & modifier != 0).map(|(_, code)| code) }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Added {
    /// It's about a button at all.
    pub button: bool,
    /// Nobody knows what it's supposed to do.
    pub wrong: bool,
}

#[derive(Debug, Default)]
pub struct Rebinds {
    // There are a few of them at most.
    all: Vec<(Trigger, Action)>,
    /// Buttons that somebody holds, and what went down instead. The settings and the keyboard can change until they are let go.
    held: Vec<(Trigger, Answer)>,
}

impl Rebinds {
    /// What is held stays known.
    pub fn clear(&mut self) { self.all.clear(); }

    /// One line of the settings. `keys` are the second and the third word as a key, or 0.
    pub fn add(&mut self, source: Source, device: &[u16], button: &[u16], mode: &[u16], words: &[&[u16]], keys: [u32; 2]) -> Added {
        let (Some(button), Some(mode)) = (unsigned(button), unsigned(mode)) else { return Added { button: false, wrong: false } };
        let Ok(action) = read(words, keys) else { return Added { button: true, wrong: true } };
        if let Some(action) = action {
            let trigger = Trigger { source, device: device.into(), button, mode };
            match self.all.iter_mut().find(|(other, _)| *other == trigger) {
                Some((_, old)) => *old = action,
                None => self.all.push((trigger, action)),
            }
        }
        Added { button: true, wrong: false }
    }

    /// `turned` says how far, for a dial or a ring. The other ones are buttons, and [`Rebinds::release`] knows more about them when
    /// they are let go: whoever saw one go down has to see it go up as well.
    pub fn answer(&self, source: Source, device: &[u16], button: u32, mode: u32, pressed: bool, turned: f64) -> Answer {
        if !pressed && matches!(source, Source::Pointer | Source::Pad | Source::Tool) { return Answer::default(); }
        let found = self.all.iter().find(|(trigger, _)| trigger.is(source, device, button, mode));
        let Some((_, action)) = found else { return Answer::default() };
        let from_tablet = source != Source::Pointer;
        match *action {
            Action::Key(key) => Answer { what: What::Key, number: key, ..Answer::default() },
            Action::Turn { threshold, .. } if turned.abs() < f64::from(threshold) => Answer::default(),
            Action::Turn { up, down, .. } => Answer { what: What::Tap, number: if turned > 0.0 { up } else { down }, ..Answer::default() },
            Action::Button { button, modifiers } => Answer { what: What::Button, place: pressed && from_tablet, number: button, codes: self::modifiers(modifiers).collect() },
            Action::ToolButton(button) => Answer { what: What::ToolButton, number: button, ..Answer::default() },
            Action::Scroll => Answer { what: What::Scroll, place: from_tablet, ..Answer::default() },
            Action::Nothing => Answer { what: What::Swallow, ..Answer::default() },
        }
    }

    /// The button went down, and `sent` instead of it.
    pub fn hold(&mut self, source: Source, device: &[u16], button: u32, sent: Answer) {
        let sent = Answer { place: sent.place && sent.what != What::Button, ..sent };
        self.held.push((Trigger { source, device: device.into(), button, mode: 0 }, sent));
    }

    /// What has to go up because this button does
    pub fn release(&mut self, source: Source, device: &[u16], button: u32) -> Option<Answer> {
        let at = self.held.iter().position(|(trigger, _)| trigger.is(source, device, button, 0))?;
        Some(self.held.remove(at).1)
    }

    /// The next thing that has to go up because nobody will know about its button any more
    pub fn let_go(&mut self) -> Option<Answer> {
        self.held.retain(|(_, sent)| matches!(sent.what, What::Key | What::Button | What::ToolButton));
        self.held.pop().map(|(_, sent)| sent)
    }
}

/// Nothing if it's something that we don't know, and an error if it's wrong.
fn read(words: &[&[u16]], keys: [u32; 2]) -> Result<Option<Action>, ()> {
    let first = words.first().ok_or(())?;
    let known = |name: &str| first.iter().copied().eq(name.encode_utf16());
    Ok(if known("Key") {
        if words.len() != 2 { return Err(()); }
        (keys[0] != 0).then_some(Action::Key(keys[0]))
    } else if known("AxisKey") {
        if words.len() != 4 { return Err(()); }
        // Without a number, any turn is far enough.
        let threshold = signed(words[3]).unwrap_or(0);
        (keys[0] != 0 && keys[1] != 0).then_some(Action::Turn { up: keys[0], down: keys[1], threshold })
    } else if known("MouseButton") {
        let button = unsigned(words.get(1).ok_or(())?).ok_or(())?;
        Some(Action::Button { button, modifiers: if words.len() == 3 { signed(words[2]).ok_or(())? as u32 } else { 0 } })
    } else if known("TabletToolButton") {
        if words.len() != 2 { return Err(()); }
        Some(Action::ToolButton(unsigned(words[1]).ok_or(())?))
    } else if known("Scroll") {
        Some(Action::Scroll)
    } else if known("Disabled") {
        Some(Action::Nothing)
    } else {
        None
    })
}

/// Numbers in the settings, as QString reads them: up to a zero letter, with the old kinds of space around them.
fn number<T: std::str::FromStr>(text: &[u16]) -> Option<T> {
    let text = String::from_utf16(text.split(|letter| *letter == 0).next()?).ok()?;
    text.trim_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']).parse().ok()
}

fn signed(text: &[u16]) -> Option<i32> { number(text) }
fn unsigned(text: &[u16]) -> Option<u32> { number(text) }

/// The code of a key that is only a modifier.
pub fn modifier(key: u32) -> Option<u32> {
    // Qt's control, alt, shift and meta
    [(0x0100_0021, 29), (0x0100_0023, 56), (0x0100_0020, 42), (0x0100_0022, 125)].iter().find(|(modifier, _)| *modifier == key).map(|(_, code)| *code)
}

/// The symbols to look for on the keyboard. They are on the keypad if and only if the key says so.
pub fn symbols(key: u32) -> impl Iterator<Item = u32> {
    let on_keypad = key & KEYPAD != 0;
    symbols::symbols(key & !MODIFIERS, on_keypad, key & SHIFT != 0).filter(move |symbol| (0xff80..=0xffbd).contains(symbol) == on_keypad)
}

/// All codes for a key that has this one on the keyboard, on a level that may need shift.
pub fn codes(key: u32, code: u32, level: u32) -> Codes {
    modifiers(if level == 1 { key | SHIFT } else { key }).chain([code]).collect()
}

/// How far a ring was turned since `start`, in 120ths of a degree. It's -1 as long as no finger is there.
pub fn turn(start: &mut f64, position: f64) -> Option<f64> {
    if position == -1.0 {
        *start = -1.0;
        return None;
    }
    if *start == -1.0 { *start = position; }
    let way = *start - position;
    // Nobody is that quick, so it went past the beginning.
    let way = if way.abs() <= 180.0 { way } else if way < 0.0 { way + 360.0 } else { way - 360.0 };
    Some(way * 120.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = 0x41;
    const B: u32 = 0x42;

    fn add(all: &mut Rebinds, source: Source, button: &str, words: &[&str], keys: [u32; 2]) -> Added {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let words: Vec<_> = words.iter().map(|word| wide(word)).collect();
        all.add(source, &wide("Pad"), &wide(button), &wide("0"), &words.iter().map(Vec::as_slice).collect::<Vec<_>>(), keys)
    }

    fn ask(words: &[&str], keys: [u32; 2], source: Source, pressed: bool, turned: f64) -> Answer {
        let mut all = Rebinds::default();
        add(&mut all, source, "7", words, keys);
        all.answer(source, &"Pad".encode_utf16().collect::<Vec<_>>(), 7, 0, pressed, turned)
    }

    #[test]
    fn numbers() {
        let read = |text: &str| (signed(&text.encode_utf16().collect::<Vec<_>>()), unsigned(&text.encode_utf16().collect::<Vec<_>>()));
        assert_eq!(read(" +7\n"), (Some(7), Some(7)));
        assert_eq!(read("-7"), (Some(-7), None));
        assert_eq!(read("4294967295"), (None, Some(u32::MAX)));
        assert_eq!(read("\x0b7 \08"), (Some(7), Some(7)));
        assert_eq!(read("-0"), (Some(0), None));
        for wrong in ["", "0x10", "7 8", "1,000", "7.0", "+ 7", "\u{a0}7", "\u{661}", "\0", "-", "+-7"] { assert_eq!(read(wrong), (None, None), "{wrong}"); }
        assert_eq!(signed(&[0xd800]), None);
    }

    #[test]
    fn keys() {
        assert_eq!(ask(&["Key", "A"], [A, 0], Source::Pad, true, 0.0), Answer { what: What::Key, number: A, ..Answer::default() });
        assert_eq!(ask(&["Key", ""], [0, 0], Source::Pad, true, 0.0), Answer::default());
        assert_eq!(ask(&["Key", "A", "B"], [A, B], Source::Pad, true, 0.0), Answer::default());
        assert_eq!(modifier(0x0100_0022), Some(125));
        assert_eq!(modifier(0x0100_0022 | SHIFT), None);
        let with = |codes: Codes| codes.all[..codes.count as usize].to_vec();
        assert_eq!(with(codes(A | CONTROL | META, 30, 0)), [29, 125, 30]);
        assert_eq!(with(codes(0x21, 2, 1)), [42, 2]);
        assert_eq!(with(codes(A | MODIFIERS, 30, 1)), [42, 29, 56, 125, 30]);
        // Enter on the keypad and the other delete
        assert_eq!(symbols(0x0100_0005 | KEYPAD).collect::<Vec<_>>(), [0xff8d]);
        assert!(symbols(0x0100_0007).any(|symbol| symbol == 0xffff) && !symbols(0x0100_0007).any(|symbol| symbol == 0xff9f));
    }

    #[test]
    fn turning() {
        let words = &["AxisKey", "A", "B", "120"];
        assert_eq!(ask(words, [A, B], Source::Dial, false, 119.9), Answer::default());
        assert_eq!(ask(words, [A, B], Source::Dial, false, 120.0), Answer { what: What::Tap, number: A, ..Answer::default() });
        assert_eq!(ask(words, [A, B], Source::Dial, false, -240.0).number, B);
        assert_eq!(ask(&["AxisKey", "A", "B", "x"], [A, B], Source::Dial, false, 0.0).number, B);
        assert_eq!(ask(&["AxisKey", "A", "B", "1"], [A, 0], Source::Dial, false, 9.0), Answer::default());
        let mut start = -1.0;
        assert_eq!(turn(&mut start, 355.0), Some(0.0));
        assert_eq!(turn(&mut start, 350.0), Some(600.0));
        assert_eq!(turn(&mut start, 0.0), Some(-600.0));
        start = 2.0;
        assert_eq!(turn(&mut start, 357.0), Some(600.0));
        assert_eq!((turn(&mut start, -1.0), start), (None, -1.0));
    }

    #[test]
    fn buttons() {
        let shift = &["MouseButton", "272", "33554432"];
        let answer = ask(shift, [0; 2], Source::Tool, true, 0.0);
        assert_eq!((answer.what, answer.place, answer.number, answer.codes.count, answer.codes.all[0]), (What::Button, true, 272, 1, 42));
        assert!(!ask(shift, [0; 2], Source::Pointer, true, 0.0).place);
        // A dial never goes down.
        assert!(!ask(shift, [0; 2], Source::Dial, false, 1.0).place);
        for wrong in [&["MouseButton", "x", "67108864"][..], &["MouseButton", "272", "x"], &["MouseButton", "x"], &["MouseButton"]] {
            assert_eq!(ask(wrong, [0; 2], Source::Pad, true, 0.0).what, What::Pass, "{wrong:?}");
        }
        assert_eq!(ask(&["MouseButton", "1", "x", "y"], [0; 2], Source::Pad, true, 0.0).number, 1);
        assert_eq!(ask(&["TabletToolButton", "5"], [0; 2], Source::Pad, true, 0.0).number, 5);
        assert_eq!(ask(&["Disabled"], [0; 2], Source::Pad, true, 0.0).what, What::Swallow);
        assert!(ask(&["Scroll", "x"], [0; 2], Source::Dial, false, 1.0).place);
    }

    #[test]
    fn what_went_down_goes_up() {
        let pad: Vec<_> = "Pad".encode_utf16().collect();
        let mut all = Rebinds::default();
        // One that was already down when it got something else to do belongs to whoever saw that.
        add(&mut all, Source::Pad, "1", &["Key", "A"], [A, 0]);
        assert_eq!((all.release(Source::Pad, &pad, 1), all.answer(Source::Pad, &pad, 1, 0, false, 0.0)), (None, Answer::default()));

        let key = Answer { codes: codes(A | CONTROL, 30, 0), ..all.answer(Source::Pad, &pad, 1, 0, true, 0.0) };
        all.hold(Source::Pad, &pad, 1, key);
        add(&mut all, Source::Tool, "1", &["MouseButton", "272", "33554432"], [0; 2]);
        let button = all.answer(Source::Tool, &pad, 1, 0, true, 0.0);
        all.hold(Source::Tool, &pad, 1, button);
        add(&mut all, Source::Pointer, "1", &["Disabled"], [0; 2]);
        all.hold(Source::Pointer, &[], 1, Answer { what: What::Swallow, ..Answer::default() });
        // Other settings change nothing about it, and the pointer stays where it is.
        all.clear();
        add(&mut all, Source::Pad, "1", &["Key", "B"], [B, 0]);
        assert_eq!(all.release(Source::Pad, &pad, 2), None);
        assert_eq!(all.release(Source::Pad, &pad, 1), Some(key));
        assert_eq!(all.release(Source::Pad, &pad, 1), None);
        assert_eq!(all.let_go(), Some(Answer { place: false, ..button }));
        // There's nothing to let go for one that does nothing.
        assert_eq!((all.let_go(), all.held.len()), (None, 0));
    }

    #[test]
    fn settings() {
        let mut all = Rebinds::default();
        assert_eq!(add(&mut all, Source::Pad, "x", &["Disabled"], [0; 2]), Added { button: false, wrong: false });
        assert_eq!(add(&mut all, Source::Pad, "1", &[], [0; 2]), Added { button: true, wrong: true });
        assert_eq!(add(&mut all, Source::Pad, "1", &["Dance"], [0; 2]), Added { button: true, wrong: false });
        assert!(all.all.is_empty());
        // The last one counts.
        add(&mut all, Source::Pad, "1", &["Disabled"], [0; 2]);
        add(&mut all, Source::Pad, " 1", &["Scroll"], [0; 2]);
        assert_eq!(all.all.len(), 1);
        let pad: Vec<_> = "Pad".encode_utf16().collect();
        assert_eq!(all.answer(Source::Pad, &pad, 1, 0, true, 0.0).what, What::Scroll);
        assert_eq!(all.answer(Source::Pad, &pad, 1, 1, true, 0.0).what, What::Pass);
        assert_eq!(all.answer(Source::Tool, &pad, 1, 0, true, 0.0).what, What::Pass);
        assert_eq!(all.answer(Source::Pad, &[], 1, 0, true, 0.0).what, What::Pass);
        all.clear();
        assert_eq!(all.answer(Source::Pad, &pad, 1, 0, true, 0.0).what, What::Pass);
    }
}
