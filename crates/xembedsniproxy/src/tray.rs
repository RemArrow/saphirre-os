// SPDX-FileCopyrightText: 2015 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2019 Konrad Materka <materka@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The X11 side: windows of tray icons live in an invisible window of ours.
use crate::picture::{Picture, picture};
use anyhow::{Context, Result, bail};
use std::env;
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyError;
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::damage::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// Bigger windows become this small. They aren't made bigger, because some programs draw nonsense then.
const SIZE: u16 = 32;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        MANAGER,
        UTF8_STRING,
        _NET_SYSTEM_TRAY_OPCODE,
        _NET_SYSTEM_TRAY_VISUAL,
        _NET_WM_NAME,
        _NET_WM_WINDOW_OPACITY,
        _XEMBED,
    }
}

pub struct Tray {
    pub x: RustConnection,
    pub atoms: Atoms,
    pub owner: Window,
    root: Window,
    depth: u8,
    visual: Visualid,
    colormap: Colormap,
    black: u32,
    wayland: bool,
}

/// A window that is in the tray.
#[derive(Clone, Copy)]
pub struct Icon {
    pub window: Window,
    pub damage: damage::Damage,
    container: Window,
    /// Some programs look at events that others send, some only at those of the mouse.
    direct: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Left = 1,
    Middle,
    Right,
    Up,
    Down,
    ScrollLeft,
    ScrollRight,
}

type Answer<T> = std::result::Result<T, ReplyError>;

