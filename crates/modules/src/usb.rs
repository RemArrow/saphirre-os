// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is plugged into USB sockets. udev tells everybody once it knows a new device.
use anyhow::{Context, Result};
use async_io::Async;
use rustix::net::netlink::{KOBJECT_UEVENT, SocketAddrNetlink};
use rustix::net::{AddressFamily, RecvFlags, SocketFlags, SocketType, bind, recv, socket_with};
use std::collections::HashMap;
use std::fs;
use std::os::fd::OwnedFd;

/// Those who want to hear what udev says, and not already what Linux does.
const UDEV: u32 = 2;
const MAGIC: [u8; 4] = [0xfe, 0xed, 0xca, 0xfe];

#[derive(Debug, PartialEq)]
pub enum News {
    /// With its path, and its name if it has one
    Come(String, String),
    Gone(String),
}

/// Bytes that don't fit into a property are written as `\x20`.
fn decoded(text: &str) -> String {
    let (bytes, mut i) = (text.as_bytes(), 0);
    let mut out = Vec::with_capacity(bytes.len());
    while let Some(&byte) = bytes.get(i) {
        match bytes.get(i + 1) {
            Some(b'\\') if byte == b'\\' => {
                out.push(byte);
                i += 2;
            }
            Some(b'x') if byte == b'\\' && i + 3 < bytes.len() => {
                out.extend(text.get(i + 2..i + 4).and_then(|t| u8::from_str_radix(t, 16).ok()));
                i += 4;
            }
            _ => {
                out.extend((byte != b'\\').then_some(byte));
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

type Properties = HashMap<String, String>;

/// A message from udev. Only root can send one to everybody.
fn read(message: &[u8]) -> Option<Properties> {
    let number = |at: usize| Some(u32::from_ne_bytes(message.get(at..at + 4)?.try_into().ok()?) as usize);
    if !message.starts_with(b"libudev\0") || message.get(8..12)? != MAGIC {
        return None;
    }
    let (start, len) = (number(16)?, number(20)?);
    let text = message.get(start..start.checked_add(len)?)?;
    Some(text.split(|b| *b == 0).filter_map(|p| String::from_utf8_lossy(p).split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned()))).collect())
}

/// Maker and model. `file` reads what the device says itself.
fn name(all: &Properties, file: impl Fn(&str) -> String) -> String {
    let property = |key: &str| all.get(key).cloned().unwrap_or_default();
    let first = |of: [String; 4]| of.into_iter().find(|t| !t.is_empty()).filter(|t| t != "Generic");
    let maker = first([file("manufacturer"), property("ID_VENDOR_FROM_DATABASE"), decoded(&property("ID_VENDOR_ENC")), property("ID_VENDOR")]);
    let model = first([file("product"), property("ID_MODEL_FROM_DATABASE"), decoded(&property("ID_MODEL_ENC")), property("ID_MODEL")]);
    maker.into_iter().chain(model).collect::<Vec<_>>().join(" ")
}

pub struct Usb(Async<OwnedFd>);

impl Usb {
    pub fn new() -> Result<Self> {
        let socket = socket_with(AddressFamily::NETLINK, SocketType::DGRAM, SocketFlags::CLOEXEC | SocketFlags::NONBLOCK, Some(KOBJECT_UEVENT))?;
        bind(&socket, &SocketAddrNetlink::new(0, UDEV))?;
        Ok(Self(Async::new_nonblocking(socket)?))
    }

    /// Only whole devices that people can plug in, and not those inside the computer. But with everything that goes.
    pub async fn next(&self) -> Result<News> {
        loop {
            let mut buffer = vec![0; 16 << 10];
            let len = match self.0.read_with(|s| Ok(recv(s, &mut buffer[..], RecvFlags::empty())?)).await {
                Ok((_, len)) => len,
                // There was more at once than fits. The next one will be whole.
                Err(e) if e.raw_os_error() == Some(rustix::io::Errno::NOBUFS.raw_os_error()) => continue,
                Err(e) => return Err(e).context("udev"),
            };
            let Some(all) = buffer.get(..len).and_then(read) else { continue };
            let is = |key: &str, value: &str| all.get(key).is_some_and(|v| v == value);
            if !is("SUBSYSTEM", "usb") || !is("DEVTYPE", "usb_device") {
                continue;
            }
            let Some(path) = all.get("DEVPATH").map(|p| format!("/sys{p}")) else { continue };
            let file = |name: &str| fs::read(format!("{path}/{name}")).map(|t| String::from_utf8_lossy(&t).trim_end_matches('\n').to_owned()).unwrap_or_default();
            if is("ACTION", "remove") {
                return Ok(News::Gone(path));
            }
            if is("ACTION", "add") && file("removable") == "removable" {
                let name = name(&all, file);
                return Ok(News::Come(path, name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let all = |of: &[(&str, &str)]| of.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect::<Properties>();
        let none = |_: &str| String::new();
        assert_eq!(name(&all(&[("ID_VENDOR", "Generic"), ("ID_MODEL_ENC", r"USB\x20Stick\\1\q"), ("ID_MODEL", "no")]), none), r"USB Stick\1q");
        assert_eq!(name(&all(&[("ID_VENDOR_FROM_DATABASE", "Maker")]), |f| if f == "product" { "Thing".into() } else { String::new() }), "Maker Thing");
        assert_eq!([name(&all(&[]), none), decoded(r"gr\xc3\xbcn\xzz\x2")], [String::new(), "grünx2".into()]);
    }

    #[test]
    fn messages() {
        let text = b"ACTION=add\0DEVPATH=/devices/a=b\0\0";
        let mut message = b"libudev\0\xfe\xed\xca\xfe".to_vec();
        for number in [40, 40, text.len() as u32, 0, 0, 0, 0] {
            message.extend(number.to_ne_bytes());
        }
        message.extend(text);
        assert_eq!(read(&message).unwrap(), HashMap::from([("ACTION".into(), "add".into()), ("DEVPATH".into(), "/devices/a=b".into())]));
        for end in 0..message.len() {
            assert_eq!(read(&message[..end]), None);
        }
    }
}
