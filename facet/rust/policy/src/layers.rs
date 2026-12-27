// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which windows are in front of which others, whoever was raised last.

/// From back to front. The numbers are those of KWin's `Layer`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Desktop,
    Below,
    Normal,
    Above,
    Notification,
    /// Full screen, as long as people use it
    Active,
    Popup,
    CriticalNotification,
    OnScreenDisplay,
    Overlay,
}

/// What a window is, as far as its layer depends on it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Window {
    pub outline: bool,
    /// It takes care of itself, or belongs to the compositor.
    pub on_its_own: bool,
    pub picture_in_picture: bool,
    pub keyboard: bool,
    /// The screen is locked, and this may be seen all the same.
    pub over_lock: bool,
    pub desktop: bool,
    pub splash: bool,
    pub panel: bool,
    pub popup: bool,
    pub on_screen_display: bool,
    pub notification: bool,
    pub critical: bool,
    pub keep_below: bool,
    pub active_full_screen: bool,
    pub keep_above: bool,
}

impl Window {
    /// The first thing that is true decides.
    pub fn layer(&self) -> Layer {
        if self.outline {
            Layer::Normal
        } else if self.on_its_own {
            Layer::Overlay
        } else if self.picture_in_picture {
            Layer::Popup
        } else if self.keyboard || self.over_lock {
            Layer::Overlay
        } else if self.desktop {
            Layer::Desktop
        } else if self.splash {
            // Nothing that says that a program starts gets in the way of everything else.
            Layer::Normal
        } else if self.panel {
            Layer::Above
        } else if self.popup {
            Layer::Popup
        } else if self.on_screen_display {
            Layer::OnScreenDisplay
        } else if self.notification {
            Layer::Notification
        } else if self.critical {
            Layer::CriticalNotification
        } else if self.keep_below {
            Layer::Below
        } else if self.active_full_screen {
            Layer::Active
        } else if self.keep_above {
            Layer::Above
        } else {
            Layer::Normal
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_in_front() {
        let any = Window::default();
        assert_eq!(any.layer(), Layer::Normal);
        assert_eq!(Window { keep_above: true, ..any }.layer(), Layer::Above);
        assert_eq!(Window { keep_above: true, keep_below: true, ..any }.layer(), Layer::Below);
        assert_eq!(Window { keep_below: true, active_full_screen: true, ..any }.layer(), Layer::Below);
        assert_eq!(Window { keep_above: true, active_full_screen: true, ..any }.layer(), Layer::Active);
        // What people wish doesn't matter for windows with a job.
        assert_eq!(Window { panel: true, keep_below: true, ..any }.layer(), Layer::Above);
        assert_eq!(Window { desktop: true, keep_above: true, ..any }.layer(), Layer::Desktop);
        assert_eq!(Window { splash: true, keep_above: true, ..any }.layer(), Layer::Normal);
        assert_eq!(Window { desktop: true, over_lock: true, ..any }.layer(), Layer::Overlay);
        assert_eq!(Window { outline: true, on_its_own: true, ..any }.layer(), Layer::Normal);
        assert!(Layer::Desktop < Layer::Below && Layer::OnScreenDisplay < Layer::Overlay && Layer::Overlay as i32 == 9);
    }
}
