// SPDX-FileCopyrightText: 2010 Dario Freddi <drf@kde.org>
// SPDX-FileCopyrightText: 2023 Jakob Petsovits <jpetso@petsovits.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user chose in System Settings, and what happens if they chose nothing.
use saphirre_kde::config::{Config, INSIDE};
use std::time::Duration;

pub const FILE: &str = "powerdevilrc";

/// What a button, the lid or a long time without the user does. The file has the numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Deed {
    #[default]
    Nothing = 0,
    Sleep = 1,
    Hibernate = 2,
    ShutDown = 8,
    AskToLeave = 16,
    Lock = 32,
    ScreenOff = 64,
    ToggleScreen = 128,
}

impl Deed {
    /// Numbers that nobody knows do nothing.
    pub fn new(number: u32) -> Self {
        [Self::Sleep, Self::Hibernate, Self::ShutDown, Self::AskToLeave, Self::Lock, Self::ScreenOff, Self::ToggleScreen]
            .into_iter()
            .find(|d| *d as u32 == number)
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sleep {
    #[default]
    Memory = 1,
    /// Also writes the memory to the disk, in case the power goes.
    Both = 2,
    /// Hibernates after a while.
    Later = 3,
}

impl Sleep {
    pub fn new(number: u32) -> Self {
        match number {
            2 => Self::Both,
            3 => Self::Later,
            _ => Self::Memory,
        }
    }
}

/// Where the power comes from. The settings have a group for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Cord,
    Battery,
    LowBattery,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cord => "AC",
            Self::Battery => "Battery",
            Self::LowBattery => "LowBattery",
        }
    }
}

/// What the defaults depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Computer {
    /// Folded or without a keyboard.
    pub tablet: bool,
    pub virtual_machine: bool,
    pub sleeps: bool,
    pub hibernates: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Global {
    pub pause_players: bool,
    pub low: i32,
    pub critical: i32,
    pub at_critical: Deed,
    /// For mice, headphones and so on.
    pub low_device: i32,
    /// Who may not keep the computer awake, and for which reason.
    pub refused: Vec<(String, String)>,
}

const REFUSED: (&str, &str) = ("Inhibitions", "BlockedInhibitions");

impl Global {
    pub fn read(config: &Config, computer: Computer) -> Self {
        let battery = |key, other| config.get("BatteryManagement", key, other);
        let at_critical = match computer {
            Computer { hibernates: true, .. } => Deed::Hibernate,
            Computer { sleeps: true, .. } => Deed::Sleep,
            _ => Deed::Nothing,
        };
        let refused: Vec<String> = config.get(REFUSED.0, REFUSED.1, Vec::new());
        Self {
            pause_players: config.get("General", "pausePlayersOnSuspend", true),
            low: battery("BatteryLowLevel", 10),
            critical: battery("BatteryCriticalLevel", 5),
            at_critical: Deed::new(config.get("BatteryManagement", "BatteryCriticalAction", at_critical as u32)),
            low_device: battery("PeripheralBatteryLowLevel", 10),
            refused: refused.iter().map(|r| r.split_once(':').unwrap_or((r, ""))).map(|(who, why)| (who.into(), why.into())).collect(),
        }
    }
}

pub fn write_refused(config: &mut Config, refused: &[(String, String)]) -> anyhow::Result<()> {
    let refused: Vec<_> = refused.iter().map(|(who, why)| format!("{who}:{why}")).collect();
    config.set_unless(REFUSED.0, REFUSED.1, &refused, Vec::new());
    config.save()
}

/// What happens while the power comes from one source. Something that is off has no time.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub keyboard: Option<i32>,
    /// Of the brightest, from 0 to 1.
    pub screen: Option<f64>,
    pub dim: Option<Duration>,
    pub screen_off: Option<Duration>,
    /// Nothing means the same time as if it's not locked.
    pub screen_off_locked: Option<Duration>,
    pub lock_first: bool,
    pub idle: Deed,
    pub idle_after: Duration,
    pub power_button: Deed,
    pub power_button_long: Deed,
    pub lid: Deed,
    /// Even if another screen is connected.
    pub lid_always: bool,
    pub sleep: Sleep,
    pub performance: String,
    pub at_start: String,
    pub at_end: String,
    pub when_idle: Option<(String, Duration)>,
}

