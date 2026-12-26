// SPDX-FileCopyrightText: 2016-2021 Red Hat Inc
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The settings of GTK's programs, for those in a sandbox, and what programs aren't allowed to do. xdg-desktop-portal-gtk
//! would have to run for these alone. GLib's own tool reads the settings; we understand what it writes.
use crate::PATH;
use crate::settings::Settings;
use anyhow::{Context, Result};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use async_lock::{Mutex, MutexGuard};
use futures_lite::{FutureExt, StreamExt, future};
use saphirre_kde::service;
use saphirre_kde::watch::Folders;
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{Array, Dict, OwnedValue, Signature, StructureBuilder, Value};
use zbus::{Connection, MatchRule, interface};

/// Programs see these.
const GROUPS: [&str; 10] = [
    "org.gnome.desktop.a11y",
    A11Y,
    "org.gnome.desktop.calendar",
    "org.gnome.desktop.input-sources",
    "org.gnome.desktop.interface",
    "org.gnome.desktop.peripherals.mouse",
    "org.gnome.desktop.privacy",
    "org.gnome.desktop.sound",
    "org.gnome.desktop.wm.preferences",
    "org.gnome.settings-daemon.plugins.xsettings",
];
const A11Y: &str = "org.gnome.desktop.a11y.interface";
const PRIVACY: &str = "org.gnome.desktop.privacy";
const LOCKDOWN: &str = "org.gnome.desktop.lockdown";
const LOCATION: &str = "org.gnome.system.location";
/// A number that is another one whenever there are other fonts
pub const FONTS: &str = "org.gnome.fontconfig";
const SERIAL: &str = "serial";
/// Several changes often come together.
const PAUSE: Duration = Duration::from_millis(50);
const FONTS_PAUSE: Duration = Duration::from_secs(2);

type Group = BTreeMap<String, OwnedValue>;
type All = HashMap<String, Group>;

/// Text as GLib writes it, such as `[('xkb', uint32 1), ('b', 2)]`
struct Text<'a>(&'a str);

impl<'a> Text<'a> {
    fn skip(&mut self, mark: &str) -> bool {
        self.0 = self.0.trim_start();
        let rest = self.0.strip_prefix(mark);
        self.0 = rest.unwrap_or(self.0);
        rest.is_some()
    }

