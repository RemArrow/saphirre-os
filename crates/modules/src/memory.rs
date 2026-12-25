// SPDX-FileCopyrightText: 2024 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (GPL-2.0-only OR GPL-3.0-only) AND GPL-3.0-or-later

//! Says so when Linux had to end a program because there was no memory left, and offers to start it again.
use anyhow::{Context, Result, bail};
use futures_lite::{StreamExt, future, stream};
use saphirre_kde::config::{system_folders, user_folder};
use saphirre_kde::notify::{self, Event, Words};
use saphirre_kde::text::Texts;
use saphirre_kde::{menu, service};
use std::collections::HashMap;
use std::process::{Command, Stdio};
use zbus::message::Type;
use zbus::zvariant::Value;
use zbus::{Connection, MatchRule, Message, MessageStream, fdo};

const NAME: &str = "oom_notifier";
const AUTOSTART: &str = "@autostart.service";

/// Bytes that are written as a mark and two digits. If they aren't, `other` says what becomes of the mark.
fn unescape(text: &[u8], mark: &[u8], other: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text;
    while let [first, after @ ..] = rest {
        let Some(code) = rest.strip_prefix(mark) else {
            out.push(*first);
            rest = after;
            continue;
        };
        let digits = code.get(..2).filter(|d| d.iter().all(u8::is_ascii_hexdigit));
        if let Some(byte) = digits.and_then(|d| u8::from_str_radix(str::from_utf8(d).ok()?, 16).ok()) {
            out.push(byte);
            rest = &code[2..];
        } else {
            out.extend(other);
            rest = code;
        }
    }
    out
}

/// The name of a unit from its path on the bus. There, everything unusual is `_2d`, and in the name itself it is `\x2d`.
fn unit(path: &str) -> String {
    let name = unescape(path.rsplit('/').next().unwrap_or_default().as_bytes(), b"_", b"_");
    String::from_utf8_lossy(&unescape(&name, br"\x", br"\x")).into_owned()
}

/// Which entry of the menu a unit belongs to, see <https://systemd.io/DESKTOP_ENVIRONMENTS/>.
fn program(unit: &str) -> Option<&str> {
    let name = unit.strip_prefix("app-")?;
    // Then comes a number, so that there can be several.
    let name = name.rsplit_once('@').or(name.rsplit_once('-')).map_or(name, |(name, _)| name);
    // Who started it may stand before the name. Names can have dashes too, but then after a dot.
    match (name.find('-'), name.find('.')) {
        (Some(dash), Some(dot)) if dash > 0 && dash < dot => Some(&name[dash + 1..]),
        _ => Some(name),
    }
}

/// How to start it again.
enum Again {
    Program(String),
    Unit(String),
}

struct Victim {
    name: String,
    icon: String,
    again: Option<Again>,
}

fn victim(unit: String) -> Victim {
    let id = program(&unit).filter(|id| !id.is_empty());
    if let Some(entry) = id.and_then(menu::entry) {
        return Victim { name: entry.text("Name"), icon: entry.text("Icon"), again: Some(Again::Program(entry.id)) };
    }
    if let Some(id) = id.filter(|_| unit.ends_with(AUTOSTART)) {
        let files = std::iter::once(user_folder()).chain(system_folders()).map(|f| f.join("autostart").join(format!("{id}.desktop")));
        let entry = files.into_iter().find(|f| f.exists()).map(|file| menu::Entry { file, id: id.into() });
        if let Some(entry) = entry.filter(menu::Entry::is_there) {
            return Victim { name: entry.text("Name"), icon: entry.text("Icon"), again: Some(Again::Unit(unit)) };
        }
    }
    Victim { name: unit, icon: "edit-bomb-symbolic".into(), again: None }
}

async fn start(bus: &Connection, what: Again, token: Option<String>) -> Result<()> {
    match what {
        Again::Program(id) => {
            let mut command = Command::new("kstart");
            command.args(["--application", &id]).stdin(Stdio::null());
            // With it, the window may come to the front.
            command.envs(token.map(|t| ("XDG_ACTIVATION_TOKEN", t)));
            let mut child = command.spawn().context("can't run kstart")?;
            std::thread::spawn(move || child.wait());
        }
        Again::Unit(unit) => {
            service::ask(bus, service::SYSTEMD, "RestartUnit", &(unit, "replace")).await?;
        }
    }
    Ok(())
}

