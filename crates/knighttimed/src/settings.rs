// SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user chose in System Settings, and what this program remembers.
use crate::sun::Place;
use anyhow::Result;
use jiff::civil::Time;
use saphirre_kde::config::Config;
use saphirre_kde::daylight::Times;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Times,
    /// Nothing if there is no such place.
    Place(Option<Place>),
    Automatic,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub source: Source,
    pub times: Times,
}

/// `06:00`, `06:00:30` or `06:00:30.5`
fn time(text: &str) -> Option<Time> { if text.len() < 5 { None } else { Time::strptime(if text.len() == 5 { "%H:%M" } else { "%H:%M:%S%.f" }, text).ok() } }

impl Settings {
    pub fn read(config: &Config) -> Self {
        let source = config.get("General", "Source", String::new());
        let number = |key| config.get("Location", key, 0.);
        let source = match &*source.to_ascii_lowercase() {
            "times" | "1" => Source::Times,
            _ if config.get("Location", "Automatic", true) => Source::Automatic,
            _ => Source::Place(Place::new(number("Latitude"), number("Longitude"))),
        };
        let other = Times::default();
        let at = |key, other| config.text("Times", key).and_then(|t| time(&t)).unwrap_or(other);
        let times = Times {
            morning: at("SunriseStart", other.morning),
            evening: at("SunsetStart", other.evening),
            transition: config.get("Times", "TransitionDuration", other.transition),
        };
        Self { source, times }
    }
}

/// Night Light had these settings for itself until Plasma 6.5.
pub fn migrate(config: &mut Config, kwin: &mut Config) -> Result<()> {
    const OLD: &str = "NightColor";
    let mode = kwin.get(OLD, "Mode", String::new());
    let mut set = |source: &str, automatic: Option<bool>| {
        config.set_unless("General", "Source", &source.to_owned(), "Location".into());
        if let Some(automatic) = automatic {
            config.set_unless("Location", "Automatic", &automatic, true);
        }
    };
    match &*mode {
        "Times" => {
            set("Times", None);
            for (old, new, other) in [("MorningBeginFixed", "SunriseStart", "06:00:00"), ("EveningBeginFixed", "SunsetStart", "18:00:00")] {
                let text = kwin.text(OLD, old).and_then(|t| Some(Time::strptime("%H%M", &t).ok()?.strftime("%H:%M:%S").to_string()));
                config.set_unless("Times", new, &text.unwrap_or(other.into()), other.into());
            }
            let minutes: u32 = kwin.get(OLD, "TransitionTime", 30);
            config.set_unless("Times", "TransitionDuration", &minutes.saturating_mul(60), 1800);
        }
        "Automatic" => set("Location", Some(true)),
        "Location" => {
            set("Location", Some(false));
            for (old, new) in [("LatitudeFixed", "Latitude"), ("LongitudeFixed", "Longitude")] {
                config.set_unless("Location", new, &kwin.get(OLD, old, 0.), 0.);
            }
        }
        _ => {}
    }
    config.save()?;
    if matches!(&*mode, "Times" | "Automatic" | "Location") {
        kwin.delete(OLD, "Mode");
    }
    for key in ["MorningBeginFixed", "EveningBeginFixed", "TransitionTime", "LatitudeAuto", "LatitudeFixed", "LongitudeAuto", "LongitudeFixed"] {
        kwin.delete(OLD, key);
    }
    kwin.save()
}

/// The last place that was found automatically, for the time until it's found again.
pub struct Known(Config);

impl Known {
    const GROUP: &str = "AutomaticLocation";

    pub fn load() -> Self { Self(Config::state("knighttimestaterc")) }

    pub fn place(&self) -> Option<Place> {
        let number = |key| self.0.get(Self::GROUP, key, 0.);
        if self.0.get(Self::GROUP, "Available", false) { Place::new(number("Latitude"), number("Longitude")) } else { None }
    }

    pub fn remember(&mut self, place: Place) -> Result<()> {
        self.0.set_unless(Self::GROUP, "Available", &true, false);
        self.0.set_unless(Self::GROUP, "Latitude", &place.latitude, 0.);
        self.0.set_unless(Self::GROUP, "Longitude", &place.longitude, 0.);
        self.0.save()
    }
}
