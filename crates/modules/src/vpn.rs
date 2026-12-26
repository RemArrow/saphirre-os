// SPDX-FileCopyrightText: 2010 Andrey Borzenkov <arvidjaar@gmail.com>
// SPDX-FileCopyrightText: 2011 Ilia Kats <ilia-kats@gmx.net>
// SPDX-FileCopyrightText: 2013 Lukáš Tinkl <ltinkl@redhat.com>
// SPDX-FileCopyrightText: 2013-2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2020 Douglas Kosovic <doug@uq.edu.au>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! What each kind of VPN wants to know. Those that we don't know bring a window of their own.
use crate::passwords::{NOT_NEEDED, NOT_SAVED, Words};
use anyhow::{Context, Result};
use saphirre_kde::ask::Field;
use saphirre_kde::text::Texts;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::{fs, thread};

const START: &str = "org.freedesktop.NetworkManager.";
const PLACES: [&str; 3] = ["/usr/lib/NetworkManager/VPN", "/etc/NetworkManager/VPN", "/usr/local/lib/NetworkManager/VPN"];
const MESSAGE: &str = "x-vpn-message:";
const HIDDEN: &str = "x-dynamic-challenge:";
const OPEN: &str = "x-dynamic-challenge-echo:";

/// A window with fields, and the names for what is in them. A text can have more than one.
#[derive(Debug, Default, PartialEq)]
pub struct Form {
    pub fields: Vec<(Vec<String>, Field)>,
    /// What else people should know
    pub text: String,
}

/// Without its long start
pub fn short(service: &str) -> &str { service.rsplit('.').next().unwrap_or(service) }

/// Some passwords belong to a program that keeps keys for SSH. Nobody has to type them in.
pub fn with_ssh(service: &str, data: &Words) -> Option<&'static str> {
    let is = |key: &str, value: &str| data.get(key).is_some_and(|v| v == value);
    match service.strip_prefix(START)? {
        "ssh" if is("auth-type", "ssh-agent") => Some("ssh-auth-sock"),
        "strongswan" if is("method", "agent") => Some("agent"),
        _ => None,
    }
}

