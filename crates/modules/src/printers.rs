// SPDX-FileCopyrightText: 2010-2018 Daniel Nicoletti <dantti12@gmail.com>
// SPDX-FileCopyrightText: 2023-2026 Mike Noe <noeerover@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! Says so when a printer doesn't print, or is running out of ink.
use crate::ipp::{self, ENUM, Groups, INTEGER, KEYWORD, NAME, PRINTER, Request, SUBSCRIPTION, URI, Value, What};
use anyhow::{Context, Result};
use async_io::Timer;
use enumflags2::BitFlags;
use futures_lite::{StreamExt, future};
use saphirre_kde::notify::{self, Answer, Event, Words};
use saphirre_kde::service::{self, Offer};
use saphirre_kde::text::{Texts, fill};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use zbus::message::Type;
use zbus::{Connection, MatchRule, interface};

/// Until then, the printing system tells us what happens. A bit earlier, we say that we still want to know.
const LEASE: i32 = 3600;
const EARLY: i32 = 100;
/// Before the printing system is asked again. It may not have started yet.
const SHORT: Duration = Duration::from_secs(5);
const LONG: Duration = Duration::from_mins(5);
const STOPPED: i32 = 5;

fn texts() -> Texts { Texts::load("print-manager") }

/// What is in the reply about the first printer
struct Printer(Groups);

impl Printer {
    fn values(&self, key: &str) -> &[Value] { self.0.iter().find(|(g, _)| *g == PRINTER).and_then(|(_, all)| all.get(key)).map_or(&[], |v| v) }

    fn numbers(&self, key: &str) -> Vec<i32> { self.values(key).iter().filter_map(|v| if let Value::Number(n) = v { Some(*n) } else { None }).collect() }

    fn texts(&self, key: &str) -> Vec<String> { self.values(key).iter().filter_map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).collect() }

    fn text(&self, key: &str) -> String { self.texts(key).into_iter().next().unwrap_or_default() }

    /// What is almost empty, or for waste, almost full
    fn levels(&self, texts: &Texts) -> Vec<String> {
        const FEW: i32 = 3;
        const ALL: i32 = 100;
        let [now, low, high] = ["marker-levels", "marker-low-levels", "marker-high-levels"].map(|k| self.numbers(k));
        let [kinds, names] = ["marker-types", "marker-names"].map(|k| self.texts(k));
        if [low.len(), high.len(), kinds.len(), names.len()].iter().any(|l| *l != now.len()) {
            return Vec::new();
        }
        (0..now.len()).filter_map(|i| {
            let level = now[i];
            // Many printers say something else than they mean. Most things in them are used up.
            let (low, high) = match (low[i], high[i]) {
                (0, ALL) => (FEW, ALL),
                (low, high) if low > 0 && high < ALL => (low, ALL),
                other => other,
            };
            let (context, text) = match () {
                () if level < 0 => return None,
                () if low == 0 && high < ALL && level >= high => ("@info:usagetip The name, type, and percentage full of the waste receptacle", "%1 (%2) is almost full (%3%)"),
                () if low > 0 && high == ALL && level == 0 => ("@info:usagetip The name and type of the ink cartridge", "%1 (%2) appears to be empty."),
                () if low > 0 && high == ALL && level <= low => ("@info:usagetip The name and type of the ink cartridge and percent ink remaining", "%1 (%2) appears to be low (%3% remaining)."),
                () => return None,
            };
            Some(fill(&texts.get(context, text), &[&names[i], &kinds[i], &level.to_string()]))
        }).collect()
    }
}

/// Why it doesn't print now
fn trouble(texts: &Texts, state: i32, details: &str, message: &str) -> Option<String> {
    if state == STOPPED {
        return Some(texts.get("@info:status", "The printer is paused or stopped."));
    }
    let has = |text: &str, words: &[&str]| words.iter().any(|w| text.to_lowercase().contains(w));
    (has(message, &["unable to locate", "unavailable"]) || has(details, &["offline", "paused", "stopped", "shutdown"])).then(|| message.to_owned()).filter(|m| !m.is_empty())
}

