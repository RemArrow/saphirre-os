// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window, seen from the agent.
use crate::Event;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Async;
use futures_lite::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use saphirre_polkit_agent::ToWindow;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::sync::Arc;

pub struct Window {
    stream: Arc<Async<UnixStream>>,
    child: Option<Child>,
}

impl Window {
    /// The token lets it come to the front at once.
    pub fn open(token: Option<&str>) -> Result<Self> {
        let program = std::env::current_exe()?.with_file_name("polkit-window");
        let (ours, theirs) = UnixStream::pair()?;
        let mut command = Command::new(&program);
        if let Some(token) = token {
            command.env("XDG_ACTIVATION_TOKEN", token);
        }
        let child = command.stdin(OwnedFd::from(theirs)).spawn().with_context(|| program.display().to_string())?;
        Ok(Self { stream: Arc::new(Async::new(ours)?), child: Some(child) })
    }

    /// If it is gone, `listen` notices.
    pub async fn tell(&self, what: &ToWindow) {
        let line = serde_json::to_string(what).unwrap_or_default() + "\n";
        let _ = (&*self.stream).write_all(line.as_bytes()).await;
    }

    pub fn listen(&self, to: Sender<Event>) -> impl Future<Output = ()> + use<> {
        let stream = self.stream.clone();
        async move {
            let mut lines = BufReader::new(&*stream);
            let mut line = Vec::new();
            loop {
                line.clear();
                let said = match lines.read_until(b'\n', &mut line).await {
                    Ok(1..) => serde_json::from_slice(&line).ok(),
                    _ => None,
                };
                // It can have a password in it.
                line.fill(0);
                std::hint::black_box(&line);
                let last = said.is_none();
                if to.send(Event::Window(said)).await.is_err() || last {
                    break;
                }
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // That closes it.
        let _ = self.stream.get_ref().shutdown(std::net::Shutdown::Both);
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || child.wait());
        }
    }
}