/// What the window for this VPN has in it. Nothing if we don't know it.
pub fn form(service: &str, data: &Words, secrets: &Words, hints: &[String]) -> Option<Form> {
    let name = service.strip_prefix(START)?;
    let texts = Texts::load(&format!("plasmanetworkmanagement_{name}ui"));
    let say = |text: &str| {
        let found = texts.get("", text);
        // Some have a space at the end.
        if found == text { texts.get("", &format!("{text} ")).trim_end().into() } else { found }
    };
    let get = |key: &str| data.get(key).map_or("", |t| t);
    let flags = |key: &str| get(&format!("{key}-flags")).parse::<u32>().unwrap_or(0);
    let wants = |key: &str| flags(key) & NOT_NEEDED == 0;
    let asked = Asked::new(hints);
    let mut form = Form::default();
    let mut add = |key: &str, label: String| form.fields.push((vec![key.into()], Field { label, text: secrets.get(key).cloned().unwrap_or_default(), ..Field::default() }));
    match name {
        "openvpn" if !asked.keys.is_empty() => return Some(asked.form(&texts)),
        "openvpn" => {
            let kind = get("connection-type");
            if kind == "password" || kind == "password-tls" && wants("password") {
                add("password", say("Password:"));
            }
            if ["tls", "password-tls"].contains(&kind) && data.contains_key("key") && wants("cert-pass") {
                add("cert-pass", say("Key Password:"));
            }
            if data.contains_key("proxy-server") && wants("http-proxy-password") {
                add("http-proxy-password", say("Proxy Password:"));
            }
            form.text = asked.message.unwrap_or_default().into();
        }
        "vpnc" => {
            let mut about = Vec::new();
            for (key, label, who, name) in [("Xauth password", "User Password:", "Username:", "Xauth username"), ("IPSec secret", "Group Password:", "Group name:", "IPSec ID")] {
                if wants(key) {
                    add(key, say(label));
                    if !get(name).is_empty() {
                        about.push(format!("{} {}", say(who), get(name)));
                    }
                }
            }
            form.text = about.join("\n");
        }
        "l2tp" => {
            match get("user-auth-type") {
                "" | "password" if wants("password") => add("password", say("User Password:")),
                "tls" if wants("user-certpass") => add("user-certpass", say("User Certificate Password:")),
                _ => {}
            }
            match get("machine-auth-type") {
                "tls" if wants("machine-certpass") => add("machine-certpass", say("Machine Certificate Password:")),
                "psk" if wants("ipsec-psk") => add("ipsec-psk", say("Pre-shared Key:")),
                _ => {}
            }
        }
        "libreswan" => {
            for (key, modes, label) in [("xauthpassword", "xauthpasswordinputmodes", "User password:"), ("pskvalue", "pskinputmodes", "Group password:")] {
                if get(modes) != "unused" {
                    add(key, say(label));
                }
            }
            if !get("leftid").is_empty() {
                form.text = format!("{} {}", say("Group name:"), get("leftid"));
            }
        }
        "strongswan" => {
            let label = |context: &str, text: &str| texts.get(context, text);
            match get("method") {
                _ if get("secret_type") == "unused" => {}
                "agent" => {}
                "key" => add("password", label("@label:textbox password label for private key password", "Private Key Password:")),
                "smartcard" => add("password", label("@label:textbox password label for smartcard pin", "PIN:")),
                "eap" => add("password", label("@label:textbox password label for EAP password", "Password:")),
                _ => add("password", say("Password:")),
            }
        }
        "fortisslvpn" => {
            let once = |label: String| {
                // It has two names for the same thing. Nobody can use it a second time, so it may be seen.
                let is_there = [flags("otp") == NOT_SAVED, data.contains_key("2fa-flags")];
                let keys = ["otp", "2fa"].into_iter().zip(is_there).filter(|(_, has)| *has || is_there == [false; 2]).map(|(k, _)| k.to_owned());
                (keys.collect(), Field { label, open: true, ..Field::default() })
            };
            if let [label, message] = hints {
                let parts: Vec<_> = message.rsplitn(3, ':').take(2).collect();
                return Some(Form { fields: vec![once(label.clone())], text: parts.into_iter().rev().collect::<Vec<_>>().join(":") });
            }
            if flags("password") == NOT_SAVED {
                add("password", say("Password:"));
            }
            if flags("otp") == NOT_SAVED {
                form.fields.push(once(say("Token:")));
            }
        }
        "iodine" | "pptp" | "ssh" | "sstp" => add("password", say("Password:")),
        _ => return None,
    }
    Some(form)
}

/// What an OpenVPN server wants to know now
struct Asked<'a> {
    message: Option<&'a str>,
    keys: Vec<&'a str>,
}

impl<'a> Asked<'a> {
    fn new(hints: &'a [String]) -> Self {
        let (messages, keys): (Vec<&str>, _) = hints.iter().map(|h| &**h).filter(|h| !h.is_empty()).partition(|h| h.starts_with(MESSAGE));
        Self { message: messages.last().and_then(|m| m.strip_prefix(MESSAGE)).filter(|m| !m.is_empty()), keys }
    }

    fn form(&self, texts: &Texts) -> Form {
        let say = |text: &str| texts.get("", text);
        // The message is about the only one.
        let own = self.message.filter(|_| self.keys.len() == 1).map(|m| if m.ends_with(':') { m.to_owned() } else { format!("{}:", m.strip_suffix('.').unwrap_or(m)) });
        let field = |key: &&str| {
            let label = own.clone().unwrap_or_else(|| {
                say(match *key {
                    "cert-pass" => "Key Password:",
                    "http-proxy-password" => "Proxy Password:",
                    _ => "Password:",
                })
            });
            // Something that is only good for once needs no secrecy.
            let is_once = || ["OTP", "authenticator", "code", "token", "one-time password"].iter().any(|t| label.to_lowercase().contains(&say(t).to_lowercase()));
            let open = key.starts_with(OPEN) || !key.starts_with(HIDDEN) && is_once();
            (vec![(*key).to_owned()], Field { label, open, ..Field::default() })
        };
        Form { fields: self.keys.iter().map(field).collect(), text: self.message.filter(|_| own.is_none()).unwrap_or_default().into() }
    }
}

/// What stands behind `key` in a part of a file like those for programs
fn entry<'a>(file: &'a str, part: &str, key: &str) -> Option<&'a str> {
    let mut lines = file.lines().map(str::trim).skip_while(|l| l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) != Some(part)).skip(1).take_while(|l| !l.starts_with('['));
    lines.find_map(|l| Some(l.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim()))
}

