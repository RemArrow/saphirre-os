// SPDX-FileCopyrightText: 2013, 2016, 2017 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The symbols of X11 that stand for a key of Qt's.

/// Symbols and keys that follow one another: the first of each, and how many there are. This has to fit Qt's own table in
/// qxkbcommon.cpp. Keys with several symbols get them in this order.
const KEYS: [(u32, u32, u32); 109] = [
    (0xff1b, 0x100_0000, 1), // Escape
    (0xff09, 0x100_0001, 1), // Tab
    (0xfe20, 0x100_0002, 1), // ISO_Left_Tab
    (0xff08, 0x100_0003, 1), // BackSpace
    (0xff0d, 0x100_0004, 1), // Return
    (0xff63, 0x100_0006, 1), // Insert
    (0xffff, 0x100_0007, 1), // Delete
    (0xff0b, 0x100_0007, 1), // Clear
    (0xff13, 0x100_0008, 1), // Pause
    (0xff61, 0x100_0009, 1), // Print
    (0xff15, 0x100_000a, 1), // Sys_Req
    (0x1005_ff60, 0x100_000a, 1), // SysRq of Sun
    (0x1007_ff00, 0x100_000a, 1), // SysRq of X386
    (0xff50, 0x100_0010, 1), // Home
    (0xff57, 0x100_0011, 1), // End
    (0xff51, 0x100_0012, 6), // Left to Next
    (0xffe1, 0x100_0020, 1), // Shift_L
    (0xffe2, 0x100_0020, 1), // Shift_R
    (0xffe6, 0x100_0020, 1), // Shift_Lock
    (0xffe3, 0x100_0021, 1), // Control_L
    (0xffe4, 0x100_0021, 1), // Control_R
    (0xffe7, 0x100_0022, 1), // Meta_L
    (0xffe8, 0x100_0022, 2), // Meta_R to Alt_L
    (0xffea, 0x100_0023, 1), // Alt_R
    (0xffe5, 0x100_0024, 1), // Caps_Lock
    (0xff7f, 0x100_0025, 1), // Num_Lock
    (0xff14, 0x100_0026, 1), // Scroll_Lock
    (0xffeb, 0x100_0053, 2), // Super_L to Super_R
    (0xff67, 0x100_0055, 1), // Menu
    (0xffed, 0x100_0056, 2), // Hyper_L to Hyper_R
    (0xff6a, 0x100_0058, 1), // Help
    (0x1000_ff74, 0x100_0002, 1), // back tab of HP
    (0x1005_ff10, 0x100_003a, 2), // F36 and F37 of Sun, with F11 and F12 on them
    (0xff80, 0x20, 1), // KP_Space
    (0xff89, 0x100_0001, 1), // KP_Tab
    (0xff8d, 0x100_0005, 1), // KP_Enter
    (0xff95, 0x100_0010, 1), // KP_Home
    (0xff96, 0x100_0012, 6), // KP_Left to KP_Next
    (0xff9c, 0x100_0011, 1), // KP_End
    (0xff9d, 0x100_000b, 1), // KP_Begin
    (0xff9e, 0x100_0006, 2), // KP_Insert to KP_Delete
    (0xffbd, 0x3d, 1), // KP_Equal
    (0xffaa, 0x2a, 6), // KP_Multiply to KP_Divide
    (0xff65, 0x100_0123, 2), // Undo to Redo
    (0xff68, 0x100_0122, 1), // Find
    (0xff69, 0x102_0001, 1), // Cancel
    (0xfe03, 0x100_1103, 1), // ISO_Level3_Shift
    (0xff20, 0x100_1120, 1), // Multi_key
    (0xff37, 0x100_1137, 1), // Codeinput
    (0xff3c, 0x100_113c, 3), // SingleCandidate to PreviousCandidate
    (0xff7e, 0x100_117e, 1), // ISO_Group_Shift
    (0xff7e, 0x100_117e, 1), // ISO_Group_Shift
    (0xff21, 0x100_1121, 3), // Kanji to Henkan_Mode
    (0xff23, 0x100_1123, 14), // Henkan_Mode to Eisu_toggle
    (0xff37, 0x100_1137, 1), // Codeinput
    (0xff3d, 0x100_113d, 2), // MultipleCandidate to PreviousCandidate
    (0xff31, 0x100_1131, 15), // Hangul to Hangul_Special
    (0xff7e, 0x100_117e, 1), // ISO_Group_Shift
    (0xfe50, 0x100_1250, 32), // dead_grave to dead_currency
    (0xfe80, 0x100_1280, 13), // dead_a to dead_greek
    (0xfe90, 0x100_1290, 4), // dead_lowline to dead_longsolidusoverlay
    (0x1008_ff26, 0x100_0061, 4), // XF86Back to XF86Refresh
    (0x1008_ff30, 0x100_0091, 1), // XF86Favorites
    (0x1008_ff32, 0x100_00a1, 1), // XF86AudioMedia
    (0x1008_ff38, 0x100_0094, 1), // XF86OpenURL
    (0x1008_ff18, 0x100_0090, 1), // XF86HomePage
    (0x1008_ff1b, 0x100_0092, 1), // XF86Search
    (0x1008_ff11, 0x100_0070, 3), // XF86AudioLowerVolume to XF86AudioRaiseVolume
    (0x1008_ff14, 0x100_0080, 4), // XF86AudioPlay to XF86AudioNext
    (0x1008_ff1c, 0x100_0084, 1), // XF86AudioRecord
    (0x1008_ff31, 0x100_0085, 1), // XF86AudioPause
    (0x1008_ff19, 0x100_00a0, 1), // XF86Mail
    (0x1008_ff33, 0x100_00a1, 1), // XF86MyComputer
    (0x1008_ff1e, 0x100_00bc, 1), // XF86Memo
    (0x1008_ff1f, 0x100_00cc, 1), // XF86ToDoList
    (0x1008_ff20, 0x100_00e4, 1), // XF86Calendar
    (0x1008_ff21, 0x100_010b, 1), // XF86PowerDown
    (0x1008_ff22, 0x100_010d, 1), // XF86ContrastAdjust
    (0x1008_ff10, 0x100_0093, 1), // XF86Standby
    (0x1008_ff02, 0x100_00b2, 5), // XF86MonBrightnessUp to XF86KbdBrightnessDown
    (0x1008_ff2a, 0x100_00b7, 5), // XF86PowerOff to XF86WWW
    (0x1008_ff2f, 0x102_0004, 1), // XF86Sleep
    (0x1008_ff35, 0x100_00bd, 3), // XF86LightBulb to XF86History
    (0x1008_ff39, 0x100_00c0, 7), // XF86AddFavorite to XF86BackForward
    (0x1008_ff50, 0x100_00c7, 5), // XF86ApplicationLeft to XF86Calculater
    (0x1008_ff1d, 0x100_00cb, 1), // XF86Calculator
    (0x1008_ff55, 0x100_000b, 1), // XF86Clear
    (0x1008_fe21, 0x100_00cd, 1), // XF86ClearGrab
    (0x1008_ff56, 0x100_00ce, 14), // XF86Close to XF86Meeting
    (0x1008_ff65, 0x100_00dc, 3), // XF86MenuKB to XF86MySites
    (0x1008_ff68, 0x100_0120, 1), // XF86New
    (0x1008_ff69, 0x100_00df, 2), // XF86News to XF86OfficeHome
    (0x1008_ff6b, 0x100_0121, 1), // XF86Open
    (0x1008_ff6c, 0x100_00e1, 3), // XF86Option to XF86Phone
    (0x1008_11bd, 0x110_0004, 2), // XF86PickupPhone to XF86HangupPhone
    (0x1008_ff72, 0x100_00e5, 6), // XF86Reply to XF86Save
    (0x1008_ff7b, 0x100_00eb, 8), // XF86Send to XF86Travel
    (0x1008_ff87, 0x100_00f3, 1), // XF86Video
    (0x1008_ff89, 0x100_00f4, 19), // XF86Word to XF86AudioCycleTrack
    (0x1008_ff9f, 0x100_0107, 1), // XF86Time
    (0x1008_ffa0, 0x101_0000, 1), // XF86Select
    (0x1008_ffa1, 0x100_0109, 2), // XF86View to XF86TopMenu
    (0x1008_ffa3, 0x100_0114, 4), // XF86Red to XF86Blue
    (0x1008_ff94, 0x100_00ff, 1), // XF86Bluetooth
    (0x1008_ffa7, 0x100_010c, 1), // XF86Suspend
    (0x1008_ffa8, 0x100_0108, 1), // XF86Hibernate
    (0x1008_ffa9, 0x100_0110, 1), // XF86TouchpadToggle
    (0x1008_ffb0, 0x100_0111, 3), // XF86TouchpadOn to XF86AudioMicMute
    (0x1008_ff40, 0x100_00a2, 16), // XF86Launch0 to XF86LaunchF
];

