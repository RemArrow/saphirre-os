// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later

//! The X11 side: windows of GTK programs say where their menus are.
use anyhow::Result;
use async_io::Async;
use event_listener::Event as Notice;
use futures_lite::future;
use std::os::fd::{AsFd, OwnedFd};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, PropMode, Window};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        UTF8_STRING,
        _GTK_UNIQUE_BUS_NAME,
        _GTK_APPLICATION_OBJECT_PATH,
        _UNITY_OBJECT_PATH,
        _GTK_WINDOW_OBJECT_PATH,
        _GTK_APP_MENU_OBJECT_PATH,
        _GTK_MENUBAR_OBJECT_PATH,
        _KDE_NET_WM_APPMENU_SERVICE_NAME,
        _KDE_NET_WM_APPMENU_OBJECT_PATH,
        _NET_CLIENT_LIST,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_TOOLBAR,
        _NET_WM_WINDOW_TYPE_MENU,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_WINDOW_TYPE_UTILITY,
        _NET_WM_WINDOW_TYPE_SPLASH,
        _KDE_NET_WM_WINDOW_TYPE_OVERRIDE,
        _KDE_NET_WM_WINDOW_TYPE_TOPMENU,
    }
}

/// Where a program has the menus of a window.
#[derive(Clone, Debug)]
pub struct Program {
    pub service: String,
    /// For actions that start with "app.", "unity." and "win.".
    pub actions: [Option<String>; 3],
    /// A small menu for the whole program, and the menu bar.
    pub menus: [Option<String>; 2],
}

pub struct Desktop {
    x: RustConnection,
    socket: Async<OwnedFd>,
    atoms: Atoms,
    root: Window,
    /// While something is written, events can come in without anybody noticing.
    written: Notice,
}

impl Desktop {
    pub fn new() -> Result<Self> {
        let (x, number) = x11rb::connect(None)?;
        let atoms = Atoms::new(&x)?.reply()?;
        let root = x.setup().roots[number].root;
        x.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?.check()?;
        let socket = Async::new(x.stream().as_fd().try_clone_to_owned()?)?;
        Ok(Self { x, socket, atoms, root, written: Notice::new() })
    }

    pub fn windows(&self) -> Result<Vec<Window>> {
        let list = self.x.get_property(false, self.root, self.atoms._NET_CLIENT_LIST, AtomEnum::WINDOW, 0, u32::MAX / 4)?.reply()?;
        Ok(list.value32().map(Iterator::collect).unwrap_or_default())
    }

    pub async fn windows_changed(&self) -> Result<()> {
        loop {
            let written = self.written.listen();
            let mut changed = false;
            while let Some(event) = self.x.poll_for_event()? {
                changed |= matches!(event, Event::PropertyNotify(e) if e.atom == self.atoms._NET_CLIENT_LIST);
            }
            if changed {
                return Ok(());
            }
            let written = async {
                written.await;
                Ok(())
            };
            future::or(self.socket.readable(), written).await?;
        }
    }

    fn text(&self, window: Window, name: Atom) -> Result<Option<String>> {
        let value = self.x.get_property(false, window, name, self.atoms.UTF8_STRING, 0, 10_000)?.reply()?.value;
        let text = String::from_utf8_lossy(value.strip_suffix(&[0]).unwrap_or(&value)).into_owned();
        Ok(Some(text).filter(|t| !t.is_empty()))
    }

    /// Dialogs, panels and so on have no menus.
    fn normal(&self, window: Window) -> Result<bool> {
        let a = &self.atoms;
        let known = [
            a._NET_WM_WINDOW_TYPE_NORMAL,
            a._NET_WM_WINDOW_TYPE_DESKTOP,
            a._NET_WM_WINDOW_TYPE_DOCK,
            a._NET_WM_WINDOW_TYPE_TOOLBAR,
            a._NET_WM_WINDOW_TYPE_MENU,
            a._NET_WM_WINDOW_TYPE_DIALOG,
            a._NET_WM_WINDOW_TYPE_UTILITY,
            a._NET_WM_WINDOW_TYPE_SPLASH,
            a._KDE_NET_WM_WINDOW_TYPE_OVERRIDE,
            a._KDE_NET_WM_WINDOW_TYPE_TOPMENU,
        ];
        let types: Vec<u32> = self.x.get_property(false, window, a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, 0, 1024)?.reply()?.value32().map(Iterator::collect).unwrap_or_default();
        // The first one that somebody knows counts.
        Ok(types.iter().find(|t| known.contains(t)) == Some(&a._NET_WM_WINDOW_TYPE_NORMAL))
    }

    /// Nothing if the window has no menus for others.
    pub fn program(&self, window: Window) -> Result<Option<Program>> {
        let a = &self.atoms;
        let Some(service) = self.text(window, a._GTK_UNIQUE_BUS_NAME)? else { return Ok(None) };
        let menus = [self.text(window, a._GTK_APP_MENU_OBJECT_PATH)?, self.text(window, a._GTK_MENUBAR_OBJECT_PATH)?];
        if menus == [None, None] || !self.normal(window)? {
            return Ok(None);
        }
        let actions = [self.text(window, a._GTK_APPLICATION_OBJECT_PATH)?, self.text(window, a._UNITY_OBJECT_PATH)?, self.text(window, a._GTK_WINDOW_OBJECT_PATH)?];
        Ok(Some(Program { service, actions, menus }))
    }

    /// Tell the window manager where the menu is, or that there is none.
    pub fn announce(&self, window: Window, menu: Option<(&str, &str)>) -> Result<()> {
        let names = [self.atoms._KDE_NET_WM_APPMENU_SERVICE_NAME, self.atoms._KDE_NET_WM_APPMENU_OBJECT_PATH];
        match menu {
            Some((service, path)) => {
                for (name, text) in names.into_iter().zip([service, path]) {
                    self.x.change_property8(PropMode::REPLACE, window, name, AtomEnum::STRING, text.as_bytes())?;
                }
            }
            None => {
                for name in names {
                    self.x.delete_property(window, name)?;
                }
            }
        }
        self.x.flush()?;
        self.written.notify(usize::MAX);
        Ok(())
    }
}