/// The program with the VPN's own window, and whether it wants to know the server's hints
#[derive(Debug, PartialEq)]
pub struct Own {
    program: PathBuf,
    hints: bool,
}

pub fn own(service: &str) -> Option<Own> { PLACES.iter().find_map(|place| own_in(place.as_ref(), service)) }

fn own_in(place: &Path, service: &str) -> Option<Own> {
    let files = fs::read_dir(place).ok()?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "name"));
    files.filter_map(|f| fs::read_to_string(f.path()).ok()).find_map(|file| {
        let is_it = entry(&file, "VPN Connection", "service") == Some(service) || entry(&file, "VPN Connection", "aliases").is_some_and(|a| a.split(';').any(|a| a.trim() == service));
        let program = Path::new("/usr/lib").join(entry(&file, "GNOME", "auth-dialog")?);
        (is_it && program.exists()).then(|| Own { program, hints: entry(&file, "GNOME", "supports-hints") == Some("true") })
    })
}

/// What this is about
pub struct About<'a> {
    pub id: &'a str,
    pub uuid: &'a str,
    pub service: &'a str,
    pub data: &'a Words,
    pub secrets: &'a Words,
    pub hints: &'a [String],
    /// The last answer was wrong.
    pub again: bool,
}

/// Ends the program when nobody wants the answer any more.
struct Running(Arc<Mutex<Child>>);