/// No key has more.
pub const MOST: usize = 4;
const F1: u32 = 0x100_0030;
const F35: u32 = 0x100_0052;

/// The symbols that are only on the number block, among those of the table
fn is_keypad(symbol: u32) -> bool { matches!(symbol, 0xff80..=0xffbd) }

/// For letters of Latin-1
fn with_case(letter: u32, is_upper: bool) -> u32 {
    match letter {
        // Greek_MU and Ydiaeresis, which are somewhere else
        0xb5 if is_upper => 0x7cc,
        0xff if is_upper => 0x13be,
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe if is_upper => letter - 0x20,
        0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde if !is_upper => letter + 0x20,
        _ => letter,
    }
}

/// All symbols that can mean this key. Without any special ones, it's the letter.
pub fn symbols(key: u32, on_keypad: bool, with_shift: bool) -> impl Iterator<Item = u32> {
    let only = match key {
        F1..=F35 => Some(0xffbe + key - F1),
        0x30..=0x39 if on_keypad => Some(0xffb0 + key - 0x30),
        0x20..=0xff if !on_keypad => Some(with_case(key, with_shift)),
        _ => None,
    };
    let all = KEYS.iter().filter(move |_| only.is_none()).filter_map(move |(symbol, first, count)| Some(symbol + key.checked_sub(*first).filter(|n| n < count)?));
    let mut found = all.filter(move |s| is_keypad(*s) == on_keypad).chain(only).peekable();
    // Qt's letters have 16 bits. Halves of others don't mean anything.
    let letter = char::from_u32(key & 0xffff).unwrap_or(char::REPLACEMENT_CHARACTER);
    let other = found.peek().is_none().then_some(u32::from(letter) | 0x100_0000);
    found.chain(other)
}
