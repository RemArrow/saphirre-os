// SPDX-FileCopyrightText: 2005 Jean-Remy Falleri <jr.falleri@laposte.net>
// SPDX-FileCopyrightText: 2005-2007 Kevin Ottens <ervin@kde.org>
// SPDX-FileCopyrightText: 2007 Alexis Ménard <darktears31@gmail.com>
// SPDX-FileCopyrightText: 2011, 2014 Lukas Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! Asks for the password of an encrypted disk when a program wants to open one.
use crate::disks::{drive, icon};
use crate::host::Ready;
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use futures_lite::future;
use saphirre_kde::ask::{Ask, Field, Reply, Window};
use saphirre_kde::bus::Objects;
use saphirre_kde::disks::{Object, objects};
use saphirre_kde::service::{self, Offer};
use saphirre_kde::text::{QtTexts, Texts, fill};
use saphirre_kde::wallet::Wallet;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zbus::{Connection, interface};

const FOLDER: &str = "SolidLuks";
/// Those who have allowed KDE's program to look into their wallet have allowed this.
const PROGRAM: &str = "kded6";

/// Asks the user, or nobody if they don't want to say it. With each message from `again`, the window comes to the front.
pub async fn ask(bus: &Connection, all: &Objects, id: &str, again: Option<&Receiver<()>>) -> Option<Reply> {
    let block = Object::new(all, Some(id));
    let (drive, key) = (drive(all, &block), block.text("IdUUID"));
    let saved = if key.is_empty() { None } else { read(bus, &key).await.inspect_err(|e| eprintln!("no saved password: {e:#}")).ok().flatten() };
    let (maker, words) = (drive.text("Vendor"), QtTexts::load("kwidgetsaddons6_qt"));
    let name = if maker.is_empty() { drive.text("Model") } else { format!("{maker} {}", drive.text("Model")) };
    let ask = Ask {
        title: words.get("@title:window", "Password"),
        text: fill(&Texts::load("soliduiserver").get("", "'%1' needs a password to be accessed. Please enter a password."), &[&name]),
        icon: icon(all, &block),
        kept: saved.is_some(),
        fields: vec![Field { label: words.get("@label:textbox", "Password:"), text: saved.unwrap_or_default(), ..Field::default() }],
        keep: words.get("@option:check", "Remember password"),
        ..Ask::default()
    };
    let window = Window::open(&ask, None).await.inspect_err(|e| eprintln!("nobody can enter a password: {e:#}")).ok()?;
    let forward = async {
        if let Some(again) = again {
            while again.recv().await.is_ok() {
                window.come_forward().await;
            }
        }
        future::pending().await
    };
    // Without a password, it's the same as if they didn't want to.
    future::or(window.reply(), forward).await.filter(|r| !r.text().is_empty())
}

async fn read(bus: &Connection, key: &str) -> Result<Option<String>> {
    let Some(wallet) = Wallet::open(bus, PROGRAM).await? else { return Ok(None) };
    wallet.read(FOLDER, key).await
}

/// If they want that
pub async fn remember(bus: &Connection, key: &str, reply: &Reply) {
    let work = async {
        if let Some(wallet) = Wallet::open(bus, PROGRAM).await? {
            wallet.write(FOLDER, key, reply.text()).await?;
        }
        anyhow::Ok(())
    };
    if reply.kept && !key.is_empty() && let Err(e) = work.await {
        eprintln!("the password isn't saved: {e:#}");
    }
}

/// Which program wants to open which disk
type Asked = (String, String);

#[derive(Clone)]
struct Unlock {
    asked: Arc<Mutex<HashMap<Asked, Sender<()>>>>,
    /// Closed when the module ends
    over: Receiver<()>,
}

impl Unlock {
    fn asked(&self) -> MutexGuard<'_, HashMap<Asked, Sender<()>>> { self.asked.lock().unwrap_or_else(PoisonError::into_inner) }
}

async fn answer(bus: &Connection, asked: &Asked, object: &str, again: &Receiver<()>, over: &Receiver<()>) -> Result<()> {
    let (service, id) = asked;
    let disks = async {
        let system = service::system().await?;
        service::drive(&system, objects(&system)).await
    };
    // The program waits for an answer in any case.
    let all = disks.await.unwrap_or_else(|e| {
        eprintln!("nobody knows this disk: {e:#}");
        Objects::new()
    });
    let over = async {
        let _ = over.recv().await;
        None
    };
    let reply = if all.contains_key(id) { future::or(ask(bus, &all, id, Some(again)), over).await } else { None };
    let password = reply.as_ref().map_or("", Reply::text);
    bus.call_method(Some(&**service), object, None::<&str>, "passphraseReply", &password).await.context("the program doesn't take the password")?;
    if let Some(reply) = &reply {
        remember(bus, &Object::new(&all, Some(id)).text("IdUUID"), reply).await;
    }
    Ok(())
}

#[interface(name = "org.kde.SolidUiServer")]
impl Unlock {
    /// The answer goes to the object of the program that asks. The window and the name of the program only help on X11.
    #[zbus(name = "showPassphraseDialog")]
    fn show_passphrase_dialog(&self, udi: String, return_service: String, return_object: String, w_id: u32, app_id: &str, #[zbus(connection)] bus: &Connection) {
        let _ = (w_id, app_id);
        let asked = (return_service, udi);
        if let Some(window) = self.asked().get(&asked) {
            let _ = window.try_send(());
            return;
        }
        let (again, wanted) = async_channel::bounded(1);
        self.asked().insert(asked.clone(), again);
        let (all, bus) = (self.clone(), bus.clone());
        crate::begin(&bus.clone(), "the password for a disk", async move {
            let done = answer(&bus, &asked, &return_object, &wanted, &all.over).await;
            all.asked().remove(&asked);
            done
        });
    }
}

pub async fn run(bus: Connection, ready: Ready) -> Result<()> {
    let (_here, over) = async_channel::bounded(1);
    let _offer = Offer::new(&bus, "/modules/soliduiserver", Unlock { asked: Arc::default(), over }).await?;
    drop(ready);
    future::pending().await
}
