// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which folders file managers show right now. They say so for those who watch what isn't on a disk of this computer.
use anyhow::{Context, Result};
use futures_lite::{StreamExt, stream};
use saphirre_kde::service;
use std::collections::HashSet;
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::{Connection, MatchRule};

pub const INTERFACE: &str = "org.kde.KDirNotify";

/// Tells file managers to look at a folder again.
pub async fn look_again(bus: &Connection, folder: &str) -> zbus::Result<()> { bus.emit_signal(None::<&str>, "/", INTERFACE, "FilesAdded", &folder).await }

/// A path inside an address, written like Qt does it: file managers compare it with their own.
pub fn encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_control() || "\"#%<>?[\\]^`{|}".contains(c) {
            out += &format!("%{:02X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

pub async fn changed(bus: &Connection, files: &[impl AsRef<str>]) -> zbus::Result<()> { bus.emit_signal(None::<&str>, "/", INTERFACE, "FilesChanged", &(files.iter().map(AsRef::as_ref).collect::<Vec<&str>>(),)).await }

enum News {
    Opened(String, String),
    Closed(String, String),
    Ended(String),
}

fn news(message: &zbus::Message) -> Option<News> {
    let (header, body) = (message.header(), message.body());
    let kind = match header.member()?.as_str() {
        "enteredDirectory" => News::Opened,
        "leftDirectory" => News::Closed,
        _ => return None,
    };
    Some(kind(header.sender()?.to_string(), body.deserialize().ok()?))
}

async fn is_there(names: &DBusProxy<'_>, program: &str) -> bool {
    let Ok(name) = program.try_into() else { return false };
    names.name_has_owner(name).await.unwrap_or(false)
}

pub struct Shown {
    news: stream::Boxed<News>,
    wanted: fn(&str) -> bool,
    /// With the programs that show them. The one that was opened last is at the end.
    folders: Vec<(String, HashSet<String>)>,
}

impl Shown {
    /// Only those that are `wanted`
    pub async fn new(bus: &Connection, wanted: fn(&str) -> bool) -> Result<Self> {
        let rule = MatchRule::builder().msg_type(Type::Signal).interface(INTERFACE)?.build();
        let names = DBusProxy::new(bus).await?;
        // We can hear of its end first. Then nobody would ever close this.
        let opened = service::listen(bus, rule).await?.filter_map(|m| news(&m.ok()?)).then(move |news| {
            let names = names.clone();
            async move {
                match news {
                    News::Opened(program, folder) if !is_there(&names, &program).await => News::Closed(program, folder),
                    news => news,
                }
            }
        });
        let ended = service::owners(bus, &[(2, "")]).await?;
        let ended = ended.filter_map(|s| Some(News::Ended(s.args().ok()?.name().to_string())));
        Ok(Self { news: stream::or(opened, ended).boxed(), wanted, folders: Vec::new() })
    }

    /// Waits until a folder comes or goes. Gives the one that somebody has opened.
    pub async fn next(&mut self) -> Result<Option<String>> {
        loop {
            let before = self.folders.len();
            match self.news.next().await.context("the bus is gone")? {
                News::Opened(program, folder) if (self.wanted)(&folder) => {
                    let old = self.folders.iter().position(|(f, _)| *f == folder).map(|i| self.folders.remove(i).1);
                    let mut programs = old.unwrap_or_default();
                    programs.insert(program);
                    self.folders.push((folder.clone(), programs));
                    return Ok(Some(folder));
                }
                News::Closed(program, folder) => self.close(&program, |f| f == folder),
                News::Ended(program) => self.close(&program, |_| true),
                News::Opened(..) => {}
            }
            if self.folders.len() != before {
                return Ok(None);
            }
        }
    }

    fn close(&mut self, program: &str, which: impl Fn(&str) -> bool) {
        // Another program may still show it.
        self.folders.retain_mut(|(folder, programs)| !(which(folder) && programs.remove(program) && programs.is_empty()));
    }

    pub fn folders(&self) -> impl DoubleEndedIterator<Item = &str> { self.folders.iter().map(|(f, _)| &**f) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(encoded("/home/sam/grün & 100%/a b#1?.txt"), "/home/sam/grün & 100%25/a b%231%3F.txt");
        assert_eq!(encoded("/a\nb[1]"), "/a%0Ab%5B1%5D");
    }
}
