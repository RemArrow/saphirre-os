// SPDX-FileCopyrightText: 2023-2024 Jakob Petsovits <jpetso@petsovits.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How bright each screen should be. The compositor makes it so, and says when somebody else has changed it.
use crate::compositor::{FULL, Screen};
use crate::steps::{Light, Press};
use std::mem::replace;

/// Who changed it: a name on the bus, and what that program wants to have passed on.
pub type By = (String, String);

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Added(String),
    Removed(String),
    /// There are others than before, or in another order.
    List,
    Changed { id: String, light: Light, by: By, show: bool },
    /// Nothing changes any more, but the user presses the key and wants to see something.
    Show { id: String, light: Light },
}

#[derive(Clone, Debug)]
pub struct Display {
    pub id: String,
    pub label: String,
    pub built_in: bool,
    pub light: Light,
    /// What got lost by rounding. Otherwise small steps would drive screens apart.
    lost: f64,
}

#[derive(Debug, Default)]
pub struct Screens {
    all: Vec<Display>,
    /// While the user is away, a part of the brightness
    dimmed: Option<f64>,
}

impl Screens {
    /// The main one first
    pub fn all(&self) -> &[Display] { &self.all }

    pub fn find(&self, id: &str) -> Option<&Display> { self.all.iter().find(|d| d.id == id) }

    /// This is how it looks now. While a change of ours is under way, the brightness doesn't mean anything yet.
    pub fn update(&mut self, seen: &[&Screen], built_in: &str, under_way: bool) -> Vec<News> {
        let mut news = Vec::new();
        let mut old = Vec::new();
        for screen in seen.iter().filter(|s| s.enabled && s.adjustable) {
            let label = label(screen, built_in);
            let light = Light::screen(screen.brightness.min(FULL) as i32, 0, FULL as i32);
            let new = Display { id: screen.name.clone(), label, built_in: screen.built_in(), light, lost: 0. };
            old.push(new);
        }
        let before = replace(&mut self.all, old);
        news.extend(before.iter().filter(|b| self.find(&b.id).is_none()).map(|b| News::Removed(b.id.clone())));
        for display in &mut self.all {
            match before.iter().find(|b| b.id == display.id) {
                None => news.push(News::Added(display.id.clone())),
                // Another screen on the same socket brings its own brightness.
                Some(b) if b.light == display.light || under_way && b.label == display.label => (display.light, display.lost) = (b.light, b.lost),
                Some(_) => news.push(News::Changed { id: display.id.clone(), light: display.light, by: By::default(), show: false }),
            }
        }
        if !before.iter().map(|d| &d.id).eq(self.all.iter().map(|d| &d.id)) {
            let at = news.iter().position(|n| matches!(n, News::Changed { .. })).unwrap_or(news.len());
            news.insert(at, News::List);
        }
        news
    }

    pub fn set(&mut self, id: &str, value: i32, by: &By, show: bool) -> Option<News> {
        let display = self.all.iter_mut().find(|d| d.id == id)?;
        let value = value.clamp(display.light.min, display.light.max);
        if value == display.light.now {
            return show.then(|| News::Show { id: id.into(), light: display.light });
        }
        (display.light.now, display.lost) = (value, 0.);
        Some(News::Changed { id: id.into(), light: display.light, by: by.clone(), show })
    }

    fn show_all(&self, show: bool) -> Vec<News> { self.all.iter().filter(|_| show).map(|d| News::Show { id: d.id.clone(), light: d.light }).collect() }

    /// All of them, by this part of the full brightness
    pub fn change(&mut self, by_part: f64, by: &By, show: bool) -> Vec<News> {
        let room = |l: Light| l.now < l.max && by_part > 0. || l.now > l.min && by_part < 0.;
        if !self.all.iter().any(|d| room(d.light)) {
            return self.show_all(show);
        }
        let aims: Vec<_> = self.all.iter().map(|d| (d.id.clone(), d.light.at(d.light.part() + by_part + d.lost), d.light.part() + by_part + d.lost)).collect();
        let mut news = Vec::new();
        for (id, value, aim) in aims {
            news.extend(self.set(&id, value, by, show));
            if let Some(display) = self.all.iter_mut().find(|d| d.id == id) {
                display.lost = aim - display.light.part();
            }
        }
        news
    }

    /// The first screen that can still go there decides how far.
    pub fn press(&mut self, press: Press, by: &By, show: bool) -> Vec<News> {
        let step = self.all.iter().map(|d| (d.light, d.light.after(press))).find(|(l, then)| *then != l.now);
        match step {
            Some((light, then)) => self.change(light.part_of(then) - light.part(), by, show),
            None => self.show_all(show),
        }
    }

    pub fn dim(&mut self, to: Option<f64>) { self.dimmed = to; }

    /// Name, brightness and dimming of those that the compositor has to adjust. The others are as they should be.
    pub fn wrong(&self, seen: &[&Screen]) -> Vec<(String, u32, u32)> {
        let dimming = self.dimmed.map_or(FULL, |d| (d.clamp(0., 1.) * f64::from(FULL)).round() as u32);
        let should = |d: &Display| (d.id.clone(), d.light.now.max(0) as u32, dimming);
        self.all.iter().map(should).filter(|(id, brightness, dimming)| seen.iter().any(|s| s.name == *id && (s.brightness, s.dimming) != (*brightness, *dimming))).collect()
    }
}

