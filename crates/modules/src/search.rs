// SPDX-FileCopyrightText: 2013 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Folders that are searches, or all files with a tag, show it when a file gets another tag or a new one is found.
use crate::shown::{self, Shown};
use anyhow::{Context, Result};
use futures_lite::{StreamExt, future, stream};
use zbus::message::Type;
use zbus::{Connection, MatchRule, MessageStream};

fn is_search(folder: &str) -> bool { ["baloosearch:", "timeline:", "tags:"].iter().any(|kind| folder.starts_with(kind)) }

pub async fn run(bus: Connection) -> Result<()> {
    let mut shown = Shown::new(&bus, is_search).await?;
    let watch = async |interface: &'static str, member: &'static str| -> Result<_> {
        let rule = MatchRule::builder().msg_type(Type::Signal).path("/files")?.interface(interface)?.member(member)?.build();
        Ok(MessageStream::for_match_rule(rule, &bus, Some(1024)).await?)
    };
    let mut changes = stream::or(watch("org.kde", "changed").await?, watch("org.kde.baloo", "updated").await?);
    loop {
        let folders = async { shown.next().await.map(|_| None) };
        let files = async { changes.next().await.context("the bus is gone").map(Some) };
        let Some(change) = future::or(folders, files).await? else { continue };
        let paths: Vec<String> = change?.body().deserialize().unwrap_or_default();
        let files: Vec<_> = paths.iter().map(|p| format!("file://{}", shown::encoded(p))).collect();
        if !files.is_empty() {
            shown::changed(&bus, &files).await?;
        }
        for folder in shown.folders() {
            shown::look_again(&bus, folder).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches() {
        assert!(["baloosearch:/documents", "timeline:/today", "tags:/red"].iter().all(|f| is_search(f)));
        assert!(!["file:///tags:/red", "tagsomething:/", ""].iter().any(|f| is_search(f)));
    }
}