/// Opens the settings for printers.
fn settings(what: &str, token: Option<String>) {
    if let Err(e) = crate::start("systemsettings", &["kcm_printer_manager", "--args", what], token) {
        eprintln!("{e:#}");
    }
}

fn configure(printer: &str, token: Option<String>) { settings(&format!("--configure-printer {printer}"), token); }

/// With system-config-printer, printers are ready as soon as they are plugged in. It wants somebody to say so.
struct Fresh(Connection);

const TEST_PAGE: &str = "/usr/share/cups/data/testprint";
/// There is no better driver, or none at all.
const NO_REAL_DRIVER: i32 = 2;

#[interface(name = "com.redhat.NewPrinterNotification")]
impl Fresh {
    #[zbus(name = "GetReady")]
    fn get_ready(&self) {}

    #[zbus(name = "NewPrinter")]
    fn new_printer(&self, status: i32, name: String, maker: String, model: String, description: String, _commands: String) {
        let bus = self.0.clone();
        crate::begin(&self.0, "the message about a new printer", async move {
            // We are more exact than the message about something new on USB.
            let _ = service::tell(&bus, ["org.kde.kded6", "/modules/devicenotifications", "org.kde.plasma.devicenotifications"], "dismissUsbDeviceAdded", &()).await;
            if name.contains('/') { say_no_driver(&bus, &maker, &model, &description).await } else { say_new(&bus, status, &name).await }
        });
    }
}

async fn say_no_driver(bus: &Connection, maker: &str, model: &str, description: &str) -> Result<()> {
    let texts = texts();
    let text = match () {
        () if !maker.is_empty() && !model.is_empty() => fill(&texts.get("", "Printer driver not found for %1 %2"), &[maker, model]),
        () if !description.is_empty() => fill(&texts.get("", "Printer driver not found for %1"), &[description]),
        () => texts.get("", "Printer driver not found for this printer"),
    };
    let words = Words { title: texts.get("", "Printer queue was not created"), text, buttons: vec![texts.get("", "Add Printer…")], ..Words::default() };
    if let Answer::Button(_, token) = notify::ask(bus, &Event::new("printmanager", "NewPrinterNotification"), words).await? {
        settings("--add-printer", token);
    }
    Ok(())
}

async fn say_new(bus: &Connection, status: i32, name: &str) -> Result<()> {
    const CONFIG: service::Place = ["org.fedoraproject.Config.Printing", "/org/fedoraproject/Config/Printing", "org.fedoraproject.Config.Printing"];
    let texts = texts();
    let say = |text: &str| texts.get("", text);
    let title = say(if status < NO_REAL_DRIVER { "The New Printer was added" } else { "The New Printer might have a driver problem" });
    let file = ipp::description(name).await.ok();
    let path = file.as_ref().map(|f| f.path().to_string_lossy()).unwrap_or_default();
    let missing: Vec<String> = service::ask(bus, CONFIG, "MissingExecutables", &(&*path)).await.context("nobody knows what the printer needs")?.body().deserialize()?;
    drop(file);
    let (test, configure_it) = (say("Print test page"), say("Configure"));
    let (text, buttons) = if !missing.is_empty() {
        (missing.join(" "), Vec::new())
    } else if status == 0 {
        (fill(&say("'%1' is ready for printing."), &[name]), vec![test, configure_it])
    } else {
        let mut request = Request::new(What::PrinterAttributes, Some(name));
        request.text(KEYWORD, "requested-attributes", &["printer-make-and-model"]);
        let driver = ipp::ask(request).await.map(|r| Printer(r).text("printer-make-and-model")).unwrap_or_default();
        if driver.is_empty() {
            (fill(&say("'%1' has been added, please check its driver"), &[name]), vec![configure_it])
        } else {
            (fill(&say("'%1' has been added, using the '%2' driver"), &[name, &driver]), vec![test, say("Check driver")])
        }
    };
    let buttons_there = buttons.len();
    let words = Words { title, text, buttons, ..Words::default() };
    match notify::ask(bus, &Event::new("printmanager", "NewPrinterNotification"), words).await? {
        Answer::Button(n, _) if buttons_there == 2 && n == 1 => {
            let mut request = Request::new(What::Print, Some(name));
            request.text(NAME, "job-name", &[&say("Test Page")]);
            ipp::print(request, TEST_PAGE.into()).await.context("no test page")?;
        }
        Answer::Button(_, token) => configure(name, token),
        _ => {}
    }
    Ok(())
}