    fn word(&mut self) -> &'a str {
        self.0 = self.0.trim_start();
        let end = self.0.find(|c: char| !c.is_alphanumeric() && !"+-._".contains(c)).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(end);
        self.0 = rest;
        word
    }

    fn string(&mut self, quote: char) -> Option<String> {
        let (mut text, mut all) = (String::new(), self.0.char_indices());
        while let Some((at, c)) = all.next() {
            if c == quote {
                self.0 = &self.0[at + 1..];
                return Some(text);
            }
            let code = |all: &mut std::str::CharIndices, size| char::from_u32(u32::from_str_radix(&all.take(size).map(|(_, c)| c).collect::<String>(), 16).ok()?);
            text.push(if c != '\\' { c } else {
                match all.next()?.1 {
                    'a' => '\u{7}',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'v' => '\u{b}',
                    'u' => code(&mut all, 4)?,
                    'U' => code(&mut all, 8)?,
                    other => other,
                }
            });
        }
        None
    }

    /// All up to this mark. GLib only says of the first one what kind it is.
    fn list(&mut self, end: &str, kind: Option<&Signature>) -> Option<Vec<Value<'static>>> {
        let (mut all, mut kind) = (Vec::new(), kind.cloned());
        while !self.skip(end) {
            let value = self.value(kind.as_ref())?;
            kind = Some(value.value_signature().clone());
            all.push(value);
            self.skip(",");
        }
        Some(all)
    }

    fn value(&mut self, kind: Option<&Signature>) -> Option<Value<'static>> {
        if self.skip("@") {
            let end = self.0.find(' ')?;
            let kind = Signature::try_from(&self.0[..end]).ok()?;
            self.0 = &self.0[end..];
            return self.value(Some(&kind));
        }
        for quote in ['\'', '"'] {
            if self.skip(quote.encode_utf8(&mut [0; 4])) {
                let text = self.string(quote)?;
                return match kind {
                    Some(Signature::ObjectPath) => zbus::zvariant::ObjectPath::try_from(text).ok().map(Value::from),
                    Some(Signature::Signature) => Signature::try_from(text.as_str()).ok().map(Value::from),
                    _ => Some(text.into()),
                };
            }
        }
        if self.skip("[") {
            let inside = if let Some(Signature::Array(kind)) = kind { Some(kind.signature().clone()) } else { None };
            let all = self.list("]", inside.as_ref())?;
            let mut list = Array::new(all.first().map(Value::value_signature).or(inside.as_ref())?);
            all.into_iter().try_for_each(|v| list.append(v)).ok()?;
            return Some(list.into());
        }
        if self.skip("(") {
            let kinds: Vec<_> = if let Some(Signature::Structure(all)) = kind { all.iter().cloned().map(Some).collect() } else { Vec::new() };
            let (mut all, mut count) = (StructureBuilder::new(), 0);
            while !self.skip(")") {
                all = all.append_field(self.value(kinds.get(count).and_then(Option::as_ref))?);
                count += 1;
                self.skip(",");
            }
            return all.build().ok().map(Value::from);
        }
        if self.skip("<") {
            let inside = self.value(None)?;
            return self.skip(">").then(|| Value::Value(Box::new(inside)));
        }
        if self.skip("{") {
            let mut kinds = if let Some(Signature::Dict { key, value }) = kind { Some((key.signature().clone(), value.signature().clone())) } else { None };
            let mut all = Vec::new();
            while !self.skip("}") {
                let key = self.value(kinds.as_ref().map(|k| &k.0))?;
                self.skip(":").then_some(())?;
                let value = self.value(kinds.as_ref().map(|k| &k.1))?;
                kinds = Some((key.value_signature().clone(), value.value_signature().clone()));
                all.push((key, value));
                self.skip(",");
            }
            let (key, value) = kinds?;
            let mut dict = Dict::new(&key, &value);
            all.into_iter().try_for_each(|(k, v)| dict.append(k, v)).ok()?;
            return Some(dict.into());
        }
        let word = self.word();
        let named = match word {
            "true" => return Some(true.into()),
            "false" => return Some(false.into()),
            "boolean" => Signature::Bool,
            "byte" => Signature::U8,
            "int16" => Signature::I16,
            "uint16" => Signature::U16,
            "int32" => Signature::I32,
            "uint32" => Signature::U32,
            "int64" => Signature::I64,
            "uint64" => Signature::U64,
            "double" => Signature::F64,
            "string" => Signature::Str,
            "objectpath" => Signature::ObjectPath,
            "signature" => Signature::Signature,
            _ => return number(word, kind),
        };
        self.value(Some(&named))
    }
}

fn number(word: &str, kind: Option<&Signature>) -> Option<Value<'static>> {
    if let Some(byte) = word.strip_prefix("0x") {
        return u8::from_str_radix(byte, 16).ok().map(Value::from);
    }
    Some(match kind {
        Some(Signature::U8) => word.parse::<u8>().ok()?.into(),
        Some(Signature::I16) => word.parse::<i16>().ok()?.into(),
        Some(Signature::U16) => word.parse::<u16>().ok()?.into(),
        Some(Signature::U32) => word.parse::<u32>().ok()?.into(),
        Some(Signature::I64) => word.parse::<i64>().ok()?.into(),
        Some(Signature::U64) => word.parse::<u64>().ok()?.into(),
        Some(Signature::F64) => word.parse::<f64>().ok()?.into(),
        _ => word.parse::<i32>().map(Value::from).or_else(|_| word.parse::<f64>().map(Value::from)).ok()?,
    })
}

