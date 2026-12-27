// SPDX-FileCopyrightText: 2011 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2011 Kevin Ottens <ervin@kde.org>
// SPDX-FileCopyrightText: 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2019 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What others can ask for over the bus, and what we have to know from others. There is only one of us in each session.
use crate::talk::{Link, Settings, qobject::Talk};
use crate::words::{Wish, Words};
use anyhow::{Context, Result, bail};
use async_channel::Sender;
use async_io::Timer;
use cxx_qt::CxxQtThread;
use futures_lite::{StreamExt, future, stream};
use saphirre_kde::service::{self, Place};
use std::cell::Cell;
use std::collections::HashMap;
use std::env;
use std::time::Duration;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Type;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, interface};

const NAME: &str = "org.kde.krunner";
const SERVICE: Place = [NAME, "/org/kde/krunner", "org.kde.KDBusService"];
const PROGRAM: Place = [NAME, "/MainApplication", "org.qtproject.Qt.QCoreApplication"];
const KWIN: Place = ["org.kde.KWin", "/KWin", "org.kde.KWin"];
const ACTIVITIES: Place = ["org.kde.ActivityManager", "/ActivityManager/Activities", "org.kde.ActivityManager.Activities"];
/// Other programs say here that they have changed settings.
const NOTIFY: &str = "org.kde.kconfig.notify";
/// How long the one before us may take to end.
const END: Duration = Duration::from_secs(8);
/// The compositor answers at once, or not at all.
const SCREEN: Duration = Duration::from_secs(1);

type Options = HashMap<String, OwnedValue>;

pub struct Ask {
    pub wish: Wish,
    /// Without one, the compositor may think that we only want to bother somebody.
    pub token: Option<String>,
    /// Closes once it's done.
    pub done: Option<Sender<()>>,
}

impl From<Wish> for Ask {
    fn from(wish: Wish) -> Self { Self { wish, token: None, done: None } }
}

/// Text, or bytes from Qt
fn token(options: &Options) -> Option<String> {
    let text = match &**options.get("activation-token")? {
        Value::Str(s) => s.to_string(),
        other => String::from_utf8(other.try_clone().ok()?.try_into().ok()?).ok()?,
    };
    Some(text).filter(|t| !t.is_empty())
}

#[derive(Clone)]
struct Asks(Sender<Ask>);

impl Asks {
    /// They come one after the other. Whoever has asked hears when it's done.
    async fn ask(&self, wish: Wish, options: &Options) {
        let (done, is_done) = async_channel::bounded(1);
        let _ = self.0.try_send(Ask { wish, token: token(options), done: Some(done) });
        let _ = is_done.recv().await;
    }

    async fn plainly(&self, wish: Wish) { self.ask(wish, &Options::new()).await; }
}

struct App(Asks);

#[interface(name = "org.kde.krunner.App")]
impl App {
    #[zbus(name = "display")]
    async fn display(&self) { self.0.plainly(Wish::Show).await }

    #[zbus(name = "toggleDisplay")]
    async fn toggle(&self) { self.0.plainly(Wish::Toggle).await }

    #[zbus(name = "displaySingleRunner")]
    async fn single(&self, runner: String) { self.0.plainly(Wish::Search { runner, term: String::new() }).await }

    #[zbus(name = "displayWithClipboardContents")]
    async fn selection(&self) { self.0.plainly(Wish::Selection).await }

    #[zbus(name = "query")]
    async fn query(&self, term: String) { self.0.plainly(Wish::Search { runner: String::new(), term }).await }

    #[zbus(name = "querySingleRunner")]
    async fn query_single(&self, runner: String, term: String) { self.0.plainly(Wish::Search { runner, term }).await }
}

struct Application(Asks);

#[interface(name = "org.freedesktop.Application")]
impl Application {
    async fn activate(&self, platform_data: Options) { self.0.ask(Wish::Toggle, &platform_data).await }

    fn open(&self, _uris: Vec<String>, _platform_data: Options) {}

    async fn activate_action(&self, action_name: String, parameter: Vec<OwnedValue>, platform_data: Options) {
        let wish = match &*action_name {
            "RunClipboard" => Wish::Selection,
            "Query" => {
                let term = match &*parameter { [one] => one.downcast_ref::<&str>().unwrap_or_default(), _ => "" };
                Wish::Search { runner: String::new(), term: term.into() }
            }
            _ => return,
        };
        self.0.ask(wish, &platform_data).await;
    }
}

struct Service(Asks);

#[interface(name = "org.kde.KDBusService")]
impl Service {
    /// Somebody has started the program again.
    async fn command_line(&self, arguments: Vec<String>, _working_dir: String, platform_data: Options) -> i32 {
        self.0.ask(Words::read(arguments.get(1..).unwrap_or_default()).wish(), &platform_data).await;
        0
    }
}

/// Every program with Qt has this.
struct Program(Asks);

#[interface(name = "org.qtproject.Qt.QCoreApplication")]
impl Program {
    #[zbus(property, name = "applicationName")]
    fn name(&self) -> &str { "krunner" }

    /// Whoever asks for this gets an answer before we are gone.
    #[zbus(name = "quit")]
    fn quit(&self) { let _ = self.0.0.try_send(Wish::Quit.into()); }
}

