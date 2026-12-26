// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A window that asks for a password. It is a program of its own (crates/ask-window), so that nothing of Qt has to stay
//! in memory while nobody needs it. Both tell each other lines of JSON.
use anyhow::{Context, Result};
use async_io::Async;
use futures_lite::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use serde::{Deserialize, Serialize};
use std::hint::black_box;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};

/// Something to type in
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Field {
    /// In front of it
    pub label: String,
    /// What is in it at first
    pub text: String,
    /// Everybody may see it.
    pub open: bool,
    /// What can be in it, as a regular expression. Without one, that is everything.
    pub pattern: String,
    /// It has to be the same as the one before.
    pub again: bool,
    /// People can only read it.
    pub fixed: bool,
    /// What people can pick here, and what belongs in the last field then
    pub choices: Vec<(String, String)>,
    /// Shown when the mouse is there. With `again`, it's below the field as long as it isn't the same.
    pub hint: String,
}

/// All texts are in the user's language.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Ask {
    pub title: String,
    pub text: String,
    pub icon: String,
    pub fields: Vec<Field>,
    /// The text of the box for having it remembered, and whether it's ticked. Without a text there is none.
    pub keep: String,
    pub kept: bool,
    /// The same for going on without all of the fields
    pub without: String,
    pub is_without: bool,
    /// What the buttons say, if that isn't the usual. A question without fields is one that they answer.
    pub yes: String,
    pub no: String,
    /// A third button, if this isn't empty
    pub other: String,
    /// One time Enter too many shouldn't mean yes.
    pub careful: bool,
}

#[derive(Deserialize, PartialEq, Serialize)]
pub struct Reply {
    /// For each field
    pub texts: Vec<String>,
    #[serde(default)]
    pub kept: bool,
    #[serde(default)]
    pub without: bool,
    /// It was the third button. Then there is nothing else.
    #[serde(default)]
    pub other: bool,
}

impl Reply {
    /// If there is only one field
    pub fn text(&self) -> &str { self.texts.first().map_or("", |t| t) }
}

pub struct Window {
    stream: Async<UnixStream>,
    child: Option<Child>,
}

impl Window {
    pub async fn open(ask: &Ask, token: Option<&str>) -> Result<Self> {
        let program = std::env::current_exe()?.with_file_name("ask-window");
        let (ours, theirs) = UnixStream::pair()?;
        let mut command = Command::new(&program);
        command.envs(token.map(|t| ("XDG_ACTIVATION_TOKEN", t))).stdin(OwnedFd::from(theirs));
        let window = Self { child: Some(command.spawn().with_context(|| program.display().to_string())?), stream: Async::new(ours)? };
        let mut line = serde_json::to_vec(ask)?;
        line.push(b'\n');
        let done = (&window.stream).write_all(&line).await;
        black_box(&mut line).fill(0);
        done?;
        Ok(window)
    }

    /// Nothing if the user doesn't want to say it.
    pub async fn reply(&self) -> Option<Reply> {
        let mut line = Vec::new();
        BufReader::new(&self.stream).read_until(b'\n', &mut line).await.ok()?;
        let reply = serde_json::from_slice(&line).ok();
        black_box(&mut line).fill(0);
        reply
    }

    /// Somebody wants the same again: here it is.
    pub async fn come_forward(&self) { let _ = (&self.stream).write_all(b"\n").await; }
}

impl Drop for Window {
    fn drop(&mut self) {
        // That closes it.
        let _ = self.stream.get_ref().shutdown(Shutdown::Both);
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || child.wait());
        }
    }
}
