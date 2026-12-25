// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells the user about batteries and the cord, in KDE's words: they are translated.
use crate::battery::Step;
use crate::bus::Order;
use crate::mind::Notice;
use crate::senses::Device;
use crate::settings::Deed;
use crate::world::complain;
use anyhow::Result;
use async_channel::{Receiver, Sender};
use futures_lite::{StreamExt, future};
use saphirre_kde::notify::{Event, PLACE, Words};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use std::collections::BTreeMap;
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, MessageStream};

#[derive(Clone, Debug)]
pub enum Say {
    Step(Step),
    Notice(Notice),
    Low(Device),
}

/// Messages that can go away or change
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Low,
    Critical,
    Plugged,
    Unplugged,
}

impl Kind {
    fn event(self) -> &'static str {
        match self {
            Self::Low => "lowbattery",
            Self::Critical => "criticalbattery",
            Self::Plugged => "pluggedin",
            Self::Unplugged => "unplugged",
        }
    }

    /// Instead of the one from the settings
    fn urgency(self) -> Option<i32> {
        match self {
            Self::Low => Some(2),
            Self::Critical => None,
            Self::Plugged | Self::Unplugged => Some(0),
        }
    }
}

fn low(texts: &Texts, percent: i32, plugged: bool) -> Words {
    let text = if plugged { "Ensure that the power cord is plugged in all the way and provides enough power." } else { "Plug in the power cord." };
    Words { title: number(texts, "", "Battery Low (%1% Remaining)", percent), text: texts.get("", text), stays: true, ..Words::default() }
}

fn number(texts: &Texts, context: &str, text: &str, percent: i32) -> String { texts.get(context, text).replacen("%1", &percent.to_string(), 1) }

fn critical(texts: &Texts, percent: i32, then: Deed) -> Words {
    let (text, button) = match then {
        Deed::ShutDown => ("The system will shut down in 60 seconds.", Some(("@action:button Shut down without waiting for the battery critical timer", "Shut Down Now"))),
        Deed::Hibernate => ("The system will hibernate in 60 seconds.", Some(("@action:button Enter hibernation mode without waiting for the battery critical timer", "Hibernate Now"))),
        Deed::Sleep => ("The system will go to sleep in 60 seconds.", Some(("@action:button Suspend to ram without waiting for the battery critical timer", "Sleep Now"))),
        _ => ("Please save your work.", None),
    };
    let cancel = ("Cancel timeout that will automatically put system to sleep because of low battery", "Cancel");
    let buttons = button.into_iter().chain([cancel]).map(|(context, text)| texts.get(context, text)).collect();
    Words { title: number(texts, "", "Battery Critical (%1% Remaining)", percent), text: texts.get("", text), buttons, stays: true, ..Words::default() }
}

fn device(texts: &Texts, device: &Device) -> Words {
    let (context, title, icon) = match device.kind {
        5 => ("", "Mouse Battery Low (%1% Remaining)", "input-mouse"),
        6 => ("", "Keyboard Battery Low (%1% Remaining)", "input-keyboard"),
        8 => ("", "Phone Battery Low (%1% Remaining)", "phone-battery"),
        17 => ("The battery in an external device", "Device Battery Low (%1% Remaining)", "audio-headset-battery"),
        19 => ("The battery in an external device", "Device Battery Low (%1% Remaining)", "audio-headphones-battery"),
        _ if device.is_bluetooth() => ("", "Bluetooth Device Battery Low (%1% Remaining)", "preferences-system-bluetooth"),
        _ => ("The battery in an external device", "Device Battery Low (%1% Remaining)", "battery-caution"),
    };
    let name = if device.maker.is_empty() { device.name.clone() } else { format!("{} {}", device.maker, device.name) };
    let text = if device.rechargeable { "The battery in “%1” is running low. Please recharge the battery." } else { "The battery in “%1” is running low." };
    let text = texts.get("Placeholder is device name", text).replacen("%1", &name, 1);
    Words { title: number(texts, context, title, device.percent), text, icon: icon.into(), ..Words::default() }
}

struct Shown {
    id: u32,
    /// For another number in the title
    step: Step,
}

struct Speaker {
    bus: Connection,
    texts: Texts,
    shown: BTreeMap<Kind, Shown>,
}

impl Speaker {
    async fn show(&self, event: &str, words: Words, urgency: Option<i32>, instead_of: u32) -> Option<u32> {
        let event = Event::new("powerdevil", event);
        if instead_of == 0 {
            // It plays to the end by itself.
            drop(event.sound());
        }
        let mut message = event.message(words)?;
        message.1 = instead_of;
        message.6.extend(urgency.map(|u| ("urgency", Value::I32(u))));
        let reply = complain("Nobody shows messages", service::ask(&self.bus, PLACE, "Notify", &message).await)?;
        reply.body().deserialize().ok()
    }

    async fn close(&mut self, kind: Kind) {
        if let Some(shown) = self.shown.remove(&kind) {
            complain("Can't close a message", service::tell(&self.bus, PLACE, "CloseNotification", &shown.id).await);
        }
    }

