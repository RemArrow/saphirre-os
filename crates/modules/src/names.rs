// SPDX-FileCopyrightText: 2016 Anthony Fieroni <bvbfan@abv.bg>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! An open search for file names looks again when there are new files in the folder it is for. KDE's also passes on which
//! files have changed or gone, but with addresses that no search has had for years.
use crate::shown::{self, Shown};
use anyhow::{Context, Result};
use futures_lite::{StreamExt, future};
use saphirre_kde::service;
use zbus::message::Type;
use zbus::{Connection, MatchRule};

fn is_search(folder: &str) -> bool { folder.starts_with("filenamesearch:") }

/// `%20` and the like, as what they stand for
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while let Some(&byte) = bytes.get(i) {
        let code = (byte == b'%').then(|| text.get(i + 1..i + 3).and_then(|t| u8::from_str_radix(t, 16).ok())).flatten();
        out.push(code.unwrap_or(byte));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether this search looks into that folder. Both are addresses.
fn covers(search: &str, folder: &str) -> bool {
    let questions = search.split_once('?').map_or("", |(_, q)| q);
    // This part is an address inside an address.
    let place = questions.split('&').find_map(|q| q.strip_prefix("url=")).map(decoded);
    let path = |address: &str| address.strip_prefix("file://").map(|p| format!("{}/", decoded(p).trim_end_matches('/')));
    match (place.as_deref().and_then(path), path(folder)) {
        (Some(place), Some(folder)) => folder.starts_with(&place),
        _ => false,
    }
}

pub async fn run(bus: Connection) -> Result<()> {
    let mut shown = Shown::new(&bus, is_search).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(shown::INTERFACE)?.member("FilesAdded")?.build();
    let mut new = service::listen(&bus, rule).await?;
    loop {
        let folders = async { shown.next().await.map(|_| None) };
        let files = async { new.next().await.context("the bus is gone").map(Some) };
        let Some(message) = future::or(folders, files).await? else { continue };
        let folder: String = message?.body().deserialize().unwrap_or_default();
        for search in shown.folders().filter(|s| covers(s, &folder)) {
            shown::look_again(&bus, search).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        let search = "filenamesearch:?search=a b&url=file:///home/sam/a%2520b&title=x";
        assert!(covers(search, "file:///home/sam/a b") && covers(search, "file:///home/sam/a%20b/c"));
        assert!(!covers(search, "file:///home/sam/a bc") && !covers(search, "file:///home/sam") && !covers(search, "smb://x/home/sam/a b"));
        assert!(covers("filenamesearch:/?url=file:%2F%2F%2F&search=x", "file:///home") && !covers("filenamesearch:?search=x", "file:///home"));
    }

    #[test]
    fn codes() {
        assert_eq!(decoded("a%20b%2520%zz%"), "a b%20%zz%");
        assert_eq!(decoded("gr%C3%BCn"), "grün");
    }
}
