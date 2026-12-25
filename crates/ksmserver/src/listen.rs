// SPDX-FileCopyrightText: 1993, 1998 The Open Group
// SPDX-FileCopyrightText: 1999-2005 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT-open-group AND GPL-3.0-or-later

//! Where programs find us: two sockets, a file with the secrets for them, and variables that say where both are.
use anyhow::{Context, Result, bail};
use async_io::Async;
use rustix::rand::{GetRandomFlags, getrandom};
use std::fs::{self, DirBuilder, File};
use std::io::{ErrorKind, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{SocketAddr, UnixListener};
use std::path::PathBuf;

const FOLDER: &str = "/tmp/.ICE-unix";

pub struct Door {
    pub listener: Async<UnixListener>,
    pub name: String,
    pub secret: [u8; 16],
}

pub struct Doors {
    pub all: Vec<Door>,
    /// For everything that starts from now on.
    pub variables: Vec<(String, String)>,
    files: Vec<PathBuf>,
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    if getrandom(&mut bytes, GetRandomFlags::empty())? != N {
        bail!("not enough randomness");
    }
    Ok(bytes)
}

/// The secret file: texts, each after its length.
fn entry(protocol: &str, door: &Door) -> Vec<u8> {
    let parts = [protocol.as_bytes(), b"", door.name.as_bytes(), b"MIT-MAGIC-COOKIE-1", &door.secret];
    parts.iter().flat_map(|p| (p.len() as u16).to_be_bytes().into_iter().chain(p.iter().copied())).collect()
}

/// KDE's file with the address has the display in its name.
fn address_file(display: &str) -> String {
    let screen = display.rsplit_once('.').filter(|(_, s)| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()));
    format!("KSMserver_{}", screen.map_or(display, |(d, _)| d).replace([':', '/'], "_"))
}

impl Doors {
    pub fn open() -> Result<Self> {
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").context("there is no XDG_RUNTIME_DIR")?);
        let (host, id) = (rustix::system::uname().nodename().to_string_lossy().into_owned(), std::process::id());
        match DirBuilder::new().mode(0o1777).create(FOLDER) {
            // The mask took something away.
            Ok(()) => fs::set_permissions(FOLDER, fs::Permissions::from_mode(0o1777))?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).context(FOLDER),
        }
        let socket = format!("{FOLDER}/{id}");
        // From a program that had our number before.
        let _ = fs::remove_file(&socket);
        let doors = [
            (format!("local/{host}:@{socket}"), UnixListener::bind_addr(&SocketAddr::from_abstract_name(&socket)?)),
            (format!("unix/{host}:{socket}"), UnixListener::bind(&socket)),
        ];
        let mut all = Vec::new();
        for (name, listener) in doors {
            match listener {
                Ok(l) => all.push(Door { listener: Async::new(l)?, name, secret: random()? }),
                Err(e) => eprintln!("nobody can use {name}: {e}"),
            }
        }
        if all.is_empty() {
            bail!("no way for programs to reach us");
        }
        // Everybody may knock. The secret decides.
        let _ = fs::set_permissions(&socket, fs::Permissions::from_mode(0o777));

        let secrets = runtime.join(format!("iceauth_{}", random::<6>()?.iter().map(|b| format!("{b:02x}")).collect::<String>()));
        let text: Vec<u8> = all.iter().flat_map(|d| [entry("ICE", d), entry("XSMP", d)].concat()).collect();
        File::options().write(true).create_new(true).mode(0o600).open(&secrets)?.write_all(&text)?;
        let address = runtime.join(address_file(&std::env::var("DISPLAY").unwrap_or_default()));
        let manager = all.iter().map(|d| &*d.name).collect::<Vec<_>>().join(",");
        fs::write(&address, format!("{manager}\n{id}\n"))?;
        let variables = vec![("ICEAUTHORITY".into(), secrets.to_string_lossy().into_owned()), ("SESSION_MANAGER".into(), manager)];
        Ok(Self { all, variables, files: vec![socket.into(), secrets, address] })
    }
}

impl Drop for Doors {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(address_file(":0"), "KSMserver__0");
        assert_eq!(address_file(":0.0"), "KSMserver__0");
        assert_eq!(address_file("host/unix:1.x"), "KSMserver_host_unix_1.x");
        assert_eq!(address_file(""), "KSMserver_");
    }
}