/// Each line has a group, a key and a value.
fn understand(text: &str) -> All {
    let mut all = All::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, ' ');
        let (Some(group), Some(key), Some(value)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if GROUPS.contains(&group) || [LOCKDOWN, LOCATION].contains(&group) {
            if let Some(value) = Text(value).value(None).and_then(|v| OwnedValue::try_from(v).ok()) {
                all.entry(group.to_owned()).or_default().insert(key.to_owned(), value);
            } else {
                eprintln!("nobody understands {line}");
            }
        }
    }
    all
}

/// All settings as they are now, or nothing if it doesn't work
async fn read() -> Option<All> {
    let output = blocking::unblock(|| Command::new("gsettings").arg("list-recursively").stdin(Stdio::null()).output()).await;
    match output {
        Ok(o) if o.status.success() => Some(understand(&String::from_utf8_lossy(&o.stdout))),
        other => {
            eprintln!("no settings of GTK's programs: {other:?}");
            None
        }
    }
}

fn yes(all: &All, group: &str, key: &str) -> bool { all.get(group).and_then(|g| g.get(key)).is_some_and(|v| matches!(**v, Value::Bool(true))) }

/// The same for all parts of this program. Nobody reads anything until a program asks for it.
#[derive(Clone)]
pub struct Gnome {
    known: Arc<Mutex<Option<All>>>,
    fonts: Arc<Mutex<i32>>,
    /// Has a program asked about the fonts?
    asked: (Sender<()>, Receiver<()>),
}

impl Default for Gnome {
    fn default() -> Self { Self { known: Arc::default(), fonts: Arc::default(), asked: async_channel::bounded(1) } }
}

impl Gnome {
    async fn serial(&self) -> OwnedValue {
        let _ = self.asked.0.try_send(());
        (*self.fonts.lock().await).into()
    }