impl Tray {
    /// Become the tray of this X server. Nothing if there is one.
    pub fn new() -> Result<Option<Self>> {
        let (x, number) = x11rb::connect(None)?;
        x.extension_information(damage::X11_EXTENSION_NAME)?.context("the X server doesn't tell when windows change")?;
        x.damage_query_version(1, 1)?;
        x.composite_query_version(0, 4)?;
        let atoms = Atoms::new(&x)?.reply()?;
        let screen = x.setup().roots[number].clone();
        let root = screen.root;
        // With transparency, if there is any.
        let better = screen.allowed_depths.iter().find(|d| d.depth == 32).and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR)).map(|v| v.visual_id);
        let (mut depth, mut visual, mut colormap, mut black) = (screen.root_depth, screen.root_visual, screen.default_colormap, screen.black_pixel);
        if let Some(better) = better.filter(|v| *v != visual) {
            (depth, visual, colormap) = (32, better, x.generate_id()?);
            x.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?;
            black = x.alloc_color(colormap, 0, 0, 0)?.reply()?.pixel;
        }
        let selection = x.intern_atom(false, format!("_NET_SYSTEM_TRAY_S{number}").as_bytes())?.reply()?.atom;
        if x.get_selection_owner(selection)?.reply()?.owner != x11rb::NONE {
            return Ok(None);
        }
        let owner = x.generate_id()?;
        let looks = CreateWindowAux::new().override_redirect(1).event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY);
        x.create_window(x11rb::COPY_DEPTH_FROM_PARENT, owner, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, x11rb::COPY_FROM_PARENT, &looks)?;
        // Icons need to know this before they come.
        x.change_property32(PropMode::REPLACE, owner, atoms._NET_SYSTEM_TRAY_VISUAL, AtomEnum::VISUALID, &[visual])?.check()?;
        let time = loop {
            if let x11rb::protocol::Event::PropertyNotify(e) = x.wait_for_event()? && e.window == owner {
                break e.time;
            }
        };
        x.set_selection_owner(owner, selection, time)?;
        if x.get_selection_owner(selection)?.reply()?.owner != owner {
            return Ok(None);
        }
        let news = ClientMessageEvent::new(32, root, atoms.MANAGER, [time, selection, owner, 0, 0]);
        x.send_event(false, root, EventMask::STRUCTURE_NOTIFY, news)?;
        x.flush()?;
        Ok(Some(Self { x, atoms, owner, root, depth, visual, colormap, black, wayland: env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland") }))
    }

    /// Take a window in. Fails if it is gone already.
    pub fn embed(&self, window: Window) -> Result<Icon> {
        let x = &self.x;
        let damage = x.generate_id()?;
        x.damage_create(damage, window, damage::ReportLevel::NON_EMPTY)?.check()?;
        x.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY))?.check()?;
        let container = x.generate_id()?;
        let events = EventMask::STRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
        let looks = CreateWindowAux::new().background_pixel(self.black).border_pixel(self.black).override_redirect(1).event_mask(events).colormap(self.colormap);
        x.create_window(self.depth, container, self.root, 0, 0, SIZE, SIZE, 0, WindowClass::INPUT_OUTPUT, self.visual, &looks)?;
        x.change_property8(PropMode::REPLACE, container, AtomEnum::WM_CLASS, AtomEnum::STRING, b"xembedsniproxy\0xembedsniproxy\0")?;
        let mut icon = Icon { window, damage, container, direct: true };
        // It has to be there, or programs don't draw. Nobody sees it, and clicks go through it.
        self.catch_clicks(&icon, false)?;
        x.change_property32(PropMode::REPLACE, container, self.atoms._NET_WM_WINDOW_OPACITY, AtomEnum::CARDINAL, &[0])?;
        x.map_window(container)?;
        x.reparent_window(window, container, 0, 0)?;
        x.composite_redirect_window(window, composite::Redirect::MANUAL)?;
        // If we end unexpectedly, the window goes back to where it was.
        x.change_save_set(SetMode::INSERT, window)?;
        let embedded = ClientMessageEvent::new(32, window, self.atoms._XEMBED, [CURRENT_TIME, 0, 0, container, 0]);
        x.send_event(false, window, EventMask::NO_EVENT, embedded)?;
        x.configure_window(window, &ConfigureWindowAux::new().x(0).y(0))?;
        let (width, height) = self.size(window)?;
        x.map_window(window)?;
        x.clear_area(false, window, 0, 0, width, height)?;
        icon.direct = self.wants_clicks(window)?;
        x.flush()?;
        Ok(icon)
    }

    pub fn release(&self, icon: &Icon) -> Result<()> {
        self.x.destroy_window(icon.container)?;
        self.x.flush()?;
        Ok(())
    }

    fn wants_clicks(&self, window: Window) -> Answer<bool> {
        let Some(a) = gone_is_none(self.x.get_window_attributes(window)?.reply())? else { return Ok(false) };
        if a.all_event_masks.contains(EventMask::BUTTON_PRESS) {
            return Ok(true);
        } else if a.do_not_propagate_mask.contains(EventMask::BUTTON_PRESS) {
            return Ok(false);
        }
        let children = gone_is_none(self.x.query_tree(window)?.reply())?.map(|t| t.children).unwrap_or_default();
        for child in children {
            if self.wants_clicks(child)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Only for the moment of a click.
    fn catch_clicks(&self, icon: &Icon, on: bool) -> Result<()> {
        let size = if on { SIZE } else { 0 };
        let area = Rectangle { x: 0, y: 0, width: size, height: size };
        self.x.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, icon.container, 0, 0, &[area])?;
        self.x.configure_window(icon.container, &ConfigureWindowAux::new().stack_mode(if on { StackMode::ABOVE } else { StackMode::BELOW }))?;
        Ok(())
    }

    pub fn resize(&self, window: Window, width: u16, height: u16) -> Result<()> {
        self.x.configure_window(window, &ConfigureWindowAux::new().width(u32::from(width.clamp(1, SIZE))).height(u32::from(height.clamp(1, SIZE))))?;
        Ok(())
    }

    fn size(&self, window: Window) -> Result<(u16, u16)> {
        let size = gone_is_none(self.x.get_geometry(window)?.reply())?.map_or((0, 0), |g| (g.width, g.height));
        if (1..=SIZE).contains(&size.0) && (1..=SIZE).contains(&size.1) {
            return Ok(size);
        }
        self.resize(window, SIZE, SIZE)?;
        Ok((SIZE, SIZE))
    }

    pub fn picture(&self, window: Window) -> Result<Option<Picture>> {
        let (width, height) = self.size(window)?;
        let Some(image) = gone_is_none(self.x.get_image(ImageFormat::Z_PIXMAP, window, 0, 0, width, height, !0)?.reply())? else { return Ok(None) };
        let setup = self.x.setup();
        let bits = setup.pixmap_formats.iter().find(|f| f.depth == image.depth).map_or(0, |f| f.bits_per_pixel);
        let mut data = image.data;
        // Servers on other computers can count the other way round.
        if (setup.image_byte_order == ImageOrder::LSB_FIRST) != cfg!(target_endian = "little") {
            data.chunks_mut(usize::from(bits / 8).max(1)).for_each(<[u8]>::reverse);
        }
        Ok(picture(&data, width.into(), height.into(), image.depth, bits))
    }

    /// The name that the window would have in the list of windows.
    pub fn title(&self, window: Window) -> Result<String> {
        for name in [self.atoms._NET_WM_NAME, AtomEnum::WM_NAME.into()] {
            let Some(p) = gone_is_none(self.x.get_property(false, window, name, AtomEnum::ANY, 0, 1024)?.reply())? else { break };
            let text = if p.type_ == u32::from(AtomEnum::STRING) { p.value.iter().map(|&b| char::from(b)).collect() } else { String::from_utf8_lossy(&p.value).into_owned() };
            let text = text.split('\0').next().unwrap_or_default();
            if !text.is_empty() {
                return Ok(text.into());
            }
        }
        Ok(String::new())
    }

    /// Wine cuts transparent parts out of the window. Then the first point that is there, seen from the corner, is clicked.
    fn click_point(&self, window: Window) -> Result<(i16, i16)> {
        let (width, height) = self.size(window)?;
        let middle = ((width / 2) as i16, (height / 2) as i16);
        let Some(extents) = gone_is_none(self.x.shape_query_extents(window)?.reply())? else { return Ok(middle) };
        let Some(areas) = gone_is_none(self.x.shape_get_rectangles(window, shape::SK::BOUNDING)?.reply())? else { return Ok(middle) };
        if !extents.bounding_shaped {
            return Ok(middle);
        }
        let far = |x: i16, y: i16| i32::from(x).pow(2) + i32::from(y).pow(2);
        let limit = i32::from(width).pow(2) + i32::from(height).pow(2);
        Ok(areas.rectangles.iter().filter(|r| far(r.x, r.y) < limit).min_by_key(|r| far(r.x, r.y)).map_or(middle, |r| (r.x, r.y)))
    }

    /// GTK checks that the mouse really is on the window. So the window goes to the mouse for a moment.
    /// True if `rest` has to be called a little later.
    pub fn click(&self, icon: &Icon, button: Button, x: i32, y: i32) -> Result<bool> {
        let (c, window) = (&self.x, icon.window);
        if gone_is_none(c.get_geometry(window)?.reply())?.is_none() {
            bail!("the window is gone");
        }
        let (dx, dy) = self.click_point(window)?;
        let place = if button as u8 >= Button::Up as u8 {
            // The panel doesn't say where it was.
            let mouse = c.query_pointer(window)?.reply()?;
            (mouse.root_x.into(), mouse.root_y.into())
        } else {
            (x - i32::from(dx), y - i32::from(dy))
        };
        c.configure_window(icon.container, &ConfigureWindowAux::new().x(place.0).y(place.1))?;
        self.catch_clicks(icon, true)?;
        if self.wayland {
            c.warp_pointer(x11rb::NONE, window, 0, 0, 0, 0, dx, dy)?;
        }
        for (kind, mask) in [(BUTTON_PRESS_EVENT, EventMask::BUTTON_PRESS), (BUTTON_RELEASE_EVENT, EventMask::BUTTON_RELEASE)] {
            if icon.direct {
                let event = ButtonPressEvent { response_type: kind, detail: button as u8, sequence: 0, time: CURRENT_TIME, root: self.root, event: window, child: x11rb::NONE, root_x: x as i16, root_y: y as i16, event_x: dx, event_y: dy, state: KeyButMask::default(), same_screen: true };
                c.send_event(false, window, mask, event)?;
            } else {
                c.xtest_fake_input(kind, button as u8, CURRENT_TIME, x11rb::NONE, 0, 0, 0)?;
            }
        }
        // On Wayland a click goes to the compositor and back first.
        let later = !icon.direct && self.wayland;
        if !later {
            self.catch_clicks(icon, false)?;
        }
        c.flush()?;
        Ok(later)
    }

    pub fn rest(&self, icon: &Icon) -> Result<()> {
        self.catch_clicks(icon, false)?;
        self.x.flush()?;
        Ok(())
    }

    /// Say when it changes again.
    pub fn seen(&self, icon: &Icon) -> Result<()> {
        self.x.damage_subtract(icon.damage, x11rb::NONE, x11rb::NONE)?;
        Ok(())
    }

    /// Nobody needs an answer to what the tray's selection contains, but they have to get one.
    pub fn refuse(&self, e: &SelectionRequestEvent) -> Result<()> {
        let answer = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target, property: x11rb::NONE };
        self.x.send_event(false, e.requestor, EventMask::NO_EVENT, answer)?;
        Ok(())
    }
}

/// Windows can go at any time.
fn gone_is_none<T>(answer: Answer<T>) -> Answer<Option<T>> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(ReplyError::X11Error(_)) => Ok(None),
        Err(e) => Err(e),
    }
}