/// Makes us the one that answers. If there is one already, it gets what we were asked for, and this is how we end.
pub async fn claim(bus: &Connection, command: &[String], words: &Words, asks: Sender<Ask>) -> Result<Option<u8>> {
    let (objects, asks) = (bus.object_server(), Asks(asks));
    objects.at("/App", App(asks.clone())).await?;
    objects.at(SERVICE[1], Application(asks.clone())).await?;
    objects.at(SERVICE[1], Service(asks.clone())).await?;
    objects.at(PROGRAM[1], Program(asks)).await?;
    let mut owners = service::owners(bus, &[(0, NAME)]).await?;
    // If somebody has the name, it's ours as soon as they are gone. The two together mean that nothing is switched on.
    let flags = RequestNameFlags::DoNotQueue & RequestNameFlags::AllowReplacement;
    if bus.request_name_with_flags(NAME, flags).await? == RequestNameReply::PrimaryOwner {
        return Ok(None);
    }
    // Whoever has the name now gets the message, by their own address. The name could be ours a moment later,
    // and then we would ask ourselves and wait for our own window.
    let names = zbus::fdo::DBusProxy::new(bus).await?;
    let owner = names.get_name_owner(NAME.try_into()?).await.ok().map(|o| o.to_string());
    if owner.is_some() && owner.as_deref() == bus.unique_name().map(|o| o.as_str()) {
        return Ok(None);
    }
    let Some(owner) = owner else {
        // Gone in this moment: the name is on its way to us.
        return if wait(bus, &mut owners).await { Ok(None) } else { bail!("another krunner is running and doesn't answer") };
    };
    let (service, program): (Place, Place) = ([&owner, SERVICE[1], SERVICE[2]], [&owner, PROGRAM[1], PROGRAM[2]]);
    if words.replaces {
        service::tell(bus, program, "quit", &()).await?;
    } else {
        let folder = env::current_dir().unwrap_or_default().to_string_lossy().into_owned();
        let options: HashMap<_, _> = env::var("XDG_ACTIVATION_TOKEN").ok().map(|t| ("activation-token", Value::from(t))).into_iter().collect();
        if let Ok(reply) = service::ask(bus, service, "CommandLine", &(command, folder, options)).await {
            return Ok(Some(u8::try_from(reply.body().deserialize::<i32>()?).unwrap_or(1)));
        }
    }
    if !wait(bus, &mut owners).await {
        bail!("another krunner is running and doesn't answer");
    }
    Ok(None)
}

/// Until the name is ours, or too long.
async fn wait(bus: &Connection, owners: &mut service::Owners) -> bool {
    let ours = async {
        while let Some(change) = owners.next().await {
            if change.args().is_ok_and(|a| a.new_owner().as_ref().map(|o| o.as_str()) == bus.unique_name().map(|o| o.as_str())) {
                return true;
            }
        }
        false
    };
    let late = async {
        Timer::after(END).await;
        false
    };
    future::or(ours, late).await
}

/// Where somebody is working. At the upper edge, the compositor decides that by itself.
async fn screen(bus: &Connection) -> String {
    let ask = async { service::ask(bus, KWIN, "activeOutputName", &()).await.ok()?.body().deserialize().ok() };
    let late = async {
        Timer::after(SCREEN).await;
        None
    };
    future::or(ask, late).await.unwrap_or_default()
}

/// Says which activity this is, now and whenever that changes.
async fn follow(bus: &Connection, ui: &CxxQtThread<Talk>) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(ACTIVITIES[0])?.interface(ACTIVITIES[2])?.member("CurrentActivityChanged")?.build();
    let changes = service::listen(bus, rule).await?.map(|_| ());
    // Only when it comes: asking after it has gone would start it again each time.
    let starts = service::owners(bus, &[(0, ACTIVITIES[0])]).await?.filter(|c| c.args().is_ok_and(|a| a.new_owner().is_some())).map(|_| ());
    let mut news = stream::or(changes, starts);
    loop {
        // The bus starts the service if it has to.
        match service::ask(bus, ACTIVITIES, "CurrentActivity", &()).await {
            Ok(reply) => {
                let activity: String = reply.body().deserialize()?;
                let _ = ui.queue(move |talk| talk.set_activity(activity.into()));
            }
            Err(e) => eprintln!("nobody knows the activity: {e}"),
        }
        news.next().await.context("the bus is gone")?;
    }
}

/// Tells the window what it has to do and to know, until the bus is gone.
pub async fn serve(Link { bus, asks }: &Link, ui: &CxxQtThread<Talk>) -> Result<()> {
    let floating = Cell::new(Settings::read().floating);
    let settings = async {
        let on = |path| anyhow::Ok(MatchRule::builder().msg_type(Type::Signal).path(path)?.interface(NOTIFY)?.member("ConfigChanged")?.build());
        let mut news = stream::or(service::listen(bus, on("/krunnerrc")?).await?, service::listen(bus, on("/kdeglobals")?).await?);
        loop {
            let settings = Settings::read();
            floating.set(settings.floating);
            let _ = ui.queue(move |talk| talk.learn(&settings));
            news.next().await.context("the bus is gone")??;
        }
    };
    let wishes = async {
        loop {
            let ask = asks.recv().await?;
            let screen = if floating.get() && !matches!(ask.wish, Wish::Hide | Wish::Quit) { screen(bus).await } else { String::new() };
            let _ = ui.queue(move |talk| talk.fulfil(ask, &screen));
        }
    };
    let activity = async {
        if let Err(e) = follow(bus, ui).await {
            eprintln!("{e:#}");
        }
        future::pending().await
    };
    future::or(settings, future::or(wishes, activity)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        let options = |value: Value| Options::from([("activation-token".to_owned(), value.try_into().unwrap())]);
        assert_eq!(token(&options("abc".into())).as_deref(), Some("abc"));
        assert_eq!(token(&options(b"abc".to_vec().into())).as_deref(), Some("abc"));
        for nothing in [options("".into()), options(7.into()), options(vec![255u8].into()), Options::new()] {
            assert_eq!(token(&nothing), None);
        }
    }
}
