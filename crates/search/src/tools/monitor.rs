// SPDX-FileCopyrightText: 2015 Pinak Ahuja <pinak.ahuja@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6 monitor`: shows what the service does, until somebody presses Ctrl+C.
use super::control::{PLANS, READS, is_running};
use super::status::{property, state};
use super::{Words, begin, complain, say};
use crate::bus::NAME;
use anyhow::{Context, Result};
use futures_lite::{StreamExt, future};
use saphirre_kde::service;
use saphirre_kde::text::fill;
use std::process::ExitCode;
use zbus::{Connection, MatchRule, message::Type};

/// How it went with a file, with KDE's words to translators
const RESULTS: [(i32, &str, &str); 7] = [
    (0, "File index suceeded", "Ok"), (0x100, "File index skipped", "File path ignored"), (0x110, "File index skipped", "File type ignored"), (0x115, "File index skipped", "File type not supported"),
    (0x120, "File index skipped", "File too large"), (0x400, "File index failed", "File not found"), (0x410, "File index failed", "Failed to extract metadata/content"),
];

fn result(words: &Words, number: i32) -> String {
    let known = RESULTS.iter().find(|r| r.0 == number).map(|(_, context, text)| words.texts.get(context, text));
    known.unwrap_or_else(|| fill(&words.texts.get("Unknown index result code", "<unknown> [%1]"), &[&words.whole(number as u32 as usize)]))
}

/// What is on the screen
struct Screen<'a> {
    words: &'a Words,
    /// The line of this file still waits for its end.
    file: String,
}

impl Screen<'_> {
    fn name(&self, path: &str) -> String { fill(&self.words.texts.get("currently indexed file", "Indexing: %1"), &[path]) }

    fn started(&mut self, path: &str) -> String {
        let start = if self.file.is_empty() { "" } else { "\n" };
        self.file = path.into();
        format!("{start}{}", self.name(path))
    }

    fn finished(&mut self, path: &str, number: i32) -> String {
        let start = if self.file.is_empty() { self.name(path) } else { String::new() };
        self.file.clear();
        start + &fill(&self.words.texts.get("index result", ": %1\n"), &[&result(self.words, number)])
    }
}

/// Files are only announced to those who have asked for it.
async fn hear(bus: &Connection, words: &Words) -> Result<()> {
    service::tell(bus, READS, "registerMonitor", &()).await?;
    complain(words.get("File indexer is running\n"));
    Ok(())
}

/// KDE's starts the service here, by saying goodbye to it.
fn wait(words: &Words) { complain(words.get("Waiting for file indexer to start\n") + &words.get("Press Ctrl+C to stop monitoring\n")) }

pub async fn run(bus: &Connection, words: &Words) -> Result<ExitCode> {
    const GONE: &str = "the bus is gone";
    let mut screen = Screen { words, file: String::new() };
    let mut owners = service::owners(bus, &[(0, NAME)]).await?;
    let mut news = service::listen(bus, MatchRule::builder().msg_type(Type::Signal).sender(NAME)?.build()).await?;
    if is_running(bus).await {
        complain(words.get("Press ctrl+c to stop monitoring\n"));
        hear(bus, words).await?;
        let number = property(bus, PLANS, "state").await.and_then(|v| v.try_into().ok()).unwrap_or_default();
        say(state(words, number) + "\n");
        if let Some(file) = property(bus, READS, "currentFile").await.and_then(|v| String::try_from(v).ok()).filter(|f| !f.is_empty()) {
            begin(screen.started(&file));
        }
    } else {
        wait(words);
    }
    loop {
        let owner = async { Ok::<_, anyhow::Error>(Err(owners.next().await.context(GONE)?)) };
        let message = async { Ok(Ok(news.next().await.context(GONE)??)) };
        match future::or(owner, message).await? {
            Err(change) => if change.args()?.new_owner().is_some() { hear(bus, words).await? } else { wait(words) },
            Ok(message) => {
                let (header, body) = (message.header(), message.body());
                match header.member().map_or("", |m| m.as_str()) {
                    "stateChanged" => say(state(words, body.deserialize()?) + "\n"),
                    "startedIndexingFile" => begin(screen.started(body.deserialize()?)),
                    "finishedIndexingFile1" => {
                        let (path, _, number) = body.deserialize::<(&str, i32, i32)>()?;
                        say(screen.finished(path, number));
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
    fn lines() {
        let words = Words::default();
        let mut screen = Screen { words: &words, file: String::new() };
        assert_eq!([screen.started("/a"), screen.finished("/a", 0)], ["Indexing: /a", ": Ok\n"]);
        assert_eq!([screen.started("/a"), screen.started("/b"), screen.finished("/b", 0x120)], ["Indexing: /a", "\nIndexing: /b", ": File too large\n"]);
        assert_eq!(screen.finished("/c", 7), "Indexing: /c: <unknown> [7]\n");
    }
}
