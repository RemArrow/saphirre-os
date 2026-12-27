// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

fn names(component: &str) -> &'static [&'static str] {
    match component {
        "/component/mediacontrol" => &["stopmedia", "nextmedia", "previousmedia", "playpausemedia", "pausemedia", "playmedia"],
        "/component/kmix" => &["mute", "decrease_volume", "increase_volume"],
        "/component/org_kde_powerdevil" => &["Increase Screen Brightness", "Decrease Screen Brightness",
            "Increase Keyboard Brightness", "Decrease Keyboard Brightness", "Toggle Keyboard Backlight", "Turn Off Screen", "Sleep", "Hibernate"],
        "/component/KDE_Keyboard_Layout_Switcher" => &["Switch to Next Keyboard Layout", "Switch to Last-Used Keyboard Layout", "Switch keyboard layout to "],
        "/component/kcm_touchpad" => &["Toggle Touchpad", "Enable Touchpad", "Disable Touchpad"],
        "/component/kwin" => &["view_zoom_in", "view_zoom_out", "view_actual_size"],
        _ => &[],
    }
}

// KDE's expressions are unanchored.
pub fn allowed(component: &str, name: Option<&str>) -> bool {
    names(component).iter().any(|pattern| name.is_none_or(|s| s.contains(pattern)))
}

pub fn shortcut(key: i32, mut modifiers: i32, shift: i32, allow_shift: bool) -> i32 {
    if !allow_shift { modifiers &= !shift; }
    if modifiers & !shift == 0 && (32..=126).contains(&key) { return 0; }
    key | modifiers
}