/// Shows the message, and waits until somebody closes it or clicks on the button.
async fn report(bus: Connection, unit: String) -> Result<()> {
    let texts = Texts::load(NAME);
    let victim = victim(unit);
    let text = if victim.again.is_some() {
        texts.get("@info", "<command>%1</command> has been terminated by the Linux kernel because the system is low on memory. Consider closing unused applications or browser tabs.")
    } else {
        texts.get("@info", "The background service <command>%1</command> has been terminated by the Linux kernel because the system is low on memory. Consider closing unused applications or browser tabs.")
    };
    let words = Words {
        title: texts.get("@title", "Memory Shortage Avoided"),
        text: text.replace("<command>", "").replace("</command>", "").replace("%1", &victim.name),
        icon: victim.icon,
        buttons: victim.again.iter().map(|_| texts.get("@action", "Restart Application")).collect(),
        stays: true,
    };
    let event = Event::new(NAME, "catastrophe");
    event.sound();
    let Some(message) = event.message(words) else { return Ok(()) };
    let [name, path, interface] = notify::PLACE;
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(name)?.path(path)?.interface(interface)?.build();
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    let mut endings = fdo::DBusProxy::new(&bus).await?.receive_name_owner_changed_with_args(&[(0, name), (2, "")]).await?;
    let reply = service::ask(&bus, notify::PLACE, "Notify", &message).await.context("nobody shows messages")?;
    let id: u32 = reply.body().deserialize()?;
    let Some(again) = victim.again else { return Ok(()) };
    let answer = async {
        let mut token = None;
        while let Some(Ok(signal)) = signals.next().await {
            let (header, body) = (signal.header(), signal.body());
            // After a restart, somebody else's message can have this number.
            if header.sender() != reply.header().sender() {
                continue;
            }
            match header.member().map(|m| m.as_str()) {
                Some("ActivationToken") => token = body.deserialize().ok().filter(|(i, _)| *i == id).map(|(_, t): (u32, String)| t).or(token),
                Some("ActionInvoked") if body.deserialize::<(u32, &str)>().is_ok_and(|a| a == (id, "1")) => return Some(token),
                Some("NotificationClosed") if body.deserialize::<(u32, u32)>().is_ok_and(|(i, _)| i == id) => return None,
                _ => {}
            }
        }
        None
    };
    let gone = async {
        endings.next().await;
        None
    };
    match future::or(answer, gone).await {
        Some(token) => start(&bus, again, token).await,
        None => Ok(()),
    }
}

/// Whether this says that memory ran out, while there was still something to end.
fn is_kill(signal: &Message) -> bool {
    let body = signal.body();
    let Ok((_, changed, _)) = body.deserialize::<(&str, HashMap<&str, Value>, Vec<&str>)>() else { return false };
    changed.get("Result") == Some(&Value::from("oom-kill")) && changed.get("MainPID") != Some(&Value::U32(0))
}

pub async fn run(bus: Connection) -> Result<()> {
    let watch = async |kind: &'static str| -> Result<_> {
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(service::SYSTEMD[0])?.interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.arg(0, kind)?.build();
        Ok(MessageStream::for_match_rule(rule, &bus, Some(1024)).await?)
    };
    let mut changes = stream::or(watch("org.freedesktop.systemd1.Scope").await?, watch("org.freedesktop.systemd1.Service").await?);
    // Without that, systemd says nothing.
    service::ask(&bus, service::SYSTEMD, "Subscribe", &()).await.context("systemd doesn't tell us")?;
    while let Some(change) = changes.next().await {
        let change = change?;
        if !is_kill(&change) {
            continue;
        }
        let Some(unit) = change.header().path().map(|p| unit(p)) else { continue };
        let own = bus.clone();
        bus.executor().spawn(async move {
            if let Err(e) = report(own, unit.clone()).await {
                eprintln!("{unit} ran out of memory: {e:#}");
            }
        }, "memory").detach();
    }
    bail!("the bus is gone")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(unit("/org/freedesktop/systemd1/unit/app_2dorg_2ekde_2ekate_40ab12_2eservice"), "app-org.kde.kate@ab12.service");
        assert_eq!(unit("/x/app_2dmy_5cx2dtool_40autostart_2eservice"), "app-my-tool@autostart.service");
        assert_eq!(unit("/x/gr_5cxc3_5cxbcn_2eservice"), "grün.service");
        assert_eq!(unit("/x/a_b_zz_2"), "a_b_zz_2");
        assert_eq!(unit(""), "");
    }

    #[test]
    fn programs() {
        assert_eq!(program("app-org.kde.kate@ab12.service"), Some("org.kde.kate"));
        assert_eq!(program("app-flatpak-org.mozilla.firefox-1234.scope"), Some("org.mozilla.firefox"));
        assert_eq!(program("app-org.kde.my-tool-1234.scope"), Some("org.kde.my-tool"));
        assert_eq!(program("app-my-tool@autostart.service"), Some("my-tool"));
        assert_eq!(program("app-"), Some(""));
        assert_eq!(program("pipewire.service"), None);
    }
}