#[derive(Clone)]
struct Watcher {
    bus: Connection,
    /// Printers with a message about ink on the screen
    open: Arc<Mutex<BTreeSet<String>>>,
}

impl Watcher {
    async fn say_trouble(&self, printer: &str, title: String, state: i32, reason: &str) -> Result<()> {
        let texts = texts();
        let text = fill(&texts.get("@info:status %1 is the reason message for the status", "%1\nThe print job will complete when the printer becomes available."), &[reason]);
        let resume = texts.get("@action:button Prompt to resume printer", "Resume Printer");
        let words = Words { title, text, buttons: Vec::from_iter((state == STOPPED).then_some(resume)), ..Words::default() };
        if let Answer::Button(..) = notify::ask(&self.bus, &Event::new("printmanager", "StatusWarning"), words).await? {
            // Without the right to do that, the settings can still ask for a password.
            if let Err(e) = ipp::ask(Request::new(What::ResumePrinter, Some(printer))).await {
                configure(printer, None);
                return Err(e.context("the printer doesn't go on"));
            }
        }
        Ok(())
    }

    async fn say_levels(&self, printer: &str, title: String, all: Vec<String>) -> Result<()> {
        let click = texts().get("@action:button check printer ink levels", "Check Levels…");
        let words = Words { title, text: all.join("\n"), click: Some(click), stays: true, ..Words::default() };
        if let Answer::Click(token) = notify::ask(&self.bus, &Event::new("printmanager", "MarkerLevel"), words).await? {
            configure(printer, token);
        }
        Ok(())
    }

    async fn created(&self, printer: &str, message: &str) -> Result<()> {
        let mut request = Request::new(What::PrinterAttributes, Some(printer));
        request.number(ENUM, "printer-type", 0).text(KEYWORD, "requested-attributes", &[
            "marker-names", "marker-levels", "marker-high-levels", "marker-low-levels", "marker-types", "printer-name", "printer-state", "printer-state-message", "printer-info", "printer-type",
        ]);
        // Some are only there for one job, and may be gone.
        let Ok(about) = ipp::ask(request).await.map(Printer) else { return Ok(()) };
        let (texts, title, state) = (texts(), about.text("printer-info"), about.numbers("printer-state").first().copied().unwrap_or(0));
        if let Some(reason) = trouble(&texts, state, &about.text("printer-state-message"), message) {
            let (me, printer, title) = (self.clone(), printer.to_owned(), title.clone());
            crate::begin(&self.bus, "the message about a printer", async move { me.say_trouble(&printer, title, state, &reason).await });
        }
        let levels = about.levels(&texts);
        let open = || self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if !levels.is_empty() && open().insert(printer.into()) {
            let done = self.say_levels(printer, title, levels).await;
            open().remove(printer);
            done?;
        }
        Ok(())
    }
}

/// Says that we want to hear about jobs. Gives the number of that wish, and for how many seconds it's good.
async fn subscribe(old: Option<i32>) -> Result<(i32, i32)> {
    let granted = |groups: &Groups| groups.iter().find_map(|(_, all)| if let Value::Number(n) = all.get("notify-lease-duration")?.first()? { Some(*n) } else { None }).filter(|n| *n > 0).unwrap_or(LEASE);
    if let Some(id) = old {
        let mut request = Request::new(What::Renew, None);
        request.number(INTEGER, "notify-subscription-id", id).group(SUBSCRIPTION).number(INTEGER, "notify-lease-duration", LEASE);
        if let Ok(groups) = ipp::ask(request).await {
            return Ok((id, granted(&groups)));
        }
    }
    let mut request = Request::new(What::Subscribe, None);
    request.group(SUBSCRIPTION).number(INTEGER, "notify-lease-duration", LEASE).text(KEYWORD, "notify-events", &["job-created", "job-progress", "job-completed"]).text(URI, "notify-recipient-uri", &["dbus://"]);
    let groups = ipp::ask(request).await?;
    let id = groups.iter().find_map(|(_, all)| all.get("notify-subscription-id")?.first().cloned());
    if let Some(Value::Number(id)) = id { Ok((id, granted(&groups))) } else { anyhow::bail!("a wish without a number") }
}

