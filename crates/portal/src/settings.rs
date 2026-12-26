// SPDX-FileCopyrightText: 2018-2019 Red Hat Inc
// SPDX-FileCopyrightText: 2020 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The settings that programs in a sandbox can't read by themselves: light or dark, the accent colour, KDE's settings
//! for all programs, and what the compositor knows about the keyboard on the screen and a folded screen. Those of GTK's
//! programs come from `gnome`.
use crate::PATH;
use crate::gnome::{FONTS, Gnome};
use anyhow::{Context, Result};
use futures_lite::{Stream, StreamExt, future, stream};
use saphirre_kde::bus::{self, Properties};
use saphirre_kde::colors::{self, State, shades};
use saphirre_kde::config::Config;
use saphirre_kde::service::{self, Place};
use std::collections::HashMap;
use std::pin::Pin;
use zbus::message::Type;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, Message, fdo, interface};

pub const LOOK: &str = "org.freedesktop.appearance";
const SCHEME: &str = "color-scheme";
const ACCENT: &str = "accent-color";
const CALM: &str = "reduced-motion";
pub const CONTRAST: &str = "contrast";
const KEYBOARD: &str = "org.kde.VirtualKeyboard";
const TABLET: &str = "org.kde.TabletMode";
const SHARED: &str = "org.kde.kdeglobals";
/// What the compositor says when one of them has changed is called like the property.
const KEYS: [&str; 5] = ["active", "activeClientSupportsTextInput", "available", "enabled", "visible"];
const KWIN_KEYBOARD: Place = ["org.kde.KWin", "/VirtualKeyboard", "org.kde.kwin.VirtualKeyboard"];
const KWIN_TABLET: Place = ["org.kde.KWin", "/org/kde/KWin", "org.kde.KWin.TabletModeManager"];

type Group = HashMap<String, OwnedValue>;

fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue { OwnedValue::try_from(value.into()).unwrap_or_else(|_| false.into()) }

/// Light or dark, and the accent colour
#[derive(Clone, Copy, PartialEq)]
struct Look {
    scheme: u32,
    accent: [f64; 3],
}

impl Look {
    fn read() -> Self {
        let settings = colors::now();
        let [window, selection] = ["Window", "Selection"].map(|set| shades(&settings, set, State::Active).back);
        Self { scheme: if window.is_dark() { 1 } else { 2 }, accent: selection.floats() }
    }

    fn accent(&self) -> OwnedValue { owned((self.accent[0], self.accent[1], self.accent[2])) }
}

fn is_calm() -> OwnedValue { u32::from(Config::open("kdeglobals").get("KDE", "AnimationDurationFactor", 1f64) == 0.).into() }

fn look() -> Group {
    let look = Look::read();
    [(SCHEME, look.scheme.into()), (ACCENT, look.accent()), (CALM, is_calm())].map(|(k, v)| (k.to_owned(), v)).into()
}

/// KDE's portal has settings of its own as well, and mixes them in.
fn shared() -> Config { Config::open("xdg-desktop-portal-kderc") }

/// If a program asks for these groups, does it mean this one?
fn matches(group: &str, asked: &[String]) -> bool {
    let is_meant = |asked: &String| asked.is_empty() || asked.starts_with(group) || asked.strip_suffix('*').is_some_and(|a| group.starts_with(a));
    asked.is_empty() || asked.iter().any(is_meant)
}

pub struct Settings(pub Connection, pub Gnome);