impl Drop for Running {
    fn drop(&mut self) {
        let child = self.0.clone();
        thread::spawn(move || {
            let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// Opens that window. Nothing if the user doesn't want to say it.
pub async fn ask(own: &Own, about: &About<'_>) -> Result<Option<Words>> {
    let mut command = Command::new(&own.program);
    command.args(["-u", about.uuid, "-n", about.id, "-s", about.service, "-i"]);
    if about.again {
        command.arg("-r");
    }
    if own.hints {
        command.args(about.hints.iter().flat_map(|h| ["-t", h]));
    }
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().with_context(|| own.program.display().to_string())?;
    let (mut to, mut from) = (child.stdin.take().context("no way in")?, BufReader::new(child.stdout.take().context("no way out")?));
    let running = Running(Arc::new(Mutex::new(child)));
    let mut text = String::new();
    for (kind, all) in [("DATA", about.data), ("SECRET", about.secrets)] {
        for (key, value) in all {
            // More lines of the same start like this.
            text += &format!("{kind}_KEY={key}\n{kind}_VAL={}\n\n", value.replace('\n', "\n="));
        }
    }
    text += "DONE\n\n";
    let (sender, answer) = async_channel::bounded(1);
    thread::spawn(move || {
        let mut read = || {
            to.write_all(text.as_bytes())?;
            to.flush()?;
            let all = pairs(&mut from)?;
            let _ = to.write_all(b"QUIT\n\n");
            anyhow::Ok(all)
        };
        let _ = sender.send_blocking(read());
    });
    let all = answer.recv().await?;
    drop(running);
    all
}

/// A line for each name and one for what it is, which can be empty. An empty name is the end. Without an answer, there isn't
/// even that.
fn pairs(from: &mut impl BufRead) -> Result<Option<Words>> {
    let mut line = || -> Result<Option<String>> {
        let mut line = String::new();
        from.read_line(&mut line)?;
        Ok(line.strip_suffix('\n').map(ToOwned::to_owned))
    };
    let mut all = Words::new();
    while let Some(key) = line()? {
        if key.is_empty() {
            return Ok(Some(all));
        }
        all.insert(key, line()?.context("half an answer")?);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn words<const N: usize>(all: [(&str, &str); N]) -> Words { all.into_iter().map(|(k, v)| (k.into(), v.into())).collect() }

    fn asks(name: &str, data: &Words, hints: &[&str]) -> Vec<String> {
        let hints: Vec<_> = hints.iter().map(|h| (*h).to_owned()).collect();
        let form = form(&format!("{START}{name}"), data, &words([("password", "old")]), &hints).unwrap();
        form.fields.into_iter().map(|(keys, f)| format!("{} {}{}{}", keys.join("+"), f.label, f.text, if f.open { " open" } else { "" })).collect()
    }

    #[test]
    fn each_kind_asks_something_else() {
        assert_eq!(asks("openvpn", &words([("connection-type", "password-tls"), ("key", "/k"), ("cert-pass-flags", "4")]), &[]), ["password Password:old"]);
        assert_eq!(asks("openvpn", &words([("connection-type", "static-key")]), &[]), [""; 0]);
        assert_eq!(asks("openvpn", &Words::new(), &["x-vpn-message:Enter your code.", "x-dynamic-challenge-echo:abc"]), ["x-dynamic-challenge-echo:abc Enter your code: open"]);
        assert_eq!(asks("openvpn", &Words::new(), &["cert-pass"]), ["cert-pass Key Password:"]);
        assert_eq!(asks("openvpn", &Words::new(), &["password", "cert-pass"]), ["password Password:", "cert-pass Key Password:"]);
        assert_eq!(asks("openvpn", &words([("connection-type", "password")]), &["x-vpn-message:Wrong."]), ["password Password:old"]);
        assert_eq!(form("org.freedesktop.NetworkManager.openvpn", &Words::new(), &Words::new(), &["x-vpn-message:Wrong.".into()]).unwrap().text, "Wrong.");
        assert_eq!(asks("fortisslvpn", &Words::new(), &["Token", "a:b:c"]), ["otp+2fa Token open"]);
        assert_eq!(asks("fortisslvpn", &words([("2fa-flags", "0")]), &["Token", "a:b:c"]), ["2fa Token open"]);
        assert_eq!(asks("l2tp", &words([("machine-auth-type", "psk")]), &[]), ["password User Password:old", "ipsec-psk Pre-shared Key:"]);
        assert_eq!(asks("strongswan", &words([("method", "agent")]), &[]), [""; 0]);
        assert_eq!(asks("fortisslvpn", &words([("otp-flags", "2"), ("2fa-flags", "0")]), &[]), ["otp+2fa Token: open"]);
        assert_eq!(form("org.freedesktop.NetworkManager.openconnect", &Words::new(), &Words::new(), &[]), None);
        assert_eq!(form("com.example.vpn", &Words::new(), &Words::new(), &[]), None);
    }

    #[test]
    fn windows_of_others() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("window");
        let write = |text: &str| {
            fs::write(&script, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        };
        write("printf '%s|' \"$@\" >&2; while read -r l && [ \"$l\" != DONE ]; do all=\"$all$l,\"; done; printf 'cookie\\n%s\\nform:a b\\n\\n\\n\\n' \"$all\"; read -r l; read -r l; [ \"$l\" = QUIT ]");
        fs::write(folder.path().join("a.name"), format!("[VPN Connection]\nname=x\nservice = org.x.a\naliases=org.x.b;org.x.c\n\n[GNOME]\nauth-dialog={}\nsupports-hints=true\n", script.display())).unwrap();
        assert_eq!(own_in(folder.path(), "org.x"), None);
        let own = own_in(folder.path(), "org.x.c").unwrap();
        assert!(own.hints && own == own_in(folder.path(), "org.x.a").unwrap());
        let (data, secrets) = (words([("gateway", "a\nb")]), words([("old", "1")]));
        let about = About { id: "My VPN", uuid: "u", service: "org.x.a", data: &data, secrets: &secrets, hints: &["h".into()], again: true };
        let reply = async_io::block_on(ask(&own, &about)).unwrap().unwrap();
        assert_eq!(reply, words([("cookie", "DATA_KEY=gateway,DATA_VAL=a,=b,,SECRET_KEY=old,SECRET_VAL=1,,"), ("form:a b", "")]));
        // In pieces, with one of them ending like the whole answer
        write("printf 'a\\n\\n'; sleep 0.1; printf 'b'; sleep 0.1; printf '\\nc\\n\\n\\n'; read -r l");
        assert_eq!(async_io::block_on(ask(&own, &about)).unwrap(), Some(words([("a", ""), ("b", "c")])));
        write("printf '\\n\\n'");
        assert_eq!(async_io::block_on(ask(&own, &about)).unwrap(), Some(Words::new()));
        write("printf 'a\\n'");
        assert!(async_io::block_on(ask(&own, &about)).is_err());
        write("exit 1");
        assert_eq!(async_io::block_on(ask(&own, &about)).unwrap(), None);
    }
}