impl Profile {
    pub fn read(config: &Config, source: Source, computer: Computer) -> Self {
        let Computer { tablet, virtual_machine, sleeps, .. } = computer;
        // On the cord, on the battery and on a low battery
        let one_of = |[cord, battery, low]: [i32; 3]| match source {
            Source::Cord => cord,
            Source::Battery => battery,
            Source::LowBattery => low,
        };
        let group = |name| format!("{}{INSIDE}{name}", source.name());
        let (display, keyboard, suspend, script) = (group("Display"), group("Keyboard"), group("SuspendAndShutdown"), group("RunScript"));
        // Less than no time is off.
        let time = |group: &str, key, other| u64::try_from(config.get(group, key, other)).ok().map(Duration::from_secs);
        let deed = |key, other: Deed| Deed::new(config.get(&suspend, key, other as u32));
        let text = |group: &str, key| config.get(group, key, String::new());

        let (dim, off, idle) = if tablet { ([300, 60, 30], [600, 120, 60], [900, 300, 300]) } else { ([300, 120, 60], [600, 300, 120], [900, 600, 300]) };
        let when_idle = Some(text(&script, "IdleTimeoutCommand")).filter(|c| !c.is_empty());
        Self {
            keyboard: config.get(&keyboard, "UseProfileSpecificKeyboardBrightness", false).then(|| config.get(&keyboard, "KeyboardBrightness", 50)),
            screen: config
                .get(&display, "UseProfileSpecificDisplayBrightness", source == Source::LowBattery)
                .then(|| f64::from(config.get(&display, "DisplayBrightness", one_of([70, 70, 30])).clamp(0, 100)) / 100.),
            dim: time(&display, "DimDisplayIdleTimeoutSec", one_of(dim)).filter(|_| config.get(&display, "DimDisplayWhenIdle", true)),
            screen_off: time(&display, "TurnOffDisplayIdleTimeoutSec", one_of(off)).filter(|_| config.get(&display, "TurnOffDisplayWhenIdle", true)),
            screen_off_locked: time(&display, "TurnOffDisplayIdleTimeoutWhenLockedSec", 60),
            lock_first: config.get(&display, "LockBeforeTurnOffDisplay", tablet),
            // A virtual machine saves nothing by sleeping, and some never wake up.
            idle: deed("AutoSuspendAction", if sleeps && !virtual_machine { Deed::Sleep } else { Deed::Nothing }),
            idle_after: time(&suspend, "AutoSuspendIdleTimeoutSec", one_of(idle)).unwrap_or_default(),
            power_button: deed("PowerButtonAction", if tablet { Deed::ToggleScreen } else { Deed::AskToLeave }),
            power_button_long: deed("PowerDownAction", Deed::AskToLeave),
            lid: deed(
                "LidAction",
                match (virtual_machine, sleeps) {
                    (true, _) => Deed::Nothing,
                    (_, true) => Deed::Sleep,
                    _ => Deed::ScreenOff,
                },
            ),
            lid_always: !config.get(&suspend, "InhibitLidActionWhenExternalMonitorPresent", true),
            sleep: Sleep::new(config.get(&suspend, "SleepMode", Sleep::Memory as u32)),
            performance: text(&group("Performance"), "PowerProfile"),
            at_start: text(&script, "ProfileLoadCommand"),
            at_end: text(&script, "ProfileUnloadCommand"),
            when_idle: when_idle.and_then(|command| Some((command, time(&script, "RunScriptIdleTimeoutSec", 600)?))),
        }
    }
}

