// SPDX-FileCopyrightText: 2019 Aleix Pol Gonzalez <aleixpol@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Starts the desktop and waits for its end, in place of KDE's `startplasma-wayland`. systemd starts all the programs. It
//! gets the variables that they need from us, and gets rid of them afterwards.
use crate::defaults;
use crate::environment::{Environment, Places, is_of_session};
use anyhow::{Context, Result, bail};
use async_channel::Receiver;
use async_io::Timer;
use futures_lite::{FutureExt, StreamExt, future};
use saphirre_kde::bus;
use saphirre_kde::config::Config;
use saphirre_kde::service::{self, Owners, Place, SYSTEMD};
use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, Instant};
use zbus::fdo::DBusProxy;
use zbus::message::Type;
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, MatchRule, Message};

const SPLASH: Place = ["org.kde.KSplash", "/KSplash", "org.kde.KSplash"];
const LOCALE: Place = ["org.freedesktop.locale1", "/org/freedesktop/locale1", "org.freedesktop.locale1"];
const KEYBOARD: [(&str, &str); 4] =
    [("XKB_DEFAULT_MODEL", "X11Model"), ("XKB_DEFAULT_LAYOUT", "X11Layout"), ("XKB_DEFAULT_VARIANT", "X11Variant"), ("XKB_DEFAULT_OPTIONS", "X11Options")];
const DESKTOP: &str = "plasma-workspace-wayland.target";
/// As long as one of these is there, the session isn't over.
const ALIVE: [&str; 2] = ["org.kde.KWinWrapper", "org.kde.Shutdown"];
/// KDE's windows about crashes are called like this. They can stay a while after everything else.
const CRASHES: &str = "org.kde.drkonqi-";
const LOOK: Duration = Duration::from_secs(5);
/// Nobody should wait for the desktop because of something small.
const PATIENCE: Duration = Duration::from_secs(5);
/// How often to ask whether the compositor still tries to start
const START: Duration = Duration::from_secs(1);

/// systemd's answer, or nothing if it isn't there
pub async fn systemd(bus: &Connection, method: &str, what: &(impl zbus::export::serde::Serialize + zbus::zvariant::DynamicType)) -> Option<Message> {
    service::ask(bus, SYSTEMD, method, what).await.inspect_err(|e| eprintln!("saphirre-session: systemd doesn't {method}: {e}")).ok()
}

