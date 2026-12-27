// SPDX-FileCopyrightText: 2018 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2023 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL

//! Whether the computer is a tablet right now. Laptops that fold have a switch that says so. Without one, it is a tablet
//! as long as it has a touchscreen and neither a mouse nor a touchpad.

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Device {
    pub touch: bool,
    pub pointer: bool,
    /// A real one, not one that a program or a test pretends to have.
    pub real: bool,
    /// udev's rules say that it doesn't matter for this.
    pub ignored: bool,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Guess {
    /// There is a touchscreen, so it could be a tablet at times.
    pub available: bool,
    pub tablet: bool,
}

pub fn guess(devices: &[Device]) -> Guess {
    let any = |kind: fn(&Device) -> bool| devices.iter().any(|device| kind(device) && device.real && !device.ignored);
    let touch = any(|device| device.touch);
    Guess { available: touch, tablet: touch && !any(|device| device.pointer) }
}

/// Whether it takes another guess when a device comes or goes.
pub fn matters(switch: bool, touch: bool, pointer: bool) -> bool { !switch && (touch || pointer) }

/// What the settings say.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Auto,
    Never,
    Always,
}

impl Mode {
    /// Anything unknown means automatic, also "On" with a capital letter.
    pub fn read(setting: &[u16]) -> Self {
        let is = |word: &str| setting.iter().copied().eq(word.encode_utf16());
        if is("on") { Mode::Always } else if is("off") { Mode::Never } else { Mode::Auto }
    }

    pub fn effective(self, tablet: bool) -> bool { self == Mode::Always || self == Mode::Auto && tablet }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOUCH: Device = Device { touch: true, pointer: false, real: true, ignored: false };
    const MOUSE: Device = Device { touch: false, pointer: true, ..TOUCH };

    #[test]
    fn guessing() {
        assert_eq!(guess(&[]), Guess { available: false, tablet: false });
        assert_eq!(guess(&[TOUCH]), Guess { available: true, tablet: true });
        assert_eq!(guess(&[MOUSE, TOUCH]), Guess { available: true, tablet: false });
        assert_eq!(guess(&[MOUSE]), Guess { available: false, tablet: false });
        assert_eq!(guess(&[TOUCH, Device { ignored: true, ..MOUSE }]), Guess { available: true, tablet: true });
        assert_eq!(guess(&[TOUCH, Device { real: false, ..MOUSE }]), Guess { available: true, tablet: true });
        assert_eq!(guess(&[Device { real: false, ..TOUCH }]), Guess { available: false, tablet: false });
        // One device that is both
        assert_eq!(guess(&[Device { pointer: true, ..TOUCH }]), Guess { available: true, tablet: false });
    }

    #[test]
    fn devices_that_matter() {
        assert!(matters(false, true, false) && matters(false, false, true));
        assert!(!matters(false, false, false) && !matters(true, true, true));
    }

    #[test]
    fn settings() {
        let read = |text: &str| Mode::read(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(["on", "off", "auto", "", "On", "one", "o"].map(read), [Mode::Always, Mode::Never, Mode::Auto, Mode::Auto, Mode::Auto, Mode::Auto, Mode::Auto]);
        assert!(Mode::Always.effective(false) && !Mode::Never.effective(true));
        assert!(Mode::Auto.effective(true) && !Mode::Auto.effective(false));
    }
}
