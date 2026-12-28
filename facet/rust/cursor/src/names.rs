// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What mouse pointers are called. Themes come from many years and programs, so each pointer has many names.

/// The names from CSS, in the order of `Qt::CursorShape`. Qt also has one that shows nothing.
const NAMES: [&str; 22] = [
    "default", "up-arrow", "crosshair", "wait", "text", "ns-resize", "ew-resize", "nesw-resize", "nwse-resize", "all-scroll", "",
    "row-resize", "col-resize", "pointer", "not-allowed", "help", "progress", "grab", "grabbing", "copy", "move", "alias",
];
/// The same for `KWin::ExtendedCursor::Shape`, which starts at 0x100.
const EDGES: [&str; 8] = ["nw-resize", "n-resize", "ne-resize", "e-resize", "w-resize", "se-resize", "s-resize", "sw-resize"];

/// The names for programs that ask for a shape instead of bringing a picture, in the order of the protocol, from 1 on.
const SHAPES: [&str; 36] = [
    "default", "context-menu", "help", "pointer", "progress", "wait", "cell", "crosshair", "text", "vertical-text", "alias", "copy", "move",
    "no-drop", "not-allowed", "grab", "grabbing", "e-resize", "n-resize", "ne-resize", "nw-resize", "s-resize", "se-resize", "sw-resize",
    "w-resize", "ew-resize", "ns-resize", "nesw-resize", "nwse-resize", "col-resize", "row-resize", "all-scroll", "zoom-in", "zoom-out",
    "dnd-ask", "all-resize",
];

/// Other names for a pointer, the best first. Long numbers are what Qt and GTK called pointers that X11 has no name for.
const ALTERNATIVES: &[(&str, &[&str])] = &[
    ("crosshair", &["cross", "diamond-cross", "cross-reverse"]),
    ("default", &["left_ptr", "arrow", "dnd-none", "op_left_arrow"]),
    ("up-arrow", &["up_arrow", "sb_up_arrow", "center_ptr", "centre_ptr"]),
    ("wait", &["watch", "progress"]),
    ("text", &["ibeam", "xterm"]),
    ("all-scroll", &["size_all", "fleur"]),
    ("pointer", &["pointing_hand", "hand2", "hand", "hand1", "e29285e634086352946a0e7090d73106", "9d800788f1b08800ae810202380a0822"]),
    ("ns-resize", &[
        "size_ver", "00008160000006810000408080010102", "sb_v_double_arrow", "v_double_arrow", "n-resize", "s-resize", "col-resize",
        "top_side", "bottom_side", "base_arrow_up", "base_arrow_down", "based_arrow_down", "based_arrow_up",
    ]),
    ("ew-resize", &[
        "size_hor", "028006030e0e7ebffc7f7070c0600140", "sb_h_double_arrow", "h_double_arrow", "e-resize", "w-resize", "row-resize",
        "right_side", "left_side",
    ]),
    ("nesw-resize", &["size_bdiag", "fcf1c3c7cd4491d801f1e1c78f100000", "fd_double_arrow", "bottom_left_corner", "top_right_corner"]),
    ("nwse-resize", &["size_fdiag", "c7088f0f3e6c8088236ef8e1e3e70000", "bd_double_arrow", "bottom_right_corner", "top_left_corner"]),
    ("help", &[
        "whats_this", "d9ce0ab605698f320427677b458ad60b", "left_ptr_help", "question_arrow", "dnd-ask", "5c6cd98b3f3ebcb1f9c7f1c204630408",
    ]),
    ("col-resize", &["split_h", "14fef782d02440884392942c11205230", "size_hor"]),
    ("row-resize", &["split_v", "2870a09082c103050810ffdffffe0204", "size_ver"]),
    ("not-allowed", &["forbidden", "03b6e0fcb3499374a867c041f52298f0", "circle", "dnd-no-drop"]),
    ("progress", &[
        "left_ptr_watch", "3ecb610c1bf2410f44200f48c40d3599", "00000000000000020006000e7e9ffc3f", "08e8e1c95fe2fc01f976f1e063a24ccd",
    ]),
    ("grab", &["openhand", "9141b49c8149039304290b508d208c40", "all_scroll", "all-scroll"]),
    ("grabbing", &[
        "closedhand", "05e88622050804100c20044008402080", "4498f0e0c1937ffe01fd06f973665830", "9081237383d90e509aa00f00170e968f",
        "fcf21c00b30f7e3f83fe0dfd12e71cff",
    ]),
    ("alias", &[
        "link", "dnd-link", "3085a0e285430894940527032f8b26df", "640fb0e74195791501fd1ed57b41487f", "a2a266d0498c3104214a47bd64ab0fc8",
    ]),
    ("copy", &["dnd-copy", "1081e37283d90000800003c07f3ef6bf", "6407b0e94181790501fd1e167b474872", "b66166c04f8c3109214a4fbd64a50fc8"]),
    ("move", &["dnd-move"]),
    ("sw-resize", &["size_bdiag", "fcf1c3c7cd4491d801f1e1c78f100000", "fd_double_arrow", "bottom_left_corner"]),
    ("se-resize", &["size_fdiag", "c7088f0f3e6c8088236ef8e1e3e70000", "bd_double_arrow", "bottom_right_corner"]),
    ("ne-resize", &["size_bdiag", "fcf1c3c7cd4491d801f1e1c78f100000", "fd_double_arrow", "top_right_corner"]),
    ("nw-resize", &["size_fdiag", "c7088f0f3e6c8088236ef8e1e3e70000", "bd_double_arrow", "top_left_corner"]),
    ("n-resize", &["size_ver", "00008160000006810000408080010102", "sb_v_double_arrow", "v_double_arrow", "col-resize", "top_side"]),
    ("e-resize", &["size_hor", "028006030e0e7ebffc7f7070c0600140", "sb_h_double_arrow", "h_double_arrow", "row-resize", "left_side"]),
    ("s-resize", &["size_ver", "00008160000006810000408080010102", "sb_v_double_arrow", "v_double_arrow", "col-resize", "bottom_side"]),
    ("w-resize", &["size_hor", "028006030e0e7ebffc7f7070c0600140", "sb_h_double_arrow", "h_double_arrow", "right_side"]),
    ("dnd-ask", &["copy"]),
    ("all-resize", &["move"]),
];

