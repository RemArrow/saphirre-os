// SPDX-FileCopyrightText: 2023 Nicolas Fella <nicolas.fella@gmx.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Programs in a Flatpak encrypt their passwords themselves. We only keep the key for each of them.
use crate::file::Entry;
use crate::house::{self, Home};
use crate::notes::About;
use crate::safe::{FOLDER, KIND, NAME, from_entry};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::fd;
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedFd, Value};
use zeroize::Zeroizing;

pub const PATH: &str = "/org/freedesktop/portal/desktop";
const PLACE: &str = "xdg-desktop-portal";
const SIZE: usize = 64;

const DONE: u32 = 0;
const FAILED: u32 = 2;

pub struct Portal(pub Home);

impl Portal {
    async fn key(&self, app: &str) -> Result<Zeroizing<Vec<u8>>> {
        let name = house::default_wallet();
        ensure!(self.0.open(&name).await, "{name} doesn't open");
        let (key, news) = {
            let mut safe = self.0.safe();
            let path = safe.path(&name).context("it's gone again")?.to_owned();
            let wallet = safe.wallet(&path)?;
            if let Some(number) = wallet.all_called(PLACE, app).first() {
                (from_entry(wallet.read(*number)?), None)
            } else {
                let mut key = Zeroizing::new(vec![0; SIZE]);
                getrandom::fill(&mut key)?;
                let about = About::from([(FOLDER, PLACE), (NAME, app), (KIND, "binary")].map(|(k, v)| (k.into(), v.into())));
                let news = wallet.put(&path, None, &format!("{PLACE}/{app}"), None, &about, Entry::data(&key))?.1;
                (key, Some(news))
            }
        };
        if let Some(news) = news {
            self.0.tell(vec![news]).await;
        }
        // The program encrypts something with it right away. Also one that is there already could still be only in memory, if
        // it couldn't be written the last time.
        self.0.write(&name).await?;
        Ok(key)
    }
}

#[interface(name = "org.freedesktop.impl.portal.Secret")]
impl Portal {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    async fn retrieve_secret(&self, _handle: ObjectPath<'_>, app_id: &str, fd: OwnedFd, _options: HashMap<String, Value<'_>>) -> (u32, HashMap<String, Value<'static>>) {
        let done = async {
            let key = self.key(app_id).await?;
            let mut file = File::from(fd::OwnedFd::from(fd));
            blocking::unblock(move || file.write_all(&key)).await?;
            anyhow::Ok(())
        };
        let result = done.await.inspect_err(|e| eprintln!("no key for {app_id}: {e:#}"));
        (if result.is_ok() { DONE } else { FAILED }, HashMap::new())
    }
}
