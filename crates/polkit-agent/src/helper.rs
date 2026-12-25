// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The conversation with polkit's own program that checks passwords. It runs as root and tells polkit about the result
//! itself, so that nobody has to believe what we say.
use crate::Event;
use anyhow::{Context, Result};
use async_channel::Sender;
use async_io::Async;
use futures_lite::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::sync::Arc;

const SOCKET: &str = "/run/polkit/agent-helper.socket";
const PROGRAM: &str = "/usr/lib/polkit-1/polkit-agent-helper-1";

#[derive(Debug, PartialEq)]
pub enum Said {
    /// It wants to know something, mostly the password.
    Question,
    Problem(String),
    Info(String),
    Done(bool),
}

pub struct Helper {
    stream: Arc<Async<UnixStream>>,
    /// Only where systemd doesn't start it for us.
    child: Option<Child>,
}

impl Helper {
    /// Begin to check who somebody is. The cookie says for which request.
    pub async fn start(login: &str, cookie: &str) -> Result<Self> {
        let (stream, child, first) = match UnixStream::connect(SOCKET) {
            Ok(s) => (s, None, format!("{login}\n{cookie}\n")),
            Err(_) => {
                let (ours, theirs) = UnixStream::pair()?;
                let child = Command::new(PROGRAM).arg(login).stdin(OwnedFd::from(theirs.try_clone()?)).stdout(OwnedFd::from(theirs)).spawn().context(PROGRAM)?;
                (ours, Some(child), format!("{cookie}\n"))
            }
        };
        let helper = Self { stream: Arc::new(Async::new(stream)?), child };
        (&*helper.stream).write_all(first.as_bytes()).await?;
        Ok(helper)
    }

    pub async fn answer(&self, text: &str) -> Result<()> {
        (&*self.stream).write_all(text.as_bytes()).await?;
        if !text.ends_with('\n') {
            (&*self.stream).write_all(b"\n").await?;
        }
        Ok(())
    }

    /// Pass on what it says, until it knows the result.
    pub fn listen(&self, round: u32, to: Sender<Event>) -> impl Future<Output = ()> + use<> {
        let stream = self.stream.clone();
        async move {
            let mut lines = BufReader::new(&*stream);
            loop {
                let mut line = Vec::new();
                let said = match lines.read_until(b'\n', &mut line).await {
                    Ok(1..) => understand(&line),
                    _ => Said::Done(false),
                };
                let last = matches!(said, Said::Done(_));
                if to.send(Event::Helper(round, said)).await.is_err() || last {
                    break;
                }
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.stream.get_ref().shutdown(std::net::Shutdown::Both);
        if let Some(mut child) = self.child.take() {
            // It sees that nobody listens, but may still wait for something.
            std::thread::spawn(move || child.wait());
        }
    }
}

fn understand(line: &[u8]) -> Said {
    let line = String::from_utf8_lossy(&plain(line.strip_suffix(b"\n").unwrap_or(line))).into_owned();
    let is = |what: &str| line.strip_prefix(what).map(str::to_owned);
    if is("PAM_PROMPT_ECHO_OFF ").or_else(|| is("PAM_PROMPT_ECHO_ON ")).is_some() {
        Said::Question
    } else if let Some(text) = is("PAM_ERROR_MSG ") {
        Said::Problem(text)
    } else if let Some(text) = is("PAM_TEXT_INFO ") {
        Said::Info(text)
    } else {
        Said::Done(line.starts_with("SUCCESS"))
    }
}

/// Undo `g_strescape`.
fn plain(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let [first, after @ ..] = rest {
        rest = after;
        if *first != b'\\' {
            out.push(*first);
            continue;
        }
        let [kind, after @ ..] = rest else { break };
        let octal = rest.iter().take(3).take_while(|c| (b'0'..=b'7').contains(c)).count();
        if octal > 0 {
            out.push(rest[..octal].iter().fold(0u32, |n, c| n * 8 + u32::from(c - b'0')) as u8);
            rest = &rest[octal..];
            continue;
        }
        rest = after;
        out.push(match kind { b'b' => 8, b'f' => 12, b'n' => b'\n', b'r' => b'\r', b't' => b'\t', b'v' => 11, other => *other });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        assert_eq!(understand(b"PAM_PROMPT_ECHO_OFF Password: \n"), Said::Question);
        assert_eq!(understand(b"PAM_PROMPT_ECHO_ON Code\n"), Said::Question);
        assert_eq!(understand(b"PAM_ERROR_MSG Gesperrt f\\303\\274r 10\\tMinuten\\n\n"), Said::Problem("Gesperrt für 10\tMinuten\n".into()));
        assert_eq!(understand(b"PAM_TEXT_INFO say \\\"a\\\\b\\\"\\0601\n"), Said::Info("say \"a\\b\"01".into()));
        assert_eq!(understand(b"SUCCESS\n"), Said::Done(true));
        for bad in [&b"FAILURE\n"[..], b"\n", b"PAM_PROMPT", b"success\n", b"\\"] {
            assert_eq!(understand(bad), Said::Done(false));
        }
    }
}