    async fn warn(&mut self, step: Step) {
        let (kind, words) = match step {
            Step::CloseLow => return self.close(Kind::Low).await,
            Step::CloseCritical => return self.close(Kind::Critical).await,
            Step::RenameLow(percent) | Step::RenameCritical(percent) => {
                let kind = if matches!(step, Step::RenameLow(_)) { Kind::Low } else { Kind::Critical };
                let Some(shown) = self.shown.get(&kind) else { return };
                let words = match shown.step {
                    Step::ShowCritical { then, .. } => critical(&self.texts, percent, then),
                    Step::ShowLow { plugged, .. } => low(&self.texts, percent, plugged),
                    _ => return,
                };
                self.show(kind.event(), words, kind.urgency(), shown.id).await;
                return;
            }
            Step::ShowLow { percent, plugged } => (Kind::Low, low(&self.texts, percent, plugged)),
            Step::ShowCritical { percent, then } => (Kind::Critical, critical(&self.texts, percent, then)),
        };
        self.close(kind).await;
        self.keep(kind, words, step).await;
    }

    async fn keep(&mut self, kind: Kind, words: Words, step: Step) {
        if let Some(id) = self.show(kind.event(), words, kind.urgency(), 0).await {
            self.shown.insert(kind, Shown { id, step });
        }
    }

    async fn tell(&mut self, notice: Notice) {
        let words = |title: &str, text: &str| Words { title: self.texts.get("", title), text: self.texts.get("", text), ..Words::default() };
        let (kind, other, words) = match notice {
            Notice::PluggedIn { saved: true } => (Kind::Plugged, Kind::Unplugged, words("Power Cord Plugged In", "The computer will no longer go to sleep.")),
            Notice::PluggedIn { saved: false } => (Kind::Plugged, Kind::Unplugged, words("Running on AC Power", "The power cord has been plugged in.")),
            Notice::Unplugged => (Kind::Unplugged, Kind::Plugged, words("Running on Battery Power", "The power cord has been unplugged.")),
            Notice::Full => {
                self.show("fullbattery", words("Charging Complete", "Battery now fully charged."), None, 0).await;
                return;
            }
            Notice::AnotherBattery => {
                self.show("pluggedin", words("Extra Battery Added", "The system will no longer go to sleep."), None, 0).await;
                return;
            }
        };
        self.close(other).await;
        self.keep(kind, words, Step::CloseLow).await;
    }

    /// Whether this message was one of the warnings, and the critical one
    fn gone(&mut self, id: u32) -> Option<Kind> {
        let kind = *self.shown.iter().find(|(_, s)| s.id == id)?.0;
        self.shown.remove(&kind);
        Some(kind)
    }
}

/// Says one after the other, and tells the main loop what the user thinks of it.
pub async fn speak(bus: Connection, inbox: Receiver<Say>, orders: Sender<Order>) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(PLACE[0])?.path(PLACE[1])?.interface(PLACE[2])?.build();
    let mut signals = MessageStream::for_match_rule(rule, &bus, Some(64)).await?;
    let mut speaker = Speaker { bus: bus.clone(), texts: Texts::load("powerdevil"), shown: BTreeMap::new() };
    loop {
        let say = async { inbox.recv().await.ok().map(Ok) };
        let signal = async { signals.next().await.map(Err) };
        match future::or(say, signal).await {
            None => return Ok(()),
            Some(Ok(Say::Step(step))) => speaker.warn(step).await,
            Some(Ok(Say::Notice(notice))) => speaker.tell(notice).await,
            Some(Ok(Say::Low(low))) => _ = speaker.show("lowperipheralbattery", device(&speaker.texts, &low), None, 0).await,
            Some(Err(signal)) => {
                let signal = signal?;
                let body = signal.body();
                match signal.header().member().map(|m| m.to_string()).as_deref() {
                    Some("ActionInvoked") => {
                        let Ok((id, button)) = body.deserialize::<(u32, String)>() else { continue };
                        // With two buttons, the first one is for those who don't want to wait.
                        if let Some(Shown { step: Step::ShowCritical { then, .. }, .. }) = speaker.shown.get(&Kind::Critical).filter(|s| s.id == id) {
                            let has_two = matches!(then, Deed::ShutDown | Deed::Hibernate | Deed::Sleep);
                            orders.send(Order::Answered(has_two && button == "1")).await?;
                        }
                    }
                    Some("NotificationClosed") => {
                        let Ok((id, _)) = body.deserialize::<(u32, u32)>() else { continue };
                        if let Some(kind @ (Kind::Low | Kind::Critical)) = speaker.gone(id) {
                            orders.send(Order::Closed(kind == Kind::Critical)).await?;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings() {
        let texts = Texts::default();
        let words = critical(&texts, 4, Deed::Sleep);
        assert_eq!((&*words.title, &*words.text, words.buttons), ("Battery Critical (4% Remaining)", "The system will go to sleep in 60 seconds.", vec!["Sleep Now".to_owned(), "Cancel".to_owned()]));
        assert_eq!(critical(&texts, 4, Deed::Nothing).buttons, ["Cancel"]);
        assert_eq!((low(&texts, 10, false).title, low(&texts, 10, false).text), ("Battery Low (10% Remaining)".into(), "Plug in the power cord.".into()));
    }

    #[test]
    fn mice() {
        let mouse = Device { kind: 5, maker: "Logi".into(), name: "MX 100%1".into(), percent: 9, rechargeable: true, ..Device::default() };
        let words = device(&Texts::default(), &mouse);
        assert_eq!((&*words.title, &*words.text), ("Mouse Battery Low (9% Remaining)", "The battery in “Logi MX 100%1” is running low. Please recharge the battery."));
        assert_eq!(device(&Texts::default(), &Device { kind: 28, ..mouse }).icon, "preferences-system-bluetooth");
    }
}
