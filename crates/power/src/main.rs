// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2015 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2023-2024 Jakob Petsovits <jpetso@petsovits.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Saves power in place of KDE's `PowerDevil`: screens, sleep, battery warnings, lid and power button. `mind` decides,
//! `senses` listens, and the main loop here does what the mind says, one thing after the other.
mod battery;
mod bus;
mod compositor;
mod ddc;
mod edid;
mod holds;
mod mind;
mod say;
mod screens;
mod senses;
mod settings;
mod steps;
mod world;

use anyhow::{Context, Result, bail, ensure};
use async_channel::{Receiver, Sender};
use async_io::Timer;
use bus::{ACTIONS, FREEDESKTOP, Facts, Handle, INHIBIT, Order, POLICY, POWER, SCREENS};
use compositor::{Compositor, Event, Lamp, Screen, Turn};
use futures_lite::future;
use holds::What;
use mind::{Do, Mind, Why};
use saphirre_kde::config::Config;
use saphirre_kde::qt::{Map, Value as Simple};
use saphirre_kde::service;
use saphirre_kde::text::Texts;
use say::Say;
use senses::follow;
use settings::{Computer, Deed, Global, Profile, Source};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use steps::{Light, Press};
use world::{Bell, Wakeups, complain};
use zbus::Connection;
use zbus::names::InterfaceName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Value;

/// KDE's name for the only lamp there is
const LAMP: &str = "display";

/// Name, brightness and dimming of screens
type Aims = Vec<(String, u32, u32)>;

struct Main {
    handle: Handle,
    session: Connection,
    system: Connection,
    compositor: Compositor,
    computer: Computer,
    orders: Sender<Order>,
    say: Sender<Say>,
    lamp: Sender<i32>,
    monitors: mpsc::Sender<ddc::Wish>,
    commands: mpsc::Sender<String>,
    /// The computer's own, and those over a cable
    lamps: [Vec<Lamp>; 2],
    /// The screens next to the computer: the socket, who made them, and what they're called
    outside: Vec<[String; 3]>,
    /// The screens were off.
    dark: bool,
    keys: Sender<senses::Wanted>,
    bell: Bell,
    /// What the compositor is doing to the screens, or has not done
    tried: Aims,
    under_way: bool,
    /// Programs that someone watches
    owners: BTreeSet<String>,
    before_sleep: Wakeups,
    activity: String,
    built_in: String,
    next_number: u32,
    started: bool,
    /// Somebody shows messages.
    can_tell: bool,
    /// The light under the keys as others know it, and the brightest
    keyboard: Option<(i32, i32)>,
    /// What the computer can do, as others know it
    supported: BTreeSet<&'static str>,
}

enum Next {
    Order(Order),
    Compositor(Vec<Event>),
    Time,
    Bell,
}

fn read_settings(computer: Computer) -> (Global, BTreeMap<Source, Profile>) {
    let config = Config::open(settings::FILE);
    let profiles = [Source::Cord, Source::Battery, Source::LowBattery].map(|s| (s, Profile::read(&config, s, computer)));
    (Global::read(&config, computer), profiles.into())
}

/// Several of an object's properties in one signal
async fn changed(emitter: &SignalEmitter<'_>, interface: &'static str, new: HashMap<&str, Value<'_>>, others: &[&str]) -> zbus::Result<()> {
    zbus::fdo::Properties::properties_changed(emitter, InterfaceName::try_from(interface)?, new, Cow::Borrowed(others)).await
}

