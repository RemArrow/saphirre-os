// SPDX-FileCopyrightText: 2010-2016 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which activities there are, what they are called, and which one is current.
use crate::News;
use anyhow::Result;
use saphirre_kde::config::Config;
use std::collections::BTreeSet;
use std::fs;

/// Identifier, name, description, icon, and a number that nobody uses any more.
pub type Information = (String, String, String, String, i32);

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    Name,
    Description,
    Icon,
}

impl What {
    fn group(self) -> &'static str {
        match self {
            Self::Name => "activities",
            Self::Description => "activities-descriptions",
            Self::Icon => "activities-icons",
        }
    }
}

pub struct Activities {
    config: Config,
    state: Config,
    all: BTreeSet<String>,
    /// By name. A new name only counts from the next start on.
    sorted: Vec<String>,
    current: String,
    /// There is something to save.
    pub changed: bool,
    pub news: Vec<News>,
}

impl Activities {
    pub fn load() -> Self {
        let (mut config, mut state) = (Config::open("kactivitymanagerdrc"), Config::state("kactivitymanagerdstaterc"));
        let all: BTreeSet<String> = config.keys("activities").into_iter().collect();
        for old in ["runningActivities", "stoppedActivities"] {
            config.delete("main", old);
        }
        // It used to be with the settings.
        if let Some(current) = config.text("main", "currentActivity") {
            state.set("main", "currentActivity", &current);
            config.delete("main", "currentActivity");
        }
        let mut me = Self { config, state, all, sorted: Vec::new(), current: String::new(), changed: true, news: Vec::new() };
        me.sort();
        let last = me.state.get("main", "currentActivity", String::new());
        // The last one may be gone.
        if !me.set_current(&last) || last.is_empty() {
            let first = me.sorted.first().cloned().unwrap_or_default();
            me.set_current(&first);
        }
        me
    }

    pub fn save(&mut self) -> Result<()> {
        self.config.save()?;
        self.state.save()?;
        self.changed = false;
        Ok(())
    }

    pub fn is_empty(&self) -> bool { self.all.is_empty() }

    pub fn has(&self, activity: &str) -> bool { self.all.contains(activity) }

    pub fn list(&self) -> &[String] { &self.sorted }

    pub fn current(&self) -> &str { &self.current }

    /// Administrators can forbid new activities.
    pub fn may_change(&self) -> bool { Config::open("kdeglobals").get("KDE Action Restrictions", "plasma-desktop/add_activities", true) }

    pub fn get(&self, what: What, activity: &str) -> String {
        if self.has(activity) { self.config.get(what.group(), activity, String::new()) } else { String::new() }
    }

    pub fn information(&self, activity: &str) -> Information {
        (activity.into(), self.get(What::Name, activity), self.get(What::Description, activity), self.get(What::Icon, activity), 2)
    }

    fn sort(&mut self) {
        let mut all: Vec<_> = self.all.iter().map(|id| (self.get(What::Name, id).to_lowercase(), id.clone())).collect();
        all.sort();
        self.sorted = all.into_iter().map(|(_, id)| id).collect();
    }

    pub fn set(&mut self, what: What, activity: &str, value: &str) {
        if !self.has(activity) || self.get(what, activity) == value {
            return;
        }
        self.config.set(what.group(), activity, &value.to_owned());
        self.changed = true;
        self.news.push(News::Detail(what, activity.into(), value.into()));
        self.news.push(News::Changed(activity.into()));
    }

    pub fn set_current(&mut self, activity: &str) -> bool {
        if self.current == activity {
            return true;
        } else if !self.has(activity) {
            return false;
        }
        self.current = activity.into();
        self.state.set("main", "currentActivity", &self.current);
        self.changed = true;
        self.news.push(News::Current(activity.into()));
        true
    }

    /// The one before or after the current one, all around.
    pub fn go(&mut self, forward: bool) -> bool {
        let count = self.sorted.len();
        let Some(at) = self.sorted.iter().position(|a| *a == self.current) else { return false };
        let next = self.sorted[(at + if forward { 1 } else { count - 1 }) % count].clone();
        self.set_current(&next)
    }

    pub fn add(&mut self, name: &str) -> Result<String> {
        if name.is_empty() {
            return Ok(String::new());
        }
        let id = loop {
            let new = fs::read_to_string("/proc/sys/kernel/random/uuid")?.trim().to_owned();
            if self.all.insert(new.clone()) {
                break new;
            }
        };
        self.set(What::Name, &id, name);
        self.sort();
        self.changed = true;
        self.news.push(News::Added(id.clone()));
        if self.all.len() == 1 {
            self.set_current(&id);
        }
        Ok(id)
    }

    /// The last one stays.
    pub fn remove(&mut self, activity: &str) {
        if !self.has(activity) || self.all.len() == 1 {
            return;
        }
        if self.current == activity {
            self.go(true);
        }
        self.all.remove(activity);
        self.sorted.retain(|a| a != activity);
        for what in [What::Name, What::Description, What::Icon] {
            self.config.delete(what.group(), activity);
        }
        self.changed = true;
        self.news.push(News::Removed(activity.into()));
    }
}