    async fn all(&self) -> MutexGuard<'_, Option<All>> {
        let mut known = self.known.lock().await;
        if known.is_none() {
            *known = read().await;
        }
        known
    }

    /// The groups that somebody means
    pub async fn groups(&self, is_meant: impl Fn(&str) -> bool) -> HashMap<String, HashMap<String, OwnedValue>> {
        let mut found = HashMap::new();
        if is_meant(FONTS) {
            found.insert(FONTS.to_owned(), HashMap::from([(SERIAL.to_owned(), self.serial().await)]));
        }
        if GROUPS.iter().any(|g| is_meant(g)) {
            let all = self.all().await;
            for (name, group) in all.iter().flatten().filter(|(name, _)| GROUPS.contains(&&***name) && is_meant(name)) {
                found.insert(name.clone(), group.clone().into_iter().collect());
            }
        }
        found
    }

    pub async fn get(&self, group: &str, key: &str) -> Option<OwnedValue> {
        if group == FONTS {
            return if key == SERIAL { Some(self.serial().await) } else { None };
        }
        GROUPS.contains(&group).then_some(())?;
        self.all().await.as_ref()?.get(group)?.get(key).cloned()
    }

    /// Whether somebody needs strong colours to see well
    pub async fn contrast(&self) -> u32 { self.all().await.as_ref().is_some_and(|all| yes(all, A11Y, "high-contrast")).into() }

    /// Tells programs about settings that have changed, if anybody knows the old ones.
    async fn renew(&self, bus: &Connection) -> Result<()> {
        let mut known = self.known.lock().await;
        let Some(old) = &*known else { return Ok(()) };
        // What is locked stays locked.
        let Some(new) = read().await else { return Ok(()) };
        let to = SignalEmitter::new(bus, PATH)?;
        for name in GROUPS {
            let before = old.get(name);
            for (key, value) in new.get(name).into_iter().flatten().filter(|(key, value)| before.and_then(|g| g.get(*key)) != Some(*value)) {
                Settings::setting_changed(&to, name, key, value).await?;
            }
        }
        let is_strong = yes(&new, A11Y, "high-contrast");
        if is_strong != yes(old, A11Y, "high-contrast") {
            Settings::setting_changed(&to, crate::settings::LOOK, crate::settings::CONTRAST, &u32::from(is_strong).into()).await?;
        }
        let news: HashMap<_, _> = LOCKS.iter().filter(|l| l.is_closed(&new) != l.is_closed(old)).map(|l| (l.name, Value::from(l.is_closed(&new)))).collect();
        if !news.is_empty() {
            bus.emit_signal(None::<&str>, PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", &("org.freedesktop.impl.portal.Lockdown", news, Vec::<&str>::new())).await?;
        }
        *known = Some(new);
        Ok(())
    }

    /// GTK's settings are kept by a program that says when somebody has changed them.
    async fn settings(&self, bus: &Connection) -> Result<()> {
        let rule = MatchRule::builder().msg_type(Type::Signal).interface("ca.desrt.dconf.Writer")?.member("Notify")?.build();
        let mut news = service::listen(bus, rule).await?;
        loop {
            let message = news.next().await.context("no bus")??;
            let is_ours = message.body().deserialize::<(&str, Vec<&str>, &str)>().is_ok_and(|(path, ..)| path.starts_with("/org/gnome/") || "/org/gnome/".starts_with(path));
            if is_ours {
                while future::or(async { news.next().await.is_some() }, async { Timer::after(PAUSE).await; false }).await {}
                self.renew(bus).await?;
            }
        }
    }

    async fn fonts(&self, bus: &Connection) -> Result<()> {
        self.asked.1.recv().await?;
        let home = |name: &str, usual: &str| env::var_os(name).map(PathBuf::from).or_else(|| Some(env::home_dir()?.join(usual)));
        let places = [Some("/etc/fonts".into()), Some("/usr/share/fonts".into()), Some("/usr/local/share/fonts".into()), home("XDG_DATA_HOME", ".local/share").map(|f| f.join("fonts")),
            home("XDG_CONFIG_HOME", ".config").map(|f| f.join("fontconfig")), env::home_dir().map(|f| f.join(".fonts"))];
        loop {
            let mut folders = Folders::new()?;
            for place in places.iter().flatten() {
                folders.add_all(place, ());
            }
            loop {
                folders.wait().await?;
                if !folders.read()?.is_empty() {
                    break;
                }
            }
            // Until nobody writes any more
            while async { folders.wait().await.is_ok() }.or(async { Timer::after(FONTS_PAUSE).await; false }).await {
                folders.read()?;
            }
            let mut serial = self.fonts.lock().await;
            *serial += 1;
            Settings::setting_changed(&SignalEmitter::new(bus, PATH)?, FONTS, SERIAL, &(*serial).into()).await?;
        }
    }

    pub async fn watch(&self, bus: &Connection) -> Result<()> { self.settings(bus).or(self.fonts(bus)).await }
}

/// Something that nobody may do
struct Lock {
    name: &'static str,
    from: [&'static str; 2],
    /// The setting allows it.
    is_reverse: bool,
}

impl Lock {
    fn is_closed(&self, all: &All) -> bool { yes(all, self.from[0], self.from[1]) != self.is_reverse }
}

const fn lock(name: &'static str, group: &'static str) -> Lock { Lock { name, from: [group, name], is_reverse: false } }

const LOCKS: [Lock; 7] = [
    lock("disable-printing", LOCKDOWN),
    lock("disable-save-to-disk", LOCKDOWN),
    lock("disable-application-handlers", LOCKDOWN),
    Lock { name: "disable-location", from: [LOCATION, "enabled"], is_reverse: true },
    lock("disable-camera", PRIVACY),
    lock("disable-microphone", PRIVACY),
    lock("disable-sound-output", PRIVACY),
];

/// If nobody knows the settings, only that is closed which somebody has to allow.
fn is_closed(name: &str, all: Option<&All>) -> bool { LOCKS.iter().find(|l| l.name == name).is_some_and(|lock| all.map_or(lock.is_reverse, |all| lock.is_closed(all))) }

pub struct Lockdown(pub Gnome);

impl Lockdown {
    async fn is_closed(&self, name: &str) -> bool {
        is_closed(name, self.0.all().await.as_ref())
    }
}

#[interface(name = "org.freedesktop.impl.portal.Lockdown")]
impl Lockdown {
    #[zbus(property, name = "disable-printing")]
    async fn printing(&self) -> bool { self.is_closed("disable-printing").await }

