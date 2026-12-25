// SPDX-FileCopyrightText: 2000 Matthias Hölzer-Klüpfel <hoelzer@kde.org>
// SPDX-FileCopyrightText: 2014 Frederik Gladhorn <gladhorn@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Old X11 programs let the X server beep. The window manager knows what people want instead: a sound, or a flash of the
//! window or the screen. This tells it, in place of KDE's kaccess.
use anyhow::{Result, ensure};
use async_io::Async;
use saphirre_kde::service;
use std::os::fd::AsFd;
use x11rb::connection::{Connection as _, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{BoolCtrl, ConnectionExt as _, Control, EventType, ID, MapPart, SelectEventsAux, SetControlsRequest};
use x11rb::rust_connection::RustConnection;
use zbus::Connection;

const BELL: service::Place = ["org.kde.KWin", "/org/kde/KWin/Effect/SystemBell1", "org.kde.KWin.Effect.SystemBell1"];

/// Hear about beeps, and keep the server from making a noise itself.
fn listen(x: &RustConnection) -> Result<()> {
    ensure!(x.xkb_use_extension(1, 0)?.reply()?.supported, "the X server doesn't know XKB");
    let keyboard = u16::from(ID::USE_CORE_KBD);
    let nothing = MapPart::from(0u16);
    x.xkb_select_events(keyboard, EventType::from(0u16), EventType::BELL_NOTIFY, nothing, nothing, &SelectEventsAux::new())?.check()?;
    // Everything else stays as it is.
    let silent = SetControlsRequest { device_spec: keyboard, affect_enabled_controls: BoolCtrl::AUDIBLE_BELL_MASK, change_controls: Control::from(1u32 << 31), ..Default::default() };
    Ok(x.send_trait_request_without_reply(silent)?.check()?)
}

async fn work(bus: &Connection) -> Result<()> {
    // The settings start it again after a change. Nothing of what they say is ours.
    if !service::register(bus, "org.kde.kaccess").await? {
        return Ok(());
    }
    let (x, _) = x11rb::connect(None)?;
    listen(&x)?;
    let socket = Async::new(x.stream().as_fd().try_clone_to_owned()?)?;
    loop {
        while let Some(event) = x.poll_for_event()? {
            // Some only want to say that they would beep.
            if matches!(&event, Event::XkbBellNotify(e) if !e.event_only) {
                service::tell(bus, BELL, "triggerWindow", &()).await?;
            }
        }
        socket.readable().await?;
    }
}

fn main() -> Result<()> {
    service::run(async {
        let bus = service::session().await?;
        service::drive(&bus, work(&bus)).await
    })
}