/// The variables that systemd gives to all programs
async fn theirs(bus: &Connection) -> BTreeMap<String, String> {
    let [service, path, interface] = SYSTEMD;
    let all = bus::properties(bus, service, path, interface).await.unwrap_or_default();
    bus::list::<String>(&all, "Environment").iter().filter_map(|l| l.split_once('=')).filter(|(k, _)| !k.is_empty()).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

/// The keyboard of the console, if nobody has chosen another one
pub async fn add_keyboard(all: &mut Environment) {
    let [service, path, interface] = LOCALE;
    let locale = async {
        let system = service::system().await?;
        service::drive(&system, bus::properties(&system, service, path, interface)).await
    };
    let late = async {
        Timer::after(PATIENCE).await;
        bail!("no answer")
    };
    match locale.or(late).await {
        Ok(locale) => KEYBOARD.iter().map(|(name, key)| (name, bus::text(&locale, key))).filter(|(_, v)| !v.is_empty()).for_each(|(name, v)| all.set(name, v)),
        Err(e) => eprintln!("saphirre-session: the keyboard of the system is unknown: {e:#}"),
    }
}

/// All that programs of the desktop need to know
async fn prepare() -> Result<Environment> {
    let mut all = Environment::now();
    fs::create_dir_all(Places::new(&all).config)?;
    add_keyboard(&mut all).await;
    all.run_scripts().unwrap_or_else(|e| eprintln!("saphirre-session: {e:#}"));
    all.add_desktop();
    let places = Places::new(&all);
    defaults::prepare(&places).unwrap_or_else(|e| eprintln!("saphirre-session: the theme isn't complete: {e:#}"));
    all.add_language().unwrap_or_else(|e| eprintln!("saphirre-session: the language isn't saved: {e:#}"));
    move_scripts(&places).unwrap_or_else(|e| eprintln!("saphirre-session: old scripts stay where they are: {e:#}"));
    Ok(all)
}

/// Years ago, there was a folder for scripts that start with the session. Now they need a file that says so.
fn move_scripts(places: &Places) -> Result<()> {
    let old = places.config.join("autostart-scripts");
    if !old.is_dir() {
        return Ok(());
    }
    let new = places.config.join("old-autostart-scripts");
    for script in fs::read_dir(&old)?.flatten().filter(|s| s.path().is_file()) {
        let name = script.file_name().to_string_lossy().into_owned();
        let is_between = |c: char| name.starts_with(c) && name.ends_with(c);
        if name.starts_with('.') || name.ends_with('~') || name.ends_with(".bak") || is_between('%') || is_between('#') {
            continue;
        }
        let link = fs::read_link(script.path()).ok().map(|to| old.join(to));
        let mut file = Config::at(&format!("{name}.desktop"), places.config.join("autostart"), Vec::new(), false);
        let command = link.clone().unwrap_or_else(|| new.join(&name)).to_string_lossy().into_owned();
        for (key, value) in [("Type", "Application"), ("Name", &*name), ("Exec", &*command), ("Icon", "application-x-executable-script"), ("X-KDE-AutostartScript", "true")] {
            file.set("Desktop Entry", key, &value.to_owned());
        }
        file.save()?;
        if link.is_some() {
            fs::remove_file(script.path())?;
        }
    }
    if fs::read_dir(&old)?.next().is_none() { fs::remove_dir(&old)? } else { fs::rename(&old, &new)? }
    Ok(())
}

/// Gives the variables to everybody who starts programs.
pub async fn tell(bus: &Connection, all: &Environment) -> Result<()> {
    let (for_bus, lines) = all.for_others();
    DBusProxy::new(bus).await?.update_activation_environment(for_bus.into_iter().collect()).await?;
    systemd(bus, "SetEnvironment", &lines).await;
    Ok(())
}

/// The same for a new session. Variables of an earlier one can still be there. Says which there were.
pub async fn give(bus: &Connection, all: &Environment) -> Result<BTreeMap<String, String>> {
    let before = theirs(bus).await;
    let old: Vec<_> = before.keys().filter(|name| is_of_session(name) && !all.0.contains_key(*name)).collect();
    systemd(bus, "UnsetEnvironment", &old).await;
    tell(bus, all).await?;
    Ok(before)
}

/// Asks systemd to start something, and gives what to wait for until it has started.
pub async fn begin<'a>(bus: &'a Connection, unit: &'static str) -> Result<impl Future<Output = Result<()>> + 'a> {
    systemd(bus, "Subscribe", &()).await;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(SYSTEMD[2])?.member("JobRemoved")?.build();
    let mut done = service::listen(bus, rule).await?;
    let job: OwnedObjectPath = service::ask(bus, SYSTEMD, "StartUnit", &(unit, "fail")).await?.body().deserialize()?;
    Ok(async move {
        loop {
            let message = done.next().await.context("no bus")??;
            let (_, which, _, result): (u32, OwnedObjectPath, String, String) = message.body().deserialize()?;
            if which == job {
                return if result == "done" { Ok(()) } else { bail!("{unit} doesn't start: {result}") };
            }
        }
    })
}

/// Starts everything. Fails if the compositor doesn't start.
async fn start(bus: &Connection) -> Result<()> {
    // Whatever has crashed too often in an earlier session has another chance.
    systemd(bus, "ResetFailed", &()).await;
    // It looks for programs that start with the session.
    systemd(bus, "Reload", &()).await;
    let started = begin(bus, DESKTOP).await?;
    let splash = Config::open("ksplashrc");
    if splash.get("KSplash", "Engine", "KSplashQML".to_owned()) == "KSplashQML" {
        // The bus keeps this until the splash screen is there. It counts to six before it ends, and this is one of them.
        service::tell(bus, SPLASH, "setStage", &"startPlasma").await?;
        systemd(bus, "StartUnit", &("plasma-ksplash.service", "fail")).await;
    }
    started.await
}

/// If the compositor can't start, systemd stops everything that needs it.
pub async fn is_over(bus: &Connection, unit: &str) -> bool {
    let state = async {
        let unit: OwnedObjectPath = service::ask(bus, SYSTEMD, "GetUnit", &unit).await?.body().deserialize()?;
        bus::properties(bus, SYSTEMD[0], &unit, "org.freedesktop.systemd1.Unit").await
    };
    state.await.is_ok_and(|all| matches!(&*bus::text(&all, "ActiveState"), "inactive" | "failed"))
}

/// Waits until the compositor and the end of the session have been there, and are both gone.
async fn wait(bus: &Connection, [compositor, end]: &mut [Owners; 2]) -> Result<()> {
    let names = DBusProxy::new(bus).await?;
    let mut has_begun = false;
    loop {
        // The news about the two can come in the wrong order. The bus knows how it is now.
        let mut is_alive = false;
        for name in ALIVE {
            is_alive |= names.name_has_owner(name.try_into()?).await?;
        }
        has_begun |= is_alive;
        if has_begun && !is_alive {
            return Ok(());
        }
        let change = async { future::or(compositor.next(), end.next()).await.context("no bus").map(Some) };
        let late = async {
            if has_begun { future::pending().await } else { Timer::after(START).await };
            Ok(None)
        };
        if change.or(late).await?.is_some() {
            has_begun = true;
        } else if is_over(bus, DESKTOP).await {
            bail!("the compositor doesn't start");
        }
    }
}

/// Somebody may still be writing about a crash.
async fn wait_for_reports(bus: &Connection) -> Result<()> {
    let settings = Config::open("startkderc");
    if !settings.get("WaitForDrKonqi", "Enabled", true) {
        return Ok(());
    }
    let patience = Duration::from_secs(settings.get("WaitForDrKonqi", "Timeout", 900i32).max(0).unsigned_abs().into());
    let (names, start) = (DBusProxy::new(bus).await?, Instant::now());
    loop {
        let open: Vec<_> = names.list_names().await?.iter().map(ToString::to_string).filter(|n| n.starts_with(CRASHES)).collect();
        if open.is_empty() {
            return Ok(());
        }
        if start.elapsed() >= patience {
            for name in open {
                let _ = service::ask(bus, [&name, "/MainApplication", "org.qtproject.Qt.QCoreApplication"], "quit", &()).await;
            }
            return Ok(());
        }
        Timer::after(LOOK).await;
    }
}

/// The desktop from its start to its end. If somebody wants us to `quit`, it ends early.
pub fn run(quit: &Receiver<()>) -> Result<()> {
    service::run(async {
        let bus = service::own_session().await?;
        service::drive(&bus, async {
            let all = prepare().await?;
            let before = give(&bus, &all).await?;
            let mut changes = [service::owners(&bus, &[(0, ALIVE[0])]).await?, service::owners(&bus, &[(0, ALIVE[1])]).await?];
            let asked = async {
                let _ = quit.recv().await;
                Ok(())
            };
            let result = asked.or(async {
                start(&bus).await?;
                wait(&bus, &mut changes).await?;
                wait_for_reports(&bus).await
            }).await;
            // Usually, it's over already.
            systemd(&bus, "StopUnit", &("plasma-workspace.target", "fail")).await;
            // If something is in both lists, it's set.
            let now: Vec<_> = theirs(&bus).await.into_keys().collect();
            let old: Vec<_> = before.iter().map(|(k, v)| format!("{k}={v}")).collect();
            systemd(&bus, "UnsetAndSetEnvironment", &(now, old)).await;
            result
        }).await
    })
}