impl Main {
    fn at<'a>(&self, path: &'a str) -> Result<SignalEmitter<'a>> { Ok(SignalEmitter::new(&self.session, path)?) }

    fn think(&self, change: impl FnOnce(&mut Mind, Instant) -> Vec<Do>) -> Vec<Do> { change(&mut self.handle.mind(), Instant::now()) }

    fn display(&self, id: &str) -> Option<(String, String)> {
        let name = format!("display{}", self.handle.facts().numbers.get(id)?);
        Some((format!("{SCREENS}/{name}"), name))
    }

    async fn perform(&mut self, all: Vec<Do>) -> Result<()> {
        for what in all {
            match what {
                Do::Holds(news) => self.held(news).await?,
                Do::Screens(news) => self.screen(news).await?,
                Do::Profile(source) => bus::Power::profile_changed(&self.at(POWER)?, source.name()).await?,
                Do::Turn(turn) => self.compositor.turn(turn),
                Do::Keyboard(value) => _ = complain("Can't adjust the keyboard's light", service::tell(&self.system, world::KEYBOARD, "SetBrightness", &value).await),
                Do::Performance(profile) => {
                    self.handle.facts().performance.configured.clone_from(&profile);
                    bus::Profiles::configured_profile_changed(&self.at(&format!("{ACTIONS}/PowerProfile"))?, &profile).await?;
                }
                Do::SetPerformance(profile) => {
                    let system = self.system.clone();
                    follow(&self.session, "Can't change the performance profile", async move { Ok(world::set_performance(&system, &profile).await?) });
                }
                Do::Run(command) => _ = self.commands.send(command),
                Do::Sleep(sleep, why) => {
                    let [both, later] = { let facts = self.handle.facts(); [facts.sleeps_both, facts.sleeps_later] };
                    self.sleep(world::way(sleep, both, later), why);
                }
                Do::Hibernate(why) => self.sleep("Hibernate", why),
                Do::ShutDown => world::shut_down(&self.session).await,
                Do::AskToLeave => {
                    // Behind the lock, nobody sees the question.
                    if !self.handle.mind().holds.locked() {
                        world::ask_to_leave(&self.session).await;
                    }
                }
                Do::Lock => world::lock(&self.session).await,
                Do::LidMatters(matters) => bus::Buttons::triggers_lid_action_changed(&self.at(&format!("{ACTIONS}/HandleButtonEvents"))?, matters).await?,
                Do::Lid(closed) => bus::Power::lid_closed_changed(&self.at(POWER)?, closed).await?,
                Do::Warn(step) => _ = self.say.try_send(Say::Step(step)),
                Do::Tell(notice) => _ = self.say.try_send(Say::Notice(notice)),
            }
        }
        Ok(())
    }

    /// Everything else goes on while logind thinks about it.
    fn sleep(&self, method: &'static str, why: Why) {
        let (session, system, handle) = (self.session.clone(), self.system.clone(), self.handle.clone());
        follow(&self.session, "The computer doesn't sleep", async move {
            world::count_wakeups(&system).await;
            // That can take a few seconds.
            if !handle.mind().still(why) {
                return Ok(());
            }
            bus::Suspend::about_to_suspend(&SignalEmitter::new(&session, format!("{ACTIONS}/SuspendSession"))?).await?;
            world::sleep(&session, &system, method).await
        });
    }

    async fn held(&mut self, news: holds::News) -> Result<()> {
        let policy = self.at(POLICY)?;
        match news {
            holds::News::Now(what) => {
                for path in [FREEDESKTOP, INHIBIT] {
                    bus::Inhibit::has_inhibit_changed(&self.at(path)?, what.has(What::SLEEP)).await?;
                }
            }
            holds::News::Lists { active } => {
                let names = ["RequestedInhibitions", "ActiveInhibitions"];
                changed(&policy, "org.kde.Solid.PowerManagement.PolicyAgent", HashMap::new(), &names[..if active { 2 } else { 1 }]).await?;
            }
            holds::News::Added { who, why } => bus::Policy::inhibitions_changed(&policy, vec![vec![who, why]], Vec::new()).await?,
            holds::News::Removed { who } => bus::Policy::inhibitions_changed(&policy, Vec::new(), vec![who]).await?,
        }
        Ok(())
    }

    async fn screen(&mut self, news: screens::News) -> Result<()> {
        let screens = self.at(SCREENS)?;
        match news {
            screens::News::Added(id) => {
                self.handle.facts().numbers.insert(id.clone(), self.next_number);
                self.next_number += 1;
                let Some((path, name)) = self.display(&id) else { return Ok(()) };
                self.session.object_server().at(path, bus::Display { handle: self.handle.clone(), id }).await?;
                if self.started {
                    bus::All::display_added(&screens, &name).await?;
                }
            }
            screens::News::Removed(id) => {
                let Some((path, name)) = self.display(&id) else { return Ok(()) };
                self.handle.facts().numbers.remove(&id);
                self.session.object_server().remove::<bus::Display, _>(path).await?;
                bus::All::display_removed(&screens, &name).await?;
            }
            screens::News::List => {
                if self.started {
                    changed(&screens, "org.kde.ScreenBrightness", HashMap::new(), &["DisplaysDBusNames"]).await?;
                }
            }
            screens::News::Changed { id, light, by: (client, context), show } => {
                let Some((path, name)) = self.display(&id) else { return Ok(()) };
                changed(&self.at(&path)?, "org.kde.ScreenBrightness.Display", HashMap::from([("Brightness", light.now.into())]), &[]).await?;
                bus::All::brightness_changed(&screens, &name, light.now, &client, &context).await?;
                if self.handle.first().is_some_and(|(first, _)| first == id) {
                    bus::Brightness::brightness_changed(&self.at(&format!("{ACTIONS}/BrightnessControl"))?, light.now).await?;
                }
                if show {
                    self.show(&id, light).await;
                }
            }
            screens::News::Show { id, light } => self.show(&id, light).await,
        }
        Ok(())
    }

    async fn show(&self, id: &str, light: Light) {
        let found = self.handle.mind().screens.all().iter().enumerate().find(|(_, d)| d.id == id).map(|(i, d)| (i, d.label.clone()));
        if let Some((index, label)) = found {
            world::show_screen(&self.session, light, id, &label, index).await;
        }
    }

    /// Tell others if the computer can do something new, or can't do something any more.
    async fn offer(&mut self) -> Result<()> {
        let now = self.handle.supported();
        if now == self.supported {
            return Ok(());
        }
        for action in now.symmetric_difference(&self.supported) {
            bus::change(&self.session, &self.handle, action, now.contains(action)).await?;
        }
        self.supported = now;
        self.want_keys();
        if self.started {
            bus::Power::supported_actions_changed(&self.at(POWER)?).await?;
        }
        Ok(())
    }

    fn want_keys(&self) { _ = self.keys.try_send(senses::Wanted { tablet: self.computer.tablet, actions: self.supported.clone() }); }

    /// Before waiting for the next thing: is everything as the mind wants it?
    fn settle(&mut self) -> Result<()> {
        let mut mind = self.handle.mind();
        let (times, again) = mind.waits();
        if again {
            self.compositor.watch([]);
        }
        self.compositor.watch(times);
        if mind.wants_back() {
            self.compositor.await_back();
        }
        if !self.under_way {
            let wrong = mind.screens.wrong(&self.compositor.screens());
            // What the compositor didn't do the first time, it doesn't do the second time either.
            if wrong.is_empty() {
                self.tried.clear();
            } else if wrong != self.tried {
                self.under_way = self.compositor.adjust(&wrong);
                self.tried = wrong;
            }
        }
        self.compositor.flush()
    }

    async fn see(&mut self) -> Result<()> {
        let all = {
            let screens = self.compositor.screens();
            let words = |s: &Screen| [s.name.clone(), s.maker.clone().unwrap_or_default(), s.model.clone().unwrap_or_default()];
            let outside: Vec<_> = screens.iter().filter(|s| s.enabled && s.external()).map(|s| words(s)).collect();
            if outside != self.outside {
                self.outside = outside;
                _ = self.monitors.send(ddc::Wish::Look(self.outside.len()));
            }
            self.handle.mind().see(&screens, &self.built_in, self.under_way, Instant::now())
        };
        self.perform(all).await
    }

    /// Screens forget to answer while they're off.
    fn look_again(&mut self) {
        if !self.outside.is_empty() {
            _ = self.monitors.send(ddc::Wish::Look(self.outside.len()));
        }
    }

    fn set_lamps(&mut self) { self.compositor.set_lamps(self.lamps.concat()); }

    async fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Away(time) => {
                let all = self.think(|mind, now| mind.away(time, now));
                self.dark |= all.contains(&Do::Turn(Turn::Off));
                self.perform(all).await
            }
            Event::Back => {
                if std::mem::take(&mut self.dark) {
                    self.look_again();
                }
                let all = self.think(|mind, _| mind.back());
                self.perform(all).await
            }
            Event::Screens => self.see().await,
            Event::Adjusted => {
                self.under_way = false;
                let wrong = self.handle.mind().screens.wrong(&self.compositor.screens());
                // It couldn't do it, so take it as it is.
                if wrong == self.tried { self.see().await } else { Ok(()) }
            }
            Event::Lamp(id, value) => {
                if id == LAMP {
                    _ = self.lamp.try_send(value);
                } else {
                    _ = self.monitors.send(ddc::Wish::Set(id, value));
                }
                Ok(())
            }
        }
    }

    async fn read(&mut self) -> Result<()> {
        let (global, profiles) = read_settings(self.computer);
        bus::Power::configuration_reloaded(&self.at(POWER)?).await?;
        let all = self.think(|mind, _| mind.configure(global, profiles));
        self.perform(all).await?;
        self.ask_battery();
        Ok(())
    }

    /// How far it charges
    fn ask_battery(&self) {
        let (system, orders) = (self.system.clone(), self.orders.clone());
        self.session.executor().spawn(async move {
            let nothing = Map::new();
            // Many laptops can't do this, and that's no news.
            if let Ok(limits) = world::helper(&system, "chargethresholdhelper", "getthreshold", &nothing).await {
                let limit = |name| match limits.get(name) {
                    Some(Simple::Number(n)) if *n != -1 => Some(*n),
                    _ => None,
                };
                _ = orders.send(Order::Charge([limit("chargeStartThreshold"), limit("chargeStopThreshold")])).await;
            }
            if let Ok(mode) = world::helper(&system, "chargethresholdhelper", "getconservationmode", &nothing).await {
                _ = orders.send(Order::Careful(mode.get("batteryConservationModeEnabled") == Some(&Simple::Yes(true)))).await;
            }
        }, "how far it charges").detach();
    }

    async fn follow_activity(&mut self) -> Result<()> {
        let wants = if self.activity.is_empty() { [false; 2] } else { settings::activity(&Config::open(settings::FILE), &self.activity) };
        let all = self.think(|mind, now| mind.activity(wants, now));
        self.perform(all).await
    }

    async fn load(&mut self, again: bool) -> Result<()> {
        let all = self.think(|mind, now| mind.load(again, now));
        self.perform(all).await?;
        self.follow_activity().await
    }

    async fn key(&mut self, key: &str, held: bool) -> Result<()> {
        let press = match key {
            "Increase Screen Brightness" | "Increase Keyboard Brightness" => Some(Press::Up),
            "Decrease Screen Brightness" | "Decrease Keyboard Brightness" => Some(Press::Down),
            "Increase Screen Brightness Small" => Some(Press::UpLittle),
            "Decrease Screen Brightness Small" => Some(Press::DownLittle),
            _ => None,
        };
        if key.contains("Keyboard") {
            if held && press.is_none() {
                return Ok(());
            }
            let (system, orders) = (self.system.clone(), self.orders.clone());
            follow(&self.session, "The keyboard's light is unknown", async move { Ok(orders.send(Order::KeyboardPress(press, senses::keyboard_now(&system).await?)).await?) });
            return Ok(());
        }
        if let Some(press) = press {
            let all = self.think(|mind, _| mind.press_brightness(press));
            return self.perform(all).await;
        }
        // Holding down a key doesn't do these twice.
        if held {
            return Ok(());
        }
        if key == "powerProfile" {
            return self.next_performance().await;
        }
        let all = self.think(|mind, now| {
            let mut all = Vec::new();
            match key {
                "Sleep" => mind.act(Deed::Sleep, None, Why::User, now, &mut all),
                "Hibernate" => mind.act(Deed::Hibernate, None, Why::User, now, &mut all),
                "PowerOff" => return mind.power_button(false, now),
                "PowerDown" => return mind.power_button(true, now),
                "Turn Off Screen" => mind.turn(Turn::Off, now, &mut all),
                _ => {}
            }
            all
        });
        self.perform(all).await
    }

    async fn next_performance(&self) -> Result<()> {
        let next = self.handle.facts().performance.next().cloned();
        if let Some(next) = next
            && complain("Can't change the performance profile", world::set_performance(&self.system, &next).await).is_some()
        {
            world::show_performance(&self.session, &next).await;
        }
        Ok(())
    }

    async fn learn_performance(&mut self, changes: &HashMap<String, zbus::zvariant::OwnedValue>) -> Result<()> {
        let (before, now) = {
            let mut facts = self.handle.facts();
            let before = facts.performance.clone();
            bus::learn_performance(&mut facts.performance, changes);
            facts.has_performance = true;
            (before, facts.performance.clone())
        };
        let path = format!("{ACTIONS}/PowerProfile");
        let place = self.at(&path)?;
        if now.now != before.now {
            bus::Profiles::current_profile_changed(&place, &now.now).await?;
        }
        if now.choices != before.choices {
            bus::Profiles::profile_choices_changed(&place, &now.choices).await?;
        }
        if now.inhibited != before.inhibited {
            bus::Profiles::performance_inhibited_reason_changed(&place, &now.inhibited).await?;
        }
        if now.degraded != before.degraded {
            bus::Profiles::performance_degraded_reason_changed(&place, &now.degraded).await?;
        }
        if now.holds != before.holds {
            bus::Profiles::profile_holds_changed(&place, bus::as_values(&now.holds)).await?;
        }
        Ok(())
    }

    /// Those who hold something, so that it ends with them
    fn watch_owners(&mut self) {
        let mut now: BTreeSet<String> = self.handle.mind().holds.owners().into_iter().map(str::to_owned).collect();
        now.extend(self.handle.facts().performance_holds.values().filter(|o| !o.is_empty()).cloned());
        for owner in now {
            if self.owners.insert(owner.clone()) {
                follow(&self.session, "Can't watch a program", senses::owner(self.session.clone(), owner, self.orders.clone()));
            }
        }
    }

    async fn gone(&mut self, owner: &str) -> Result<()> {
        self.owners.remove(owner);
        let over: Vec<u32> = self.handle.facts().performance_holds.extract_if(.., |_, o| o == owner).map(|(id, _)| id).collect();
        for id in over {
            complain("Can't release a profile", service::tell(&self.system, bus::PROFILES, "ReleaseProfile", &id).await);
        }
        let all = self.think(|mind, _| mind.change_holds(|h| h.gone(owner)));
        self.perform(all).await
    }

    async fn sleeping(&mut self, sleeps: bool) -> Result<()> {
        let all = if sleeps {
            self.before_sleep = world::wakeups();
            if self.handle.mind().global.pause_players {
                let session = self.session.clone();
                follow(&self.session, "Can't pause the music", async move { world::pause_players(&session).await });
            }
            self.think(|mind, _| mind.falls_asleep())
        } else {
            bus::Suspend::resuming_from_suspend(&self.at(&format!("{ACTIONS}/SuspendSession"))?).await?;
            let quiet = world::woken_quietly(&self.before_sleep);
            if !quiet {
                self.look_again();
            }
            self.think(|mind, now| mind.wakes_up(quiet, now))
        };
        self.perform(all).await
    }

    async fn energy(&mut self, energy: battery::Energy) -> Result<()> {
        let (before, now) = {
            let mut facts = self.handle.facts();
            let before = facts.remaining;
            facts.remaining.measure(energy);
            (before, facts.remaining)
        };
        if now.exact != before.exact {
            bus::Power::battery_remaining_time_changed(&self.at(POWER)?, now.exact).await?;
        }
        if now.smooth != before.smooth {
            bus::Power::smoothed_battery_remaining_time_changed(&self.at(POWER)?, now.smooth).await?;
        }
        Ok(())
    }

    async fn charge(&mut self, limits: [Option<i32>; 2]) -> Result<()> {
        let before = self.handle.facts().charge;
        let now = [limits[0].unwrap_or(before[0]), limits[1].unwrap_or(before[1])];
        self.handle.facts().charge = now;
        if now[0] != before[0] {
            bus::Power::charge_start_threshold_changed(&self.at(POWER)?, now[0]).await?;
        }
        if now[1] != before[1] {
            bus::Power::charge_stop_threshold_changed(&self.at(POWER)?, now[1]).await?;
        }
        Ok(())
    }

    async fn keyboard(&mut self, now: i32, max: i32, by_itself: bool) -> Result<()> {
        let all = self.think(|mind, _| mind.keyboard_is(now, max));
        if self.keyboard.replace((now, max)).is_some_and(|before| before != (now, max)) {
            // Many laptops look after the key for it themselves.
            if by_itself {
                world::show_keyboard(&self.session, Light::keyboard(now, max)).await;
            }
            let path = format!("{ACTIONS}/KeyboardBrightnessControl");
            bus::Keyboard::keyboard_brightness_changed(&self.at(&path)?, now).await?;
            bus::Keyboard::keyboard_brightness_max_changed(&self.at(&path)?, max).await?;
        }
        self.perform(all).await
    }

    async fn order(&mut self, order: Order) -> Result<()> {
        let all = match order {
            Order::Do(all) => all,
            Order::Read => return self.read().await,
            Order::Load(again) => return self.load(again).await,
            Order::Alarms => return self.bell.set(self.handle.facts().alarms.first().map(|a| a.at)),
            Order::WakeUp => {
                let mut all = self.think(|mind, _| mind.back());
                all.push(Do::Turn(Turn::On));
                all
            }
            Order::Owners => {
                self.watch_owners();
                return Ok(());
            }
            Order::Start(start) if self.started => return self.start_again(start).await,
            Order::Start(start) => return self.start(start).await,
            Order::Plugged(plugged) if plugged == self.handle.mind().plugged => Vec::new(),
            Order::Plugged(plugged) => {
                for path in [FREEDESKTOP, INHIBIT] {
                    bus::Freedesktop::power_save_status_changed(&self.at(path)?, !plugged).await?;
                }
                self.think(|mind, now| mind.plug(plugged, now))
            }
            Order::Lid(closed) => {
                if !self.handle.facts().lid || self.handle.mind().lid_closed == closed {
                    return Ok(());
                }
                self.think(|mind, now| mind.move_lid(closed, now))
            }
            Order::Supply(id, supply) => self.think(|mind, now| mind.supply(&id, supply, now)),
            Order::NoSupply(id) => self.think(|mind, now| mind.no_supply(&id, now)),
            Order::Energy(energy) => return self.energy(energy).await,
            Order::Device(device, before) => {
                if senses::is_worth_telling(&device, before, self.handle.mind().global.low_device) {
                    _ = self.say.try_send(Say::Low(device));
                }
                Vec::new()
            }
            Order::Keyboard(now, max, by_itself) => return self.keyboard(now, max, by_itself).await,
            Order::Key(key, held) => return self.key(&key, held).await,
            Order::KeyboardPress(press, now) => {
                let all = self.think(|mind, _| mind.press_keyboard(press, now));
                let light = self.handle.mind().keyboard().unwrap_or_default();
                world::show_keyboard(&self.session, light).await;
                all
            }
            Order::Lamp { now, max } => {
                self.lamps[0] = vec![Lamp { id: LAMP.into(), built_in: true, edid: None, max, now, ddc: false }];
                self.set_lamps();
                Vec::new()
            }
            Order::Monitors(all) => {
                self.lamps[1] = all;
                self.set_lamps();
                Vec::new()
            }
            Order::Gone(owner) => return self.gone(&owner).await,
            Order::Locked(locked) if locked == self.handle.mind().holds.locked() => Vec::new(),
            Order::Locked(locked) => self.think(|mind, now| mind.lock(locked, now)),
            Order::Active(active) => self.think(|mind, now| mind.activate(active, now)),
            Order::Activity(id) => {
                self.activity = id;
                return self.follow_activity().await;
            }
            Order::Foreign(list) => self.think(|mind, now| mind.change_holds(|h| h.follow(&list, process::id(), now))),
            Order::Sleeping(sleeps) => return self.sleeping(sleeps).await,
            Order::Tablet(tablet) if tablet == self.computer.tablet => Vec::new(),
            Order::Tablet(tablet) => {
                self.computer.tablet = tablet;
                self.want_keys();
                self.handle.mind().next_profiles = Some(read_settings(self.computer).1);
                Vec::new()
            }
            Order::Performance(changes) => return self.learn_performance(&changes).await,
            Order::Released(id) => {
                self.handle.facts().performance_holds.remove(&id);
                Vec::new()
            }
            Order::Charge(limits) => return self.charge(limits).await,
            Order::Careful(careful) => {
                if std::mem::replace(&mut self.handle.facts().careful_charging, careful) != careful {
                    bus::Power::battery_conservation_mode_changed(&self.at(POWER)?, careful).await?;
                }
                Vec::new()
            }
            Order::TwoGraphics(two) => {
                self.handle.facts().two_graphics = two;
                Vec::new()
            }
            Order::CanTell => {
                self.can_tell = true;
                return self.warn_at_start().await;
            }
            Order::Closed(critical) => {
                self.handle.mind().closed(critical);
                Vec::new()
            }
            Order::Answered(at_once) => self.think(|mind, now| mind.answered(at_once, now)),
        };
        self.perform(all).await
    }

    /// Now it's known where the power comes from. Only then the names go to the bus.
    async fn start(&mut self, start: senses::Start) -> Result<()> {
        {
            self.handle.mind().begin(start.plugged, start.lid && start.lid_closed, start.supplies);
            self.handle.facts().lid = start.lid;
        }
        if let Some(energy) = start.energy {
            self.handle.facts().remaining.measure(energy);
        }
        self.see().await?;
        self.load(true).await?;
        self.offer().await?;
        for name in ["org.kde.Solid.PowerManagement", "org.kde.Solid.PowerManagement.PolicyAgent", "org.freedesktop.PowerManagement", "org.freedesktop.PowerManagement.Inhibit", "org.kde.ScreenBrightness"] {
            self.session.request_name(name).await.with_context(|| format!("{name} belongs to another program"))?;
        }
        // Programs outside of the session find out from this that somebody looks after the power.
        complain("The system's bus doesn't give the name", self.system.request_name("org.freedesktop.Policy.Power").await);
        self.started = true;
        self.warn_at_start().await
    }

    /// UPower has started anew. Nobody has told us what has changed meanwhile.
    async fn start_again(&mut self, start: senses::Start) -> Result<()> {
        self.handle.facts().lid = start.lid;
        let gone: Vec<_> = self.handle.mind().supplies.0.keys().filter(|id| !start.supplies.contains_key(*id)).cloned().collect();
        let supplies = start.supplies.into_iter().map(|(id, supply)| Order::Supply(id, supply));
        // First where the power comes from: a battery that has become low in between isn't worth a warning at the cord.
        let all = [Order::Plugged(start.plugged)].into_iter().chain(supplies).chain(gone.into_iter().map(Order::NoSupply)).chain(start.energy.map(Order::Energy)).chain([Order::Lid(start.lid_closed)]);
        for order in all {
            Box::pin(self.order(order)).await?;
        }
        Ok(())
    }

    /// Of a battery that is low already, once there's somebody to tell and something to say.
    async fn warn_at_start(&mut self) -> Result<()> {
        if !self.started || !self.can_tell {
            return Ok(());
        }
        let all = self.think(|mind, now| {
            let mut all = mind.check_battery(now);
            all.extend(mind.load(false, now));
            all
        });
        self.perform(all).await
    }

    async fn ring(&mut self) -> Result<()> {
        let alarm = {
            let mut facts = self.handle.facts();
            if facts.alarms.is_empty() { None } else { Some(facts.alarms.remove(0)) }
        };
        self.bell.set(self.handle.facts().alarms.first().map(|a| a.at))?;
        if let Some(alarm) = alarm {
            let place = [&*alarm.service, alarm.path.as_str(), "org.kde.PowerManagement"];
            complain("Nobody hears the alarm", service::tell(&self.session, place, "wakeupCallback", &alarm.id.cast_signed()).await);
        }
        Ok(())
    }

    async fn next(&mut self, inbox: &Receiver<Order>) -> Result<Next> {
        let due = self.handle.mind().due();
        let time = async {
            match due {
                Some(at) => _ = Timer::at(at).await,
                None => future::pending().await,
            }
            Ok(Next::Time)
        };
        let bell = async { self.bell.rang().await.map(|()| Next::Bell) };
        let order = async { Ok(Next::Order(inbox.recv().await?)) };
        let compositor = async { self.compositor.next().await.map(Next::Compositor) };
        future::or(future::or(time, bell), future::or(compositor, order)).await
    }

    async fn run(mut self, inbox: Receiver<Order>) -> Result<()> {
        self.want_keys();
        loop {
            self.offer().await?;
            self.settle()?;
            match self.next(&inbox).await? {
                Next::Order(order) => self.order(order).await?,
                Next::Compositor(events) => {
                    for event in events {
                        self.event(event).await?;
                    }
                }
                Next::Time => {
                    let all = self.think(Mind::tick);
                    self.perform(all).await?;
                }
                Next::Bell => self.ring().await?,
            }
        }
    }
}

