// SPDX-FileCopyrightText: 2014 Alex Fiestas <afiestas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! The password of the login opens the wallet, too. Its PAM module (pam_kwallet5) makes a key from the password and
//! starts us with it, long before there is a desktop. That one tells us its environment later.
use crate::file::{SIZE, Secret};
use anyhow::{Context, Result, ensure};
use futures_lite::StreamExt;
use saphirre_kde::service::{self, Place, ask};
use std::ffi::OsStr;
use std::fs::File;
use std::future;
use std::io::{Read, Write};
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use zbus::MatchRule;
use zbus::message::Type;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const LOGIND: Place = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
const SESSION: &str = "org.freedesktop.login1.Session";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OPTION: &str = "--pam-login";

/// The numbers of a pipe with the key, and of a socket for the environment
fn numbers(mut arguments: impl Iterator<Item = String>) -> Option<Result<[RawFd; 2]>> {
    arguments.find(|a| a == OPTION)?;
    let mut next = || arguments.next().and_then(|a| a.parse().ok()).filter(|n| *n > 2).context("the login gives no key");
    Some(next().and_then(|pipe| Ok([pipe, next()?])))
}

fn variables(text: &[u8]) -> impl Iterator<Item = (&OsStr, &OsStr)> {
    // What a value has after its first line isn't one.
    text.split(|b| *b == b'\n').filter_map(|line| {
        let at = line.iter().position(|b| *b == b'=').filter(|at| *at > 0)?;
        (!line.contains(&0)).then(|| (OsStr::from_bytes(&line[..at]), OsStr::from_bytes(&line[at + 1..])))
    })
}

/// The login has closed everything that we could say something to. From now on, the journal gets it.
fn speak() -> Result<()> {
    let mut journal = UnixStream::connect("/run/systemd/journal/stdout")?;
    // Who we are, nothing about a unit, how important it is, and nobody else has to get it.
    journal.write_all(b"saphirre-wallet\n\n4\n0\n0\n0\n0\n")?;
    Ok(rustix::stdio::dup2_stderr(journal)?)
}

/// Has to come before anything else. Nothing if it wasn't the login that has started us.
pub fn key() -> Result<Option<Secret>> {
    let Some(numbers) = std::env::var_os("PAM_KWALLET5_LOGIN").and_then(|_| numbers(std::env::args())) else { return Ok(None) };
    // Without a journal, there's nobody who could hear about that.
    let _ = speak();
    let [pipe, socket] = numbers?;
    // SAFETY: These two are only for us. The module has opened them before it has started us, and nobody else here knows of them.
    let (pipe, socket) = unsafe { (OwnedFd::from_raw_fd(pipe), OwnedFd::from_raw_fd(socket)) };
    let mut key = Secret::new(vec![0; SIZE]);
    File::from(pipe).read_exact(&mut key).context("the key")?;
    let mut text = Vec::new();
    UnixListener::from(socket).accept().and_then(|(mut stream, _)| stream.read_to_end(&mut text)).context("the environment")?;
    let mut count = 0;
    for (name, value) in variables(&text) {
        // SAFETY: There are no other threads yet.
        unsafe { std::env::set_var(name, value) };
        count += 1;
    }
    ensure!(count > 0, "the desktop says nothing about itself");
    Ok(Some(key))
}

/// Waits until the user has logged out. We aren't a part of the desktop, so nobody else would tell us.
pub async fn over() -> Result<()> {
    let bus = service::system().await?;
    service::drive(&bus, async {
        let mut session = ask(&bus, LOGIND, "GetSessionByPID", &std::process::id()).await;
        if session.is_err() && let Ok(id) = std::env::var("XDG_SESSION_ID") {
            session = ask(&bus, LOGIND, "GetSession", &id).await;
        }
        let path: OwnedObjectPath = session?.body().deserialize()?;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(LOGIND[0])?.path(&path)?.interface(PROPERTIES)?.build();
        let mut changes = service::listen(&bus, rule).await?;
        loop {
            let state: OwnedValue = ask(&bus, [LOGIND[0], &path, PROPERTIES], "Get", &(SESSION, "State")).await?.body().deserialize()?;
            if state.downcast_ref::<&str>().is_ok_and(|s| s == "closing") {
                return Ok(());
            }
            if changes.next().await.is_none() {
                future::pending::<()>().await;
            }
        }
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_login_says() {
        let numbers = |a: &str| numbers(a.split(' ').map(Into::into)).map(Result::ok);
        assert_eq!(numbers("wallet --pam-login 5 7"), Some(Some([5, 7])));
        assert_eq!((numbers("wallet"), numbers("wallet --pam-login 5"), numbers("wallet --pam-login 5 x"), numbers("wallet --pam-login 0 1")), (None, Some(None), Some(None), Some(None)));
        let all: Vec<_> = variables(b"A=1\nB=x=y\nC=two\nlines\n=\nD=\nE=\0\n").map(|(k, v)| (k.to_str().unwrap(), v.to_str().unwrap())).collect();
        assert_eq!(all, [("A", "1"), ("B", "x=y"), ("C", "two"), ("D", "")]);
    }
}
