// SPDX-FileCopyrightText: 2009 Will Stephenson <wstephenson@kde.org>
// SPDX-FileCopyrightText: 2011 Lamarque Souza <lamarque@kde.org>
// SPDX-FileCopyrightText: 2013 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2014 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Asks for the PIN of a SIM card in the computer.
use crate::locked;
use crate::networks::SETTINGS;
use crate::secrets::Turn;
use anyhow::Result;
use async_channel::{Receiver, Sender};
use futures_lite::future;
use saphirre_kde::ask::{Ask, Field, Window};
use saphirre_kde::bus::{self, Properties, Tree};
use saphirre_kde::config::Config;
use saphirre_kde::service;
use saphirre_kde::text::{Texts, fill};
use std::collections::BTreeMap;
use std::time::Duration;
use zbus::Connection;

const MODEMS: &str = "org.freedesktop.ModemManager1";
const ROOT: &str = "/org/freedesktop/ModemManager1";
const MODEM: &str = "org.freedesktop.ModemManager1.Modem";
const SIM: &str = "org.freedesktop.ModemManager1.Sim";
/// What a card wants. It has others that belong to the modem or its seller. Nobody has numbers for those.
const PIN: u32 = 2;
const PUK: u32 = 4;
const PINS: &str = "[0-9]{4,8}";
const PUKS: &str = "[0-9]{8}";

fn name(modem: &Properties) -> String {
    let [maker, model] = ["Manufacturer", "Model"].map(|key| bus::text(modem, key));
    if model.starts_with(&maker) { model } else { format!("{maker} {model}").trim().into() }
}

fn question(name: &str, lock: u32, error: &str) -> Ask {
    let texts = Texts::load("plasmanetworkmanagement-kded");
    let say = |text: &str| texts.get("", text);
    let what = say(if lock == PUK { "SIM PUK" } else { "SIM PIN" });
    let field = |label: String, pattern: &str| Field { label, pattern: pattern.into(), ..Field::default() };
    let mut fields = vec![field(fill(&say("%1 code:"), &[&what]), if lock == PUK { PUKS } else { PINS })];
    if lock == PUK {
        let hint = say("The two PIN codes do not match");
        fields.extend([field(say("New PIN code:"), PINS), Field { again: true, hint, ..field(say("Re-enter new PIN code:"), "") }]);
    }
    let text = fill(&say("The mobile broadband device '%1' requires a %2 code before it can be used."), &[name, &what]);
    let error = if error.is_empty() { String::new() } else { format!("{}\n\n", fill(&texts.get("Text in GSM PIN/PUK unlock error dialog", "Error unlocking modem: %1"), &[error])) };
    Ask { title: fill(&say("%1 unlock required"), &[&what]), text: format!("{error}{text}"), icon: "dialog-password".into(), fields, ..Ask::default() }
}

/// Until the card is satisfied, or the user doesn't want to any more
async fn unlock(system: Connection, turn: Turn, name: String, Card { lock, sim }: Card) -> Result<()> {
    let _turn = turn.lock().await;
    let mut error = String::new();
    loop {
        let Some(reply) = Window::open(&question(&name, lock, &error), None).await?.reply().await else { return Ok(()) };
        let place = [MODEMS, &sim, SIM];
        let done = match &reply.texts[..] {
            [puk, pin, _] => service::ask(&system, place, "SendPuk", &(puk, pin)).await,
            _ => service::ask(&system, place, "SendPin", &reply.text()).await,
        };
        error = match done {
            Ok(_) => return Ok(()),
            Err(zbus::Error::MethodError(name, text, _)) => text.unwrap_or_else(|| name.to_string()),
            Err(e) => e.to_string(),
        };
    }
}

#[derive(Clone, PartialEq)]
struct Card {
    lock: u32,
    sim: String,
}

#[derive(Default)]
struct Modem {
    /// If it wants something from the user
    card: Option<Card>,
    /// It closes without this.
    window: Option<Sender<()>>,
    /// The user wants to be asked whenever it needs something.
    is_wanted: bool,
}

/// `wanted` has the modems that another program wants to have unlocked.
pub async fn run(session: &Connection, system: &Connection, turn: &Turn, wanted: &Receiver<String>) -> Result<()> {
    let mut tree = Tree::new(system, MODEMS, ROOT, Duration::ZERO).await?;
    let known = tree.known();
    let mut modems: BTreeMap<String, Modem> = BTreeMap::new();
    loop {
        let changed = async { tree.next().await.map(|()| None) };
        let asked = async { Ok(wanted.recv().await.ok()) };
        let wanted = future::or(changed, asked).await?;
        let is_on = Config::open(SETTINGS).get("General", "UnlockModemOnDetection", true);
        let now: Vec<_> = locked(&known).objects.iter().filter_map(|(path, o)| Some((path.clone(), crate::passwords::copy(o.get(MODEM)?)))).collect();
        modems.retain(|m, _| now.iter().any(|(path, _)| path == m));
        for (path, modem) in now {
            let (lock, is_asked) = (bus::number(&modem, "UnlockRequired") as u32, wanted.as_ref() == Some(&path));
            // The modem can be there a while before its card.
            let card = bus::path(&modem, "Sim").filter(|_| [PIN, PUK].contains(&lock)).map(|sim| Card { lock, sim });
            let mine = modems.entry(path).or_default();
            mine.is_wanted |= is_on || is_asked;
            if mine.card != card {
                mine.window = None;
                mine.card.clone_from(&card);
            } else if !is_asked {
                continue;
            }
            let is_open = mine.window.as_ref().is_some_and(|w| !w.is_closed());
            if let Some(card) = card && !is_open && mine.is_wanted {
                let (here, over) = async_channel::bounded::<()>(1);
                mine.window = Some(here);
                let work = unlock(system.clone(), turn.clone(), name(&modem), card);
                crate::begin(session, "unlocking a SIM card", future::or(work, async move {
                    let _ = over.recv().await;
                    Ok(())
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn words() {
        let modem = |maker: &str, model: &str| Properties::from([("Manufacturer", maker), ("Model", model)].map(|(k, v)| (k.into(), Value::from(v).try_into().unwrap())));
        assert_eq!(name(&modem("Sierra", "EM7455")), "Sierra EM7455");
        assert_eq!(name(&modem("Fibocom", "Fibocom L850-GL")), "Fibocom L850-GL");
        assert_eq!(name(&modem("", "")), "");
        let ask = question("X", PUK, "wrong");
        assert_eq!(ask.text, "Error unlocking modem: wrong\n\nThe mobile broadband device 'X' requires a SIM PUK code before it can be used.");
        assert_eq!(ask.fields.iter().map(|f| (&*f.pattern, f.again)).collect::<Vec<_>>(), [(PUKS, false), (PINS, false), ("", true)]);
        assert_eq!(question("X", PIN, "").fields.len(), 1);
    }
}