/// How long the compositor takes to make the screens dark
fn fade() -> Duration { Duration::from_millis(Config::open("kwinrc").get("Effect-Kscreen", "Duration", 250i32).try_into().unwrap_or_default()) }

async fn start(session: &Connection, system: &Connection) -> Result<()> {
    ensure!(service::register(session, "org.kde.org_kde_powerdevil").await?, "it's running already");
    let [sleeps, hibernates, sleeps_both, sleeps_later] = {
        let can = async |what| world::can(system, what).await;
        [can("CanSuspend").await, can("CanHibernate").await, can("CanHybridSleep").await, can("CanSuspendThenHibernate").await]
    };
    let manager = world::properties(system, service::SYSTEMD).await.unwrap_or_default();
    let virtual_machine = manager.get("Virtualization").and_then(|v| v.downcast_ref::<String>().ok()).is_some_and(|v| !v.is_empty());
    let computer = Computer { tablet: senses::is_tablet(session).await, virtual_machine, sleeps, hibernates };

    let compositor = Compositor::connect()?;
    let (global, profiles) = read_settings(computer);
    let mut mind = Mind::new(global, profiles);
    let texts = Texts::load("powerdevil");
    mind.fade = fade();
    mind.words = ["Activity Manager", "This activity's policies prevent screen power management", "This activity's policies prevent the system from going to sleep"].map(|w| texts.get("", w));
    let facts = Facts { sleeps, hibernates, sleeps_both, sleeps_later, charge: [0, 100], screens_turn_off: compositor.can_turn_off(), ..Facts::default() };

    let (orders, inbox) = async_channel::unbounded();
    let (say, to_say) = async_channel::unbounded();
    let (lamp, wanted) = async_channel::unbounded();
    let (keys, wanted_keys) = async_channel::unbounded();
    let handle = Handle::new(mind, facts, orders.clone(), system.clone());
    bus::offer(session, &handle).await?;

    let of_session = || (session.clone(), orders.clone());
    let of_system = || (system.clone(), orders.clone());
    follow(session, "Can't show messages", say::speak(session.clone(), to_say, orders.clone()));
    let (bus, to) = of_session();
    follow(session, "Can't listen for keys", senses::keys(bus, to, wanted_keys));
    let (bus, to) = of_session();
    follow(session, "Can't see whether the screen is locked", senses::lock(bus, to));
    let (bus, to) = of_session();
    follow(session, "Can't see the activity", senses::activity(bus, to));
    let (bus, to) = of_session();
    follow(session, "Can't see whether it's a tablet", senses::tablet(bus, to));
    let (bus, to) = of_session();
    follow(session, "Can't see who shows messages", senses::messages(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't watch the batteries", senses::power(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't watch the keyboard's light", senses::keyboard(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't watch logind", senses::login(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't see whether the session is active", senses::seat(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't watch the performance profiles", senses::performance(bus, to));
    let (bus, to) = of_system();
    follow(session, "Can't adjust the lamp", senses::lamp(bus, to, wanted));
    let (bus, to) = of_system();
    follow(session, "Can't see how many graphics cards there are", async move {
        let answer = world::helper(&bus, "discretegpuhelper", "hasdualgpu", &Map::new()).await?;
        Ok(to.send(Order::TwoGraphics(answer.get("hasdualgpu") == Some(&Simple::Yes(true)))).await?)
    });

    let (monitors, wishes) = mpsc::channel();
    let to = orders.clone();
    // KDE's name for it. A few screens freeze when somebody asks them.
    if std::env::var("POWERDEVIL_NO_DDCUTIL").is_ok_and(|v| v.parse::<i32>().is_ok_and(|v| v > 0)) {
        drop(wishes);
    } else {
        thread::Builder::new().name("monitors".into()).spawn(move || ddc::run(&wishes, |all| _ = to.try_send(Order::Monitors(all))))?;
    }

    let built_in = texts.get("Display label", "Built-in Screen");
    let main = Main {
        handle, session: session.clone(), system: system.clone(), compositor, computer, orders, say, lamp, monitors, commands: world::commands(), lamps: Default::default(), outside: Vec::new(), dark: false, keys, bell: Bell::new()?, tried: Aims::new(), under_way: false,
        owners: BTreeSet::new(), before_sleep: Wakeups::new(), activity: String::new(), built_in, next_number: 0, started: false, can_tell: false, keyboard: None, supported: BTreeSet::new(),
    };
    main.ask_battery();
    main.run(inbox).await
}

fn main() -> Result<()> {
    if let Some(argument) = std::env::args().nth(1) {
        bail!("{argument}? This program takes no arguments.");
    }
    service::run(async {
        let (session, system) = (service::session().await?, service::system().await?);
        service::drive(&session, service::drive(&system, start(&session, &system))).await
    })
}
