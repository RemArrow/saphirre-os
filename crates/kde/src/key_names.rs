// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What people call a combination of keys, in their language: the same as Qt's `QKeySequence::toString`.
use crate::text::QtTexts;

/// Up to four combinations, one after the other, in Qt's numbers. The rest is 0.
pub type Steps = [i32; 4];

/// Qt shows them in this order.
const HELD: [(u32, &str); 5] = [(0x1000_0000, "Meta"), (0x0400_0000, "Ctrl"), (0x0800_0000, "Alt"), (0x0200_0000, "Shift"), (0x2000_0000, "Num")];
/// The part of a number that is the key itself
const KEY: u32 = 0x01ff_ffff;
const UNKNOWN: u32 = KEY;
/// F1 and those after it
const NUMBERED: std::ops::RangeInclusive<u32> = 0x100_0030..=0x100_0052;

/// Keys that no letter stands for: the number of the first one, and those that follow
const NAMES: [(u32, &[&str]); 17] = [
    (0x100_0000, &["Esc", "Tab", "Backtab", "Backspace", "Return", "Enter", "Ins", "Del", "Pause", "Print", "SysReq", "Clear"]),
    (0x100_0010, &["Home", "End", "Left", "Up", "Right", "Down", "PgUp", "PgDown"]),
    (0x100_0020, &["Shift", "Control", "Meta", "Alt", "CapsLock", "NumLock", "ScrollLock"]),
    (0x100_0055, &["Menu"]),
    (0x100_0058, &["Help"]),
    (0x100_0061, &["Back", "Forward", "Stop", "Refresh"]),
    (0x100_0070, &["Volume Down", "Volume Mute", "Volume Up", "Bass Boost", "Bass Up", "Bass Down", "Treble Up", "Treble Down"]),
    (0x100_0080, &["Media Play", "Media Stop", "Media Previous", "Media Next", "Media Record", "Media Pause", "Toggle Media Play/Pause"]),
    (0x100_0090, &["Home Page", "Favorites", "Search", "Standby", "Open URL"]),
    (0x100_00a0, &["Launch Mail", "Launch Media", "Launch (0)", "Launch (1)", "Launch (2)", "Launch (3)", "Launch (4)", "Launch (5)", "Launch (6)",
        "Launch (7)", "Launch (8)", "Launch (9)", "Launch (A)", "Launch (B)", "Launch (C)", "Launch (D)", "Launch (E)", "Launch (F)",
        "Monitor Brightness Up", "Monitor Brightness Down", "Keyboard Light On/Off", "Keyboard Brightness Up", "Keyboard Brightness Down", "Power Off",
        "Wake Up", "Eject", "Screensaver", "WWW", "Memo", "LightBulb", "Shop", "History", "Add Favorite", "Hot Links", "Adjust Brightness", "Finance",
        "Community", "Media Rewind", "Back Forward", "Application Left", "Application Right", "Book", "CD", "Calculator", "To-do list", "Clear Grab",
        "Close", "Copy", "Cut", "Display", "DOS", "Documents", "Spreadsheet", "Browser", "Game", "Go", "iTouch", "Logoff", "Market", "Meeting",
        "Keyboard Menu", "Menu PB", "My Sites", "News", "Home Office", "Option", "Paste", "Phone", "Calendar", "Reply", "Reload", "Rotate Windows",
        "Rotation PB", "Rotation KB", "Save", "Send", "Spellchecker", "Split Screen", "Support", "Task Panel", "Terminal", "Tools", "Travel", "Video",
        "Word Processor", "XFer", "Zoom In", "Zoom Out", "Away", "Messenger", "WebCam", "Mail Forward", "Pictures", "Music", "Battery", "Bluetooth",
        "Wireless", "Ultra Wide Band", "Media Fast Forward", "Audio Repeat", "Audio Random Play", "Subtitle", "Audio Cycle Track", "Time", "Hibernate",
        "View", "Top Menu", "Power Down", "Suspend", "Adjust contrast", "Launch (G)", "Launch (H)", "Touchpad Toggle", "Touchpad On", "Touchpad Off",
        "Microphone Mute", "Red", "Green", "Yellow", "Blue", "Channel Up", "Channel Down", "Guide", "Info", "Settings", "Microphone Volume Up",
        "Microphone Volume Down", "Keyboard", "New", "Open", "Find", "Undo", "Redo"]),
    (0x100_1121, &["Kanji", "Muhenkan", "Henkan", "Romaji", "Hiragana", "Katakana", "Hiragana Katakana", "Zenkaku", "Hankaku", "Zenkaku Hankaku", "Touroku",
        "Massyo", "Kana Lock", "Kana Shift", "Eisu Shift", "Eisu toggle", "Hangul", "Hangul Start", "Hangul End", "Hangul Hanja", "Hangul Jamo",
        "Hangul Romaja", "Code input", "Hangul Jeonja", "Hangul Banja", "Hangul PreHanja", "Hangul PostHanja"]),
    (0x100_113d, &["Multiple Candidate", "Previous Candidate", "Hangul Special"]),
    (0x101_0000, &["Select", "Yes", "No"]),
    (0x102_0001, &["Cancel", "Printer", "Execute", "Sleep", "Play", "Zoom"]),
    (0x102_000a, &["Exit"]),
    (0x110_0000, &["Context1", "Context2", "Context3", "Context4", "Call", "Hangup", "Flip", "Toggle Call/Hangup", "Voice Dial", "Last Number Redial"]),
    (0x110_0020, &["Camera Shutter", "Camera Focus"]),
];