/// What people call it.
pub fn label(screen: &Screen, built_in: &str) -> String {
    if screen.built_in() {
        return built_in.into();
    }
    let words = [&screen.maker, &screen.model].into_iter().flatten().flat_map(|w| w.split_whitespace()).collect::<Vec<_>>().join(" ");
    if words.is_empty() { screen.name.clone() } else { words }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, brightness: u32) -> Screen { Screen { name: name.into(), enabled: true, adjustable: true, brightness, dimming: FULL, ..Screen::default() } }

    fn now(screens: &Screens) -> Vec<i32> { screens.all.iter().map(|d| d.light.now).collect() }

    #[test]
    fn they_come_and_go() {
        let (mut screens, me) = (Screens::default(), By::default());
        let (inside, outside) = (screen("eDP-1", 5000), Screen { maker: Some("Dell Inc.".into()), model: Some("U27".into()), ..screen("DP-2", 8000) });
        assert_eq!(screens.update(&[&inside], "Built-in", false), [News::Added("eDP-1".into()), News::List]);
        assert_eq!(screens.update(&[&inside], "Built-in", false), []);
        assert_eq!(screens.update(&[&outside, &inside], "Built-in", false), [News::Added("DP-2".into()), News::List]);
        assert_eq!(screens.all.iter().map(|d| &*d.label).collect::<Vec<_>>(), ["Dell Inc. U27", "Built-in"]);
        assert_eq!(screens.update(&[&inside, &outside], "Built-in", false), [News::List], "another one is the main one");
        let off = Screen { enabled: false, ..outside.clone() };
        assert_eq!(screens.update(&[&inside, &off], "Built-in", false), [News::Removed("DP-2".into()), News::List]);
        assert_eq!(screens.set("DP-2", 1, &me, true), None);
    }

    #[test]
    fn somebody_else_changes_it() {
        let (mut screens, me) = (Screens::default(), (":1.7".to_owned(), "slider".to_owned()));
        let (a, b) = (screen("eDP-1", 5000), screen("eDP-1", 6000));
        screens.update(&[&a], "", false);
        let light = Light::screen(6000, 0, 10_000);
        assert_eq!(screens.set("eDP-1", 6000, &me, true), Some(News::Changed { id: "eDP-1".into(), light, by: me.clone(), show: true }));
        assert_eq!(screens.wrong(&[&a]), [("eDP-1".to_owned(), 6000, FULL)]);
        assert_eq!((screens.update(&[&a], "", true), now(&screens)), (vec![], vec![6000]), "ours is still under way");
        assert_eq!((screens.update(&[&b], "", false), screens.wrong(&[&b])), (vec![], vec![]));
        assert_eq!(screens.update(&[&a], "", false), [News::Changed { id: "eDP-1".into(), light: Light::screen(5000, 0, 10_000), by: By::default(), show: false }]);
        assert_eq!((screens.set("eDP-1", 5000, &me, true).is_some(), screens.set("eDP-1", 5000, &me, false)), (true, None));
        screens.set("eDP-1", 99_999, &me, false);
        assert_eq!(now(&screens), [10_000]);
        screens.dim(Some(0.3));
        assert_eq!(screens.wrong(&[&a]), [("eDP-1".to_owned(), 10_000, 3000)]);
    }

    #[test]
    fn another_one_on_the_same_socket() {
        let (mut screens, me) = (Screens::default(), By::default());
        let named = |model: &str, brightness| Screen { model: Some(model.into()), ..screen("DP-1", brightness) };
        screens.update(&[&named("Old", 5000)], "", false);
        screens.set("DP-1", 6000, &me, false);
        screens.update(&[&named("Old", 5000)], "", true);
        assert_eq!(now(&screens), [6000], "the change is still under way");
        screens.update(&[&named("New", 8000)], "", true);
        assert_eq!(now(&screens), [8000]);
        // Some can be brighter than bright, for films.
        screens.update(&[&named("New", 14_000)], "", false);
        assert_eq!(now(&screens), [10_000]);
    }

    #[test]
    fn together() {
        let (mut screens, me) = (Screens::default(), By::default());
        screens.update(&[&screen("eDP-1", 9800), &screen("DP-2", 5000)], "", false);
        screens.press(Press::Up, &me, true);
        assert_eq!(now(&screens), [10_000, 5200], "as far as the first one can go");
        screens.press(Press::Up, &me, true);
        assert_eq!(now(&screens), [10_000, 5500], "then the next one decides");
        // The first one remembers how far it would have gone, so that both keep their distance.
        screens.press(Press::Down, &me, true);
        assert_eq!(now(&screens), [9800, 5000]);
        for _ in 0..3 {
            screens.change(-0.333_333, &me, false);
        }
        screens.change(1. - 0.000_001, &me, false);
        assert_eq!(now(&screens), [9800, 5000], "nothing gets lost by rounding");
        screens.change(-2., &me, false);
        assert_eq!(screens.press(Press::Down, &me, true).len(), 2, "shows that it's the end");
        assert_eq!(screens.press(Press::Down, &me, false), []);
    }
}