/// An activity can keep the computer awake: whether the screens stay on, and whether it doesn't sleep.
pub fn activity(config: &Config, id: &str) -> [bool; 2] { ["InhibitScreenManagement", "InhibitSuspend"].map(|key| config.get(&format!("Activities{INSIDE}{id}"), key, false)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn config(name: &str, text: &str) -> Config {
        let folder = std::env::temp_dir().join(format!("power-settings-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(FILE), text).unwrap();
        let config = Config::at(FILE, folder.clone(), Vec::new(), false);
        std::fs::remove_dir_all(folder).unwrap();
        config
    }

    const LAPTOP: Computer = Computer { tablet: false, virtual_machine: false, sleeps: true, hibernates: false };

    #[test]
    fn nobody_has_chosen_anything() {
        let empty = config("empty", "");
        let read = |source, computer| Profile::read(&empty, source, computer);
        let times = |p: &Profile| [p.dim.unwrap(), p.screen_off.unwrap(), p.screen_off_locked.unwrap(), p.idle_after].map(|t| t.as_secs());
        let [cord, battery, low] = [Source::Cord, Source::Battery, Source::LowBattery].map(|s| read(s, LAPTOP));
        assert_eq!([times(&cord), times(&battery), times(&low)], [[300, 600, 60, 900], [120, 300, 60, 600], [60, 120, 60, 300]]);
        assert_eq!([cord.screen, battery.screen, low.screen], [None, None, Some(0.3)]);
        assert_eq!((cord.idle, cord.lid, cord.lid_always, cord.power_button, cord.lock_first), (Deed::Sleep, Deed::Sleep, false, Deed::AskToLeave, false));
        let tablet = read(Source::Battery, Computer { tablet: true, ..LAPTOP });
        assert_eq!((times(&tablet), tablet.power_button, tablet.lock_first), ([60, 120, 60, 300], Deed::ToggleScreen, true));
        let machine = read(Source::Cord, Computer { virtual_machine: true, ..LAPTOP });
        assert_eq!((machine.idle, machine.lid), (Deed::Nothing, Deed::Nothing));
        let awake = read(Source::Cord, Computer { sleeps: false, ..LAPTOP });
        assert_eq!((awake.idle, awake.lid), (Deed::Nothing, Deed::ScreenOff));
        let at_critical = |sleeps, hibernates| Global::read(&empty, Computer { sleeps, hibernates, ..LAPTOP }).at_critical;
        assert_eq!([at_critical(true, true), at_critical(true, false), at_critical(false, false)], [Deed::Hibernate, Deed::Sleep, Deed::Nothing]);
    }

    #[test]
    fn everything_chosen() {
        let file = "[AC][Display]\nDimDisplayWhenIdle=false\nTurnOffDisplayIdleTimeoutSec=-1\nTurnOffDisplayIdleTimeoutWhenLockedSec=-1\nUseProfileSpecificDisplayBrightness=true\nDisplayBrightness=140\n\
            [AC][Keyboard]\nUseProfileSpecificKeyboardBrightness=true\n[AC][SuspendAndShutdown]\nLidAction=32\nPowerDownAction=77\nSleepMode=3\nInhibitLidActionWhenExternalMonitorPresent=false\n\
            [AC][RunScript]\nIdleTimeoutCommand=true\n[Activities][abc]\nInhibitSuspend=true\n[Inhibitions]\nBlockedInhibitions=Player:A film: part 2,Browser\n";
        let file = config("chosen", file);
        let cord = Profile::read(&file, Source::Cord, LAPTOP);
        assert_eq!((cord.dim, cord.screen_off, cord.screen_off_locked, cord.screen, cord.keyboard), (None, None, None, Some(1.), Some(50)));
        assert_eq!((cord.lid, cord.power_button_long, cord.sleep, cord.lid_always), (Deed::Lock, Deed::Nothing, Sleep::Later, true));
        assert_eq!(cord.when_idle, Some(("true".into(), Duration::from_secs(600))));
        assert_eq!([activity(&file, "abc"), activity(&file, "other")], [[false, true], [false; 2]]);
        assert_eq!(Global::read(&file, LAPTOP).refused, [("Player".into(), "A film: part 2".into()), ("Browser".to_owned(), String::new())]);
    }
}