/// The name for the number that a program asks for, or nothing.
pub fn shape(number: u32) -> &'static str { SHAPES.get((number as usize).wrapping_sub(1)).copied().unwrap_or("") }

pub fn name(shape: i32) -> &'static str {
    let (names, first) = if shape >= 0x100 { (&EDGES[..], 0x100) } else { (&NAMES[..], 0) };
    usize::try_from(shape - first).ok().and_then(|index| names.get(index)).copied().unwrap_or_default()
}

fn direct(name: &str) -> &'static [&'static str] { ALTERNATIVES.iter().find(|(known, _)| *known == name).map_or(&[], |(_, others)| others) }

/// Everything that a theme may have instead, also by way of the other names.
pub fn alternatives(name: &str) -> Vec<&'static str> {
    let mut all = direct(name).to_vec();
    let mut next = 0;
    while let Some(known) = all.get(next) {
        for other in direct(known) {
            if !all.contains(other) {
                all.push(other);
            }
        }
        next += 1;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!([0, 10, 21, 22, 0x100, 0x107, 0x108, 0x200, -1].map(name), ["default", "", "alias", "", "nw-resize", "sw-resize", "", "", ""]);
    }

    #[test]
    fn other_names() {
        assert_eq!(alternatives("move"), ["dnd-move"]);
        assert_eq!(alternatives("all-resize"), ["move", "dnd-move"]);
        assert_eq!(alternatives("wait")[..3], ["watch", "progress", "left_ptr_watch"]);
        assert!(alternatives("nothing").is_empty());
        // These two know each other.
        assert!(alternatives("n-resize").contains(&"col-resize") && alternatives("ns-resize").contains(&"n-resize"));
    }

    #[test]
    fn each_only_once() {
        for (index, (name, _)) in ALTERNATIVES.iter().enumerate() {
            assert!(ALTERNATIVES[..index].iter().all(|(other, _)| other != name));
            assert!(alternatives(name).len() <= 32);
        }
    }

    #[test]
    fn shapes_from_programs() {
        assert_eq!([0, 1, 16, 32, 36, 37, u32::MAX].map(shape), ["", "default", "grab", "all-scroll", "all-resize", "", ""]);
    }
}