    #[zbus(property, name = "disable-save-to-disk")]
    async fn saving(&self) -> bool { self.is_closed("disable-save-to-disk").await }

    #[zbus(property, name = "disable-application-handlers")]
    async fn handlers(&self) -> bool { self.is_closed("disable-application-handlers").await }

    #[zbus(property, name = "disable-location")]
    async fn location(&self) -> bool { self.is_closed("disable-location").await }

    #[zbus(property, name = "disable-camera")]
    async fn camera(&self) -> bool { self.is_closed("disable-camera").await }

    #[zbus(property, name = "disable-microphone")]
    async fn microphone(&self) -> bool { self.is_closed("disable-microphone").await }

    #[zbus(property, name = "disable-sound-output")]
    async fn sound(&self) -> bool { self.is_closed("disable-sound-output").await }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_glib_writes() {
        let is = |text: &str, kind: &str, value: &str| {
            let read = Text(text).value(None).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((read.value_signature().to_string(), read.to_string()), (kind.to_owned(), value.to_owned()), "{text}");
        };
        is("true", "b", "true");
        is("-5", "i", "-5");
        is("uint32 30", "u", "uint32 30");
        is("1.5", "d", "1.5");
        is("0.0", "d", "0.");
        is("'Noto Sans 10'", "s", "\"Noto Sans 10\"");
        is(r#""it's""#, "s", "\"it's\"");
        is(r"'a\\b\'c\n\u00fc'", "s", "\"a\\\\b'c\\n\u{fc}\"");
        is("@as []", "as", "@as []");
        is("@a(ss) []", "a(ss)", "@a(ss) []");
        is("@a{sv} {}", "a{sv}", "@a{sv} {}");
        is("[('xkb', 'us'), ('xkb', 'de+neo')]", "a(ss)", "[(\"xkb\", \"us\"), (\"xkb\", \"de+neo\")]");
        is("[uint32 1, 2]", "au", "[uint32 1, 2]");
        is("(uint32 1, 'b')", "(us)", "(uint32 1, \"b\")");
        is("{'a': <1.0>, 'b': <@as []>}", "a{sv}", "{\"a\": <1.>, \"b\": <@as []>}");
        is("byte 0x1f", "y", "byte 0x1f");
        for odd in ["", "[", "('a'", "{'a' 1}", "nothing", "<1", "@as", "'a", "[]"] {
            assert!(Text(odd).value(None).is_none(), "{odd}");
        }
    }

    #[test]
    fn which_settings_count() {
        let all = understand("org.gnome.desktop.interface font-name 'Noto Sans 10'\norg.gnome.shell favorites ['a']\norg.gnome.system.location enabled true\norg.gnome.desktop.privacy disable-camera true\nnonsense\n");
        assert_eq!((all.len(), all["org.gnome.desktop.interface"].len()), (3, 1));
        let closed = |all: &All| LOCKS.iter().filter(|l| l.is_closed(all)).map(|l| l.name).collect::<Vec<_>>();
        assert_eq!(closed(&all), ["disable-camera"]);
        // Nobody finds out where the computer is unless somebody allows that.
        assert_eq!(closed(&All::new()), ["disable-location"]);
    }

    #[test]
    fn locks() {
        let all = understand("org.gnome.system.location enabled true\norg.gnome.desktop.privacy disable-camera true\norg.gnome.desktop.lockdown disable-printing false");
        let closed = |all: Option<&All>| LOCKS.iter().filter(|l| is_closed(l.name, all)).map(|l| l.name).collect::<Vec<_>>();
        assert_eq!(closed(Some(&all)), ["disable-camera"]);
        assert_eq!(closed(Some(&All::new())), ["disable-location"]);
        assert_eq!(closed(None), ["disable-location"]);
        assert!(!is_closed("something else", Some(&all)));
    }
}