/// A letter, the way it is on the key. Those that would become several stay as they are.
fn letter(key: u32) -> String {
    let Some(c) = char::from_u32(key) else { return String::new() };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) if key < 0x1_0000 => one.into(),
        _ => c.into(),
    }
}

/// The names of keys in the user's language
pub struct KeyNames(QtTexts);

impl KeyNames {
    pub fn load() -> Self { Self(QtTexts::of_qt()) }

    fn word(&self, text: &str) -> String { self.0.get_in("QShortcut", text) }

    fn key(&self, key: u32) -> String {
        if key == 0x20 {
            return self.word("Space");
        }
        if NUMBERED.contains(&key) {
            return self.word("F%1").replace("%1", &(key - NUMBERED.start() + 1).to_string());
        }
        let named = NAMES.iter().find_map(|(first, all)| all.get(key.checked_sub(*first)? as usize));
        named.map_or_else(|| letter(key), |name| self.word(name))
    }

    fn step(&self, keys: u32) -> String {
        if keys & KEY == UNKNOWN {
            return String::new();
        }
        let held = HELD.iter().filter(|(bit, _)| keys & bit != 0).map(|(_, name)| self.word(name));
        held.chain([self.key(keys & KEY)]).collect::<Vec<_>>().join(&self.word("+"))
    }

    /// Nothing for no keys
    pub fn say(&self, keys: &Steps) -> String { keys.iter().take_while(|k| **k != 0).map(|k| self.step(k.cast_unsigned())).collect::<Vec<_>>().join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_english() {
        let names = KeyNames(QtTexts::none());
        let say = |keys: Steps| names.say(&keys);
        assert_eq!([say([0; 4]), say([0x0c00_0041, 0, 0, 0]), say([0x1200_0020, 0x0100_0031, 0, 0])], ["", "Ctrl+Alt+A", "Meta+Shift+Space, F2"]);
        assert_eq!([say([0x2000_0031, 0, 0, 0]), say([0x0100_0016, 0x61, 0xe5, 0xdf])], ["Num+1", "PgUp, A, Å, ß"]);
        assert_eq!([say([0x0400_0000 | 0x01ff_ffff, 0, 0, 0]), say([-1, 0, 0, 0]), say([0x0110_0021, 0, 0, 0])], ["", "", "Camera Focus"]);
    }

    #[test]
    fn table() {
        // In the order of their numbers, and none twice
        assert!(NAMES.windows(2).all(|w| w[0].0 + w[0].1.len() as u32 <= w[1].0));
        assert!(NAMES.iter().all(|(first, all)| *first > 0x100_0000 - 1 && all.iter().all(|n| n.len() > 1)));
    }
}
