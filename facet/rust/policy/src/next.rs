// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who gets the keyboard after the active window is gone, or on another virtual desktop.

/// The windows that come into question, and whether there is such a one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Successors {
    /// The keyboard follows clicks, not only the pointer.
    pub clicks: bool,
    pub showing_desktop: bool,
    /// The user wants the window below the pointer to be next.
    pub prefers_pointer: bool,
    pub wallpaper: bool,
    /// Something is below the pointer, but it can be the wallpaper or the window that goes.
    pub pointed: bool,
    pub pointed_unfit: bool,
    /// The only window that a dialog belongs to can be used.
    pub parent: bool,
    pub recent: bool,
    /// The active window can be seen on the desktop.
    pub active: bool,
    /// And the user carries it along to this desktop.
    pub carried: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    None,
    Wallpaper,
    Pointed,
    Parent,
    Recent,
    Active,
}

impl Successors {
    fn pointed(&self) -> bool { self.prefers_pointer && self.pointed && !self.pointed_unfit }

    fn wallpaper(&self) -> Next { if self.wallpaper { Next::Wallpaper } else { Next::None } }

    /// After the active window is gone.
    pub fn after(&self) -> Next {
        match () {
            _ if !self.clicks => Next::None,
            _ if self.showing_desktop && self.wallpaper => Next::Wallpaper,
            _ if self.pointed() => Next::Pointed,
            _ if self.parent => Next::Parent,
            _ if self.recent => Next::Recent,
            _ => self.wallpaper(),
        }
    }

    /// On another desktop. Without clicks, a window that is on all desktops keeps the keyboard.
    pub fn arriving(&self) -> Next {
        match () {
            _ if self.active && (self.carried || !self.clicks) => Next::Active,
            _ if self.clicks && self.pointed() => Next::Pointed,
            _ if self.clicks && self.recent => Next::Recent,
            _ => self.wallpaper(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Successors = Successors {
        clicks: true, showing_desktop: true, prefers_pointer: true, wallpaper: true, pointed: true, pointed_unfit: false,
        parent: true, recent: true, active: true, carried: true,
    };

    #[test]
    fn after_a_window() {
        assert_eq!(ALL.after(), Next::Wallpaper);
        let normal = Successors { showing_desktop: false, ..ALL };
        assert_eq!(normal.after(), Next::Pointed);
        assert_eq!(Successors { pointed_unfit: true, ..normal }.after(), Next::Parent);
        assert_eq!(Successors { prefers_pointer: false, parent: false, ..normal }.after(), Next::Recent);
        assert_eq!(Successors { clicks: true, wallpaper: true, ..Default::default() }.after(), Next::Wallpaper);
        assert_eq!(Successors { clicks: true, showing_desktop: true, ..Default::default() }.after(), Next::None);
        assert_eq!(Successors { clicks: false, ..ALL }.after(), Next::None);
    }

    #[test]
    fn on_another_desktop() {
        assert_eq!(ALL.arriving(), Next::Active);
        let other = Successors { carried: false, ..ALL };
        assert_eq!(other.arriving(), Next::Pointed);
        assert_eq!(Successors { pointed_unfit: true, ..other }.arriving(), Next::Recent);
        assert_eq!(Successors { clicks: false, ..other }.arriving(), Next::Active);
        assert_eq!(Successors { clicks: false, active: false, ..other }.arriving(), Next::Wallpaper);
        assert_eq!(Successors { recent: true, ..Default::default() }.arriving(), Next::None);
    }
}