impl Settings {
    async fn properties(&self, [service, path, interface]: Place<'_>) -> Properties { bus::properties(&self.0, service, path, interface).await.unwrap_or_default() }

    async fn keyboard(&self) -> Group {
        let shows = async { service::ask(&self.0, KWIN_KEYBOARD, "willShowOnActive", &()).await.is_ok_and(|r| r.body().deserialize().unwrap_or(false)) };
        let (all, shows) = future::zip(self.properties(KWIN_KEYBOARD), shows).await;
        let known = all.into_iter().filter(|(key, _)| KEYS.contains(&&**key));
        known.chain([("willShowOnActive".to_owned(), shows.into())]).collect()
    }

    async fn tablet(&self) -> Group {
        let all = self.properties(KWIN_TABLET).await;
        [("available", "tabletModeAvailable"), ("enabled", "tabletMode")].map(|(key, theirs)| (key.to_owned(), bus::yes(&all, theirs).into())).into()
    }
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    async fn read_all(&self, groups: Vec<String>) -> HashMap<String, Group> {
        let mut all = HashMap::new();
        if matches(LOOK, &groups) {
            let contrast = (CONTRAST.to_owned(), self.1.contrast().await.into());
            all.insert(LOOK.to_owned(), look().into_iter().chain([contrast]).collect());
        }
        all.extend(self.1.groups(|group| matches(group, &groups)).await);
        if matches(KEYBOARD, &groups) {
            all.insert(KEYBOARD.into(), self.keyboard().await);
        }
        if matches(TABLET, &groups) {
            all.insert(TABLET.into(), self.tablet().await);
        }
        if matches(SHARED, &groups) {
            let settings = shared();
            for group in settings.groups() {
                let name = format!("{SHARED}.{group}");
                if matches(&name, &groups) {
                    let keys = settings.keys(&group).into_iter();
                    all.insert(name, keys.map(|key| (settings.text(&group, &key).unwrap_or_default(), key)).map(|(text, key)| (key, owned(text))).collect());
                }
            }
        }
        all
    }

    async fn read(&self, group: &str, key: &str) -> fdo::Result<OwnedValue> {
        let found = match group {
            LOOK if key == CONTRAST => Some(self.1.contrast().await.into()),
            LOOK => look().remove(key),
            KEYBOARD => self.keyboard().await.remove(key),
            TABLET => self.tablet().await.remove(key),
            _ if group == FONTS || group.starts_with("org.gnome.") => self.1.get(group, key).await,
            _ if !group.starts_with(SHARED) => return Err(fdo::Error::UnknownProperty("Namespace is not supported".into())),
            _ => group.strip_prefix(SHARED).and_then(|g| g.strip_prefix('.')).and_then(|g| shared().text(g, key)).map(owned),
        };
        found.ok_or_else(|| fdo::Error::UnknownProperty("Property doesn't exist".into()))
    }

    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 { 1 }

    #[zbus(signal)]
    pub async fn setting_changed(to: &SignalEmitter<'_>, group: &str, key: &str, value: &Value<'_>) -> zbus::Result<()>;
}

type News = Pin<Box<dyn Stream<Item = zbus::Result<Message>> + Send>>;

/// Everything that can mean that a setting is new
async fn news(bus: &Connection) -> Result<News> {
    let from = |path, interface| anyhow::Ok(MatchRule::builder().msg_type(Type::Signal).path(path)?.interface(interface)?);
    let kwin = |[service, path, interface]: Place<'static>| anyhow::Ok(from(path, interface)?.sender(service)?.build());
    let rules = [
        from("/KGlobalSettings", "org.kde.KGlobalSettings")?.member("notifyChange")?.build(),
        from("/KDEPlatformTheme", "org.kde.KDEPlatformTheme")?.member("refreshFonts")?.build(),
        from("/KToolBar", "org.kde.KToolBar")?.member("styleChanged")?.build(),
        from("/kdeglobals", "org.kde.kconfig.notify")?.member("ConfigChanged")?.build(),
        kwin(KWIN_KEYBOARD)?,
        kwin(KWIN_TABLET)?,
    ];
    let mut all: News = Box::pin(stream::pending());
    for rule in rules {
        all = Box::pin(stream::race(all, service::listen(bus, rule).await?));
    }
    Ok(all)
}

/// The setting for all programs that KDE means with this change
fn meaning(member: &str, body: &zbus::message::Body) -> Option<[&'static str; 2]> {
    let kind = match member {
        "refreshFonts" => (1, 0),
        "styleChanged" => (6, 0),
        _ => body.deserialize::<(i32, i32)>().ok()?,
    };
    Some(match kind {
        (0, _) => ["General", "ColorScheme"],
        (1, _) => ["General", "font"],
        (2, _) => ["KDE", "widgetStyle"],
        // One such message comes for each size.
        (4, 0) => ["Icons", "Theme"],
        (6, _) => ["Toolbar style", "ToolButtonStyle"],
        _ => return None,
    })
}

/// Tells programs about settings that have changed.
pub async fn watch(bus: &Connection) -> Result<()> {
    let mut news = news(bus).await?;
    let to = SignalEmitter::new(bus, PATH)?;
    let mut last = Look::read();
    loop {
        let message = news.next().await.context("no bus")??;
        let (header, body) = (message.header(), message.body());
        let member = header.member().map(|m| m.as_str().to_owned()).unwrap_or_default();
        match header.path().map(|p| p.as_str()) {
            Some("/kdeglobals") => {
                let changed: HashMap<String, Vec<Vec<u8>>> = body.deserialize().unwrap_or_default();
                if changed.get("KDE").is_some_and(|keys| keys.iter().any(|k| k == b"AnimationDurationFactor")) {
                    Settings::setting_changed(&to, LOOK, CALM, &is_calm()).await?;
                }
            }
            Some(path) if path == KWIN_KEYBOARD[1] => {
                if let Some(key) = member.strip_suffix("Changed").filter(|k| KEYS.contains(k)) {
                    let [service, path, interface] = KWIN_KEYBOARD;
                    let all = bus::properties(bus, service, path, interface).await.unwrap_or_default();
                    Settings::setting_changed(&to, KEYBOARD, key, &bus::yes(&all, key).into()).await?;
                }
            }
            Some(path) if path == KWIN_TABLET[1] => {
                let key = match &*member {
                    "tabletModeChanged" => "enabled",
                    "tabletModeAvailableChanged" => "available",
                    _ => continue,
                };
                Settings::setting_changed(&to, TABLET, key, &body.deserialize::<bool>().unwrap_or_default().into()).await?;
            }
            _ => {
                let Some([group, key]) = meaning(&member, &body) else { continue };
                if key == "ColorScheme" {
                    let new = Look::read();
                    if new.scheme != last.scheme {
                        Settings::setting_changed(&to, LOOK, SCHEME, &new.scheme.into()).await?;
                    }
                    if new.accent != last.accent {
                        Settings::setting_changed(&to, LOOK, ACCENT, &new.accent()).await?;
                    }
                    last = new;
                }
                if let Some(text) = shared().text(group, key) {
                    Settings::setting_changed(&to, &format!("{SHARED}.{group}"), key, &text.into()).await?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_groups_are_meant() {
        let matches = |group: &str, asked: &[&str]| super::matches(group, &asked.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        assert!(matches(LOOK, &[]) && matches(LOOK, &[""]) && matches(LOOK, &["org.freedesktop.*"]) && matches(LOOK, &["*"]) && matches(LOOK, &["a", LOOK]));
        assert!(!matches(LOOK, &["org.freedesktop"]) && !matches(LOOK, &["org.kde.*"]));
        // A part of a group
        assert!(matches(SHARED, &["org.kde.kdeglobals.General"]) && !matches("org.kde.kdeglobals.KDE", &["org.kde.kdeglobals.General"]));
    }

    #[test]
    fn what_kde_means() {
        let body = |numbers: (i32, i32)| Message::signal("/a", "a.b", "c").unwrap().build(&numbers).unwrap().body();
        assert_eq!(meaning("notifyChange", &body((0, 0))), Some(["General", "ColorScheme"]));
        assert_eq!(meaning("notifyChange", &body((4, 0))), Some(["Icons", "Theme"]));
        assert_eq!(meaning("notifyChange", &body((4, 1))), None);
        assert_eq!(meaning("notifyChange", &body((5, 0))), None);
        assert_eq!(meaning("refreshFonts", &body((9, 9))), Some(["General", "font"]));
    }
}
