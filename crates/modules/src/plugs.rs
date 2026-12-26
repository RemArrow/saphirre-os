// SPDX-FileCopyrightText: 2024 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Says it when somebody plugs in a screen or something with USB, or pulls it out.
use crate::screens::{self, Screens};
use crate::usb::{self, Usb};
use crate::host::Ready;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::notify::{Event, Shown, Words};
use saphirre_kde::service::Offer;
use saphirre_kde::text::{Texts, fill};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use zbus::{Connection, interface};

/// A dock with several screens and other things is one thing.
const PAUSE: Duration = Duration::from_millis(500);
/// Some screens vanish for a moment when they go to sleep.
const SLEEP: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum What {
    Screen,
    Usb,
}

struct Plugs {
    bus: Connection,
    texts: Texts,
    /// What is on the screen now
    shown: HashMap<(What, bool), Shown>,
    /// Until then, nobody hears about more of the same.
    quiet: [Option<Instant>; 2],
}

impl Plugs {
    async fn close(&mut self, what: What, is_new: bool) {
        if let Some(shown) = self.shown.remove(&(what, is_new)) {
            let _ = shown.close().await;
        }
    }

    /// Whether to be quiet about it. If not, the next ones have to be.
    fn is_quiet(&mut self, is_new: bool) -> bool {
        let quiet = &mut self.quiet[usize::from(is_new)];
        let is_quiet = quiet.is_some_and(|q| Instant::now() < q);
        if !is_quiet {
            *quiet = Some(Instant::now() + PAUSE);
        }
        is_quiet
    }

    async fn say(&mut self, what: What, is_new: bool, name: &str) {
        // Whoever plugs it in again knows that it was out.
        self.close(what, !is_new).await;
        if what == What::Usb {
            self.close(what, is_new).await;
        }
        let (icon, title, text) = match (what, is_new) {
            (What::Screen, true) => ("video-display-add", "Display Detected", "A display has been connected."),
            (What::Screen, false) => ("video-display-remove", "Display Removed", "A display has been disconnected."),
            (What::Usb, true) if name.is_empty() => ("drive-removable-media-usb", "USB Device Detected", "A USB device has been connected."),
            (What::Usb, true) => ("drive-removable-media-usb", "USB Device Detected", "%1 has been connected."),
            (What::Usb, false) if name.is_empty() => ("drive-removable-media-usb", "USB Device Removed", "A USB device has been disconnected."),
            (What::Usb, false) => ("drive-removable-media-usb", "USB Device Removed", "%1 has been disconnected."),
        };
        let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let words = Words { title: self.texts.get("@title:notifications", title), text: fill(&self.texts.get("", text), &[&name]), icon: icon.into(), ..Words::default() };
        let event = Event::new("plasma_workspace", if is_new { "deviceAdded" } else { "deviceRemoved" });
        match Shown::new(&self.bus, &event, words).await {
            Ok(shown) => self.shown.extend(shown.map(|s| ((what, is_new), s))),
            Err(e) => eprintln!("{title}: {e:#}"),
        }
    }
}

/// The panel shows new disks itself, and closes our message then.
struct Dismiss(Sender<()>);

#[interface(name = "org.kde.plasma.devicenotifications")]
impl Dismiss {
    #[zbus(name = "dismissUsbDeviceAdded")]
    fn dismiss_usb_device_added(&self) { let _ = self.0.try_send(()); }
}

enum News {
    Screens(Vec<screens::News>),
    Usb(usb::News),
    /// This screen hasn't come back.
    Gone,
    Dismiss,
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let (dismiss, dismissed) = async_channel::bounded(1);
    let _offer = Offer::new(&bus, "/modules/devicenotifications", Dismiss(dismiss)).await?;
    drop(ready);
    let mut plugs = Plugs { bus, texts: Texts::load("kded_devicenotifications"), shown: HashMap::new(), quiet: [None; 2] };
    let mut screens = Screens::new().await.inspect_err(|e| eprintln!("nobody says which screens there are: {e:#}")).ok();
    let mut count = screens.as_ref().map_or(0, Screens::count);
    let usb = Usb::new()?;
    // Those that people can pull out, with their names
    let mut names: HashMap<String, String> = HashMap::new();
    // Screens that have gone, and when that is sure
    let mut going: Vec<(String, Instant)> = Vec::new();
    loop {
        let some = async {
            match &mut screens {
                Some(screens) => screens.next().await.map(News::Screens),
                None => future::pending().await,
            }
        };
        let first = going.first().map(|(_, time)| *time);
        let gone = async {
            match first {
                Some(time) => Timer::at(time).await,
                None => future::pending().await,
            };
            Ok(News::Gone)
        };
        let dismissed = async { dismissed.recv().await.map(|()| News::Dismiss).context("nobody can close it") };
        let next = future::or(some, future::or(async { usb.next().await.map(News::Usb) }, future::or(dismissed, gone))).await?;
        let is_any = |count: usize| count > 0;
        match next {
            News::Screens(all) => {
                for news in all {
                    match news {
                        screens::News::Come(screen) if screen.is_external() => {
                            let before = going.len();
                            going.retain(|(id, _)| *id != screen.id);
                            if going.len() == before {
                                let had_one = is_any(std::mem::replace(&mut count, screens.as_ref().map_or(0, Screens::count)));
                                // Without any screen, nobody has seen how it went.
                                if !plugs.is_quiet(true) && had_one {
                                    plugs.say(What::Screen, true, "").await;
                                }
                            }
                        }
                        screens::News::Gone(screen) if screen.is_external() => going.push((screen.id, Instant::now() + SLEEP)),
                        _ => {}
                    }
                }
            }
            News::Gone => {
                going.remove(0);
                count = screens.as_ref().map_or(0, Screens::count);
                if !is_any(count) {
                    plugs.close(What::Screen, false).await;
                }
                if !plugs.is_quiet(false) && is_any(count) {
                    plugs.say(What::Screen, false, "").await;
                }
            }
            News::Dismiss => plugs.close(What::Usb, true).await,
            News::Usb(usb::News::Come(path, name)) => {
                names.insert(path, name.clone());
                if !plugs.is_quiet(true) {
                    plugs.say(What::Usb, true, &name).await;
                }
            }
            News::Usb(usb::News::Gone(path)) => {
                if let Some(name) = names.remove(&path) && !plugs.is_quiet(false) {
                    plugs.say(What::Usb, false, &name).await;
                }
            }
        }
    }
}