/// Tells the printing system at the end that nobody listens any more.
struct Wish(Option<i32>);

impl Drop for Wish {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            let mut request = Request::new(What::Cancel, None);
            request.number(INTEGER, "notify-subscription-id", id);
            blocking::unblock(move || async_io::block_on(ipp::ask(request))).detach();
        }
    }
}

/// What a message about a job says: text, the printer's address, name, state, details, whether it takes jobs, and about the
/// job: number, state, details, name, pages
type Job = (String, String, String, u32, String, bool, u32, u32, String, String, u32);

async fn listen(bus: &Connection, system: &Connection) -> Result<()> {
    let rule = MatchRule::builder().msg_type(Type::Signal).path("/org/cups/cupsd/Notifier")?.interface("org.cups.cupsd.Notifier")?.build();
    let mut news = service::listen(system, rule).await?;
    let (watcher, mut told) = (Watcher { bus: bus.clone(), open: Arc::default() }, BTreeSet::new());
    // While the computer sleeps, only the printing system's clock goes on.
    let rule = MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.login1")?.interface("org.freedesktop.login1.Manager")?.member("PrepareForSleep")?.build();
    let mut wakes = service::listen(system, rule).await?.filter(|m| m.as_ref().is_ok_and(|m| m.body().deserialize().is_ok_and(|sleeps: bool| !sleeps)));
    let wish = async {
        let (mut wish, mut wait) = (Wish(None), SHORT);
        loop {
            let mut good = None;
            if ipp::is_there() {
                match subscribe(wish.0).await {
                    Ok((id, time)) => (wish.0, good) = (Some(id), Some(Duration::from_secs((time - EARLY).max(time / 2).max(1) as u64))),
                    Err(e) if wait == SHORT => eprintln!("nobody says what the printers do: {e:#}"),
                    Err(_) => {}
                }
            }
            let now = good.unwrap_or(wait);
            wait = if good.is_some() { SHORT } else { (wait * 2).min(LONG) };
            future::or(async { _ = Timer::after(now).await }, async { _ = wakes.next().await }).await;
        }
    };
    let jobs = async {
        while let Some(message) = news.next().await {
            let message = message?;
            let header = message.header();
            let Some(what) = header.member() else { continue };
            let Ok((text, _, printer, state, details, _, id, ..)) = message.body().deserialize::<Job>() else { continue };
            let me = watcher.clone();
            match what.as_str() {
                "JobCreated" => crate::begin(bus, "looking at a printer", async move { me.created(&printer, &text).await }),
                "JobCompleted" => _ = told.remove(&id),
                "JobProgress" if !told.contains(&id) => {
                    let state = state.try_into().unwrap_or(0);
                    if let Some(reason) = trouble(&texts(), state, &details, &text) {
                        told.insert(id);
                        crate::begin(bus, "the message about a printer", async move { me.say_trouble(&printer, printer.clone(), state, &reason).await });
                    }
                }
                _ => {}
            }
        }
        anyhow::bail!("the bus is gone")
    };
    future::or(jobs, wish).await
}

pub async fn run(bus: Connection) -> Result<()> {
    let system = service::system().await?;
    service::drive(&system, async {
        let _fresh = Offer::new(&system, "/com/redhat/NewPrinterNotification", Fresh(bus.clone())).await?;
        // Somebody else on this computer may have the name, and then we get it afterwards. Without system-config-printer,
        // nobody may have it.
        let _ = system.request_name_with_flags("com.redhat.NewPrinterNotification", BitFlags::empty()).await;
        listen(&bus, &system).await
    }).await
}
