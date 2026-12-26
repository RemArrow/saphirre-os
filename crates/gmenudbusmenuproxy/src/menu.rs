// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later

//! What a GTK program says about its menus (org.gtk.Menus) and what can be done (org.gtk.Actions), and the same in the
//! panel's words (com.canonical.dbusmenu).
//!
//! GTK's menus come in groups: one for each menu that opens. A group has numbered sections, and a section's items can
//! say "here comes that section" or "this opens that menu". For the panel, each item has one number made of all three.
use crate::icons::icon;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use zbus::zvariant::{OwnedValue, Signature, Value};

pub type Item = HashMap<String, OwnedValue>;
/// Group, section, items.
pub type Section = (u32, u32, Vec<Item>);
/// Group, section, position, how many go away, what comes there.
pub type Change = (u32, u32, u32, u32, Vec<Item>);
/// Enabled, what it takes, state.
pub type Action = (bool, Signature, Vec<OwnedValue>);
pub type Properties = HashMap<&'static str, Value<'static>>;
/// Number, properties, children (each the same again).
pub type Entry = (i32, Properties, Vec<Value<'static>>);

/// Menus don't go deeper than this. Broken ones could go in circles.
const DEPTH: usize = 8;

/// A group and a section in it.
type Place = (u32, u32);

fn number((group, section): Place, index: usize) -> i32 { (group * 1_000_000 + section * 1000) as i32 + index as i32 }

pub fn place(number: i32) -> (Place, usize) {
    let number = number.max(0) as u32;
    ((number / 1_000_000, number / 1000 % 1000), (number % 1000) as usize)
}

fn text<'a>(item: &'a Item, key: &str) -> &'a str { item.get(key).and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default() }

fn link(item: &Item, key: &str) -> Option<Place> { item.get(key)?.try_clone().ok()?.try_into().ok() }

pub fn action_name(item: &Item) -> &str { Some(text(item, "action")).filter(|a| !a.is_empty()).unwrap_or_else(|| text(item, "submenu-action")) }

/// "<Primary><Shift>s"
fn shortcut(keys: &str) -> Option<Vec<String>> {
    let mut keys = keys.to_owned();
    let mut all = Vec::new();
    for (name, words) in [("Control", &["<Primary>", "<Control>"][..]), ("Shift", &["<Shift>"]), ("Alt", &["<Alt>"]), ("Super", &["<Super>"])] {
        if words.iter().any(|w| keys.contains(w)) {
            all.push(name.into());
            for word in words {
                keys = keys.replace(word, "");
            }
        }
    }
    (!keys.is_empty()).then(|| {
        all.push(keys);
        all
    })
}

/// All actions of a window, by their full name.
#[derive(Default)]
pub struct Actions(pub BTreeMap<String, Action>);

impl Actions {
    /// The names of those that are different now.
    pub fn change(&mut self, start: &str, removed: Vec<String>, enabled: HashMap<String, bool>, states: HashMap<String, OwnedValue>, added: HashMap<String, Action>) -> BTreeSet<String> {
        let mut dirty = BTreeSet::new();
        let name = |action: &str| format!("{start}{action}");
        for action in removed {
            if self.0.remove(&name(&action)).is_some() {
                dirty.insert(name(&action));
            }
        }
        for (action, now) in enabled {
            if let Some((enabled, ..)) = self.0.get_mut(&name(&action)) && *enabled != now {
                *enabled = now;
                dirty.insert(name(&action));
            }
        }
        for (action, now) in states {
            if let Some((_, _, state)) = self.0.get_mut(&name(&action)) && state.first() != Some(&now) {
                *state = vec![now];
                dirty.insert(name(&action));
            }
        }
        for (action, now) in added {
            dirty.insert(name(&action));
            self.0.insert(name(&action), now);
        }
        dirty
    }

    /// How the panel shows an item.
    pub fn properties(&self, item: &Item) -> Properties {
        let mut all = Properties::from([("label", text(item, "label").to_owned().into())]);
        if item.contains_key(":section") {
            all.insert("type", "separator".into());
        }
        let menu = item.contains_key(":submenu");
        if menu {
            all.insert("children-display", "submenu".into());
        }
        if let Some(keys) = shortcut(text(item, "accel")) {
            all.insert("shortcut", vec![keys].into());
        }
        let name = action_name(item);
        let action = self.0.get(name);
        // An item without an action is fine. One with an action that doesn't exist can't do anything.
        let missing = !name.is_empty() && action.is_none();
        let enabled = !missing && action.is_none_or(|(enabled, ..)| *enabled);
        all.insert("enabled", enabled.into());
        let hidden = match text(item, "hidden-when") {
            "action-disabled" => !enabled,
            "action-missing" => missing,
            _ => false,
        };
        all.insert("visible", (!hidden).into());
        if let Some(icon) = icon(name) {
            all.insert("icon-name", icon.into());
        }
        if let Some((_, _, state)) = action && let [state] = &state[..] && !menu {
            let on = match &**state {
                Value::Bool(on) => Some(("checkbox", *on)),
                Value::Str(_) => Some(("radio", item.get("target") == Some(state))),
                _ => None,
            };
            if let Some((kind, on)) = on {
                all.insert("toggle-type", kind.into());
                all.insert("toggle-state", i32::from(on).into());
            }
        }
        all
    }
}

/// What the panel has to hear about.
#[derive(Debug, Default, PartialEq)]
pub struct News {
    /// Items that look different.
    pub items: BTreeSet<i32>,
    /// Menus with other items than before.
    pub menus: BTreeSet<i32>,
    /// Groups that the program talks about, but that we don't know.
    pub unknown: BTreeSet<u32>,
}

#[derive(Default)]
pub struct Menu {
    pub sections: BTreeMap<Place, Vec<Item>>,
    /// The program tells us about changes in these.
    pub groups: BTreeSet<u32>,
}

impl Menu {
    pub fn add(&mut self, group: u32, sections: Vec<Section>) {
        self.groups.insert(group);
        self.sections.retain(|(g, _), _| *g != group);
        self.sections.extend(sections.into_iter().map(|(group, section, items)| ((group, section), items)));
    }

    pub fn item(&self, id: i32) -> Option<&Item> {
        let (place, index) = place(id);
        self.sections.get(&place)?.get(index.checked_sub(1)?)
    }

    pub fn change(&mut self, changes: Vec<Change>) -> News {
        let mut news = News::default();
        let mut dirty = BTreeSet::new();
        for (group, section, at, removed, new) in changes {
            if !self.groups.contains(&group) {
                news.unknown.insert(group);
                continue;
            }
            let place = (group, section);
            let items = self.sections.entry(place).or_default();
            let from = (at as usize).min(items.len());
            let to = from.saturating_add(removed as usize).min(items.len());
            // LibreOffice puts new items in place of the old ones all the time, to change a text.
            let same = to - from == new.len() && items[from..to].iter().zip(&new).all(|(a, b)| [":section", ":submenu"].iter().all(|l| a.get(*l) == b.get(*l)));
            if same {
                news.items.extend((from..to).map(|i| number(place, i + 1)));
            } else {
                dirty.insert(place);
            }
            items.splice(from..to, new);
        }
        for place in dirty {
            news.menus.extend(self.openers(place));
        }
        news
    }

    /// The items that open a menu with this section in it.
    pub fn openers(&self, place: Place) -> BTreeSet<i32> {
        let mut places = BTreeSet::from([place]);
        // Sections can be in sections.
        for _ in 0..DEPTH {
            let more: Vec<_> = self.sections.iter().filter(|(_, items)| items.iter().any(|i| link(i, ":section").is_some_and(|s| places.contains(&s)))).map(|(p, _)| *p).collect();
            places.extend(more);
        }
        let mut all: BTreeSet<_> = places.contains(&(0, 0)).then_some(0).into_iter().collect();
        for (at, items) in &self.sections {
            all.extend(items.iter().enumerate().filter(|(_, i)| link(i, ":submenu").is_some_and(|m| places.contains(&m))).map(|(i, _)| number(*at, i + 1)));
        }
        all
    }

    /// Items that do one of these.
    pub fn with(&self, actions: &BTreeSet<String>) -> BTreeSet<i32> {
        self.sections.iter().flat_map(|(place, items)| items.iter().enumerate().filter(|(_, item)| actions.contains(action_name(item))).map(|(i, _)| number(*place, i + 1))).collect()
    }

    /// The group that is needed to show this menu.
    pub fn needs(&self, id: i32) -> u32 { self.opened(id).map_or(place(id).0.0, |(group, _)| group) }

    /// The place of a menu: its own, or the one that an item opens.
    fn opened(&self, id: i32) -> Option<Place> {
        match place(id) {
            (place, 0) => Some(place),
            _ => link(self.item(id)?, ":submenu"),
        }
    }

    pub fn layout(&self, id: i32, actions: &Actions) -> Option<Entry> {
        let place = self.opened(id)?;
        self.sections.get(&place)?;
        let mut children = Vec::new();
        self.fill(place, actions, &mut children, DEPTH);
        Some((id, Properties::from([("children-display", "submenu".into())]), children))
    }

    fn fill(&self, mut place: Place, actions: &Actions, children: &mut Vec<Value<'static>>, depth: usize) {
        // Nothing but another section: one line between them is enough.
        for _ in 0..DEPTH {
            let Some([only]) = self.sections.get(&place).map(|i| &i[..]) else { break };
            let Some(next) = link(only, ":section").filter(|_| depth < DEPTH) else { break };
            place = next;
        }
        for (i, item) in self.sections.get(&place).into_iter().flatten().enumerate() {
            let entry: Entry = (number(place, i + 1), actions.properties(item), Vec::new());
            children.push(entry.into());
            if let Some(section) = link(item, ":section") && depth > 0 {
                self.fill(section, actions, children, depth - 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(properties: &[(&str, Value<'_>)]) -> Item { properties.iter().map(|(k, v)| ((*k).into(), v.try_to_owned().unwrap())).collect() }

    fn named(label: &str, action: &str) -> Item { item(&[("label", label.into()), ("action", action.into())]) }

    fn numbers(entry: &Entry) -> Vec<i32> {
        entry.2.iter().map(|c| i32::try_from(&c.downcast_ref::<&zbus::zvariant::Structure<'_>>().unwrap().fields()[0]).unwrap()).collect()
    }

    /// File, with a section of its own for Quit, which is one deeper than it needs to be.
    fn example() -> Menu {
        let mut menu = Menu::default();
        menu.add(0, vec![(0, 0, vec![item(&[("label", "_File".into()), (":submenu", (1u32, 0u32).into())])])]);
        menu.add(1, vec![
            (1, 0, vec![named("_Open", "win.open"), item(&[(":section", (1u32, 1u32).into())]), item(&[(":section", (1u32, 3u32).into())])]),
            (1, 1, vec![item(&[(":section", (1u32, 2u32).into())])]),
            (1, 2, vec![named("_Quit", "app.quit")]),
            (1, 3, vec![named("One", "app.size"), item(&[(":section", (1u32, 2u32).into())])]),
        ]);
        menu
    }

    #[test]
    fn layout() {
        let (menu, actions) = (example(), Actions::default());
        assert_eq!(menu.needs(0), 0);
        assert_eq!(menu.needs(1), 1);
        assert_eq!(menu.needs(7_000_000), 7);
        assert_eq!(numbers(&menu.layout(0, &actions).unwrap()), [1]);
        let file = menu.layout(1, &actions).unwrap();
        assert_eq!(file.0, 1);
        assert_eq!(numbers(&file), [1_000_001, 1_000_002, 1_002_001, 1_000_003, 1_003_001, 1_003_002, 1_002_001]);
        assert_eq!(numbers(&menu.layout(1_000_000, &actions).unwrap()), numbers(&file));
        assert!(menu.layout(1_000_001, &actions).is_none() && menu.layout(2, &actions).is_none() && menu.layout(-4, &actions).is_some());
    }

    #[test]
    fn circles() {
        let mut menu = Menu::default();
        let to = |n: u32| item(&[(":section", (0u32, n).into())]);
        menu.add(0, vec![(0, 0, vec![to(1)]), (0, 1, vec![to(1)]), (0, 2, vec![to(2), named("x", "y")])]);
        assert!(!numbers(&menu.layout(0, &Actions::default()).unwrap()).is_empty());
        assert!(menu.layout(2000, &Actions::default()).unwrap().2.len() < 100);
        assert!(menu.openers((0, 1)).contains(&0));
    }

    #[test]
    fn changes() {
        let mut menu = example();
        // Another text for "Quit".
        let news = menu.change(vec![(1, 2, 0, 1, vec![named("_Close", "app.quit")])]);
        assert_eq!(news, News { items: [1_002_001].into(), ..News::default() });
        assert_eq!(menu.change(vec![(1, 2, 0, 1, vec![named("_Close", "app.x")])]).items, [1_002_001].into());
        menu.change(vec![(1, 2, 0, 1, vec![named("_Close", "app.quit")])]);
        // One more item next to it: "File" is different now.
        let news = menu.change(vec![(1, 2, 1, 0, vec![named("Help", "app.help")]), (4, 0, 0, 0, vec![named("x", "y")])]);
        assert_eq!(news, News { menus: [1].into(), unknown: [4].into(), ..News::default() });
        assert_eq!(text(menu.item(1_002_002).unwrap(), "label"), "Help");
        // Something that can't be right.
        assert_eq!(menu.change(vec![(0, 0, 9, 9, vec![named("View", "")])]).menus, [0].into());
        assert_eq!(numbers(&menu.layout(0, &Actions::default()).unwrap()), [1, 2]);
        assert_eq!(menu.with(&["app.quit".to_owned()].into()), [1_002_001].into());
    }

    #[test]
    fn looks() {
        let mut actions = Actions::default();
        let none = || Signature::Unit;
        let state = |v: Value<'_>| vec![v.try_to_owned().unwrap()];
        let new = HashMap::from([("quit".to_owned(), (true, none(), vec![])), ("bold".to_owned(), (true, none(), state(true.into()))), ("size".to_owned(), (false, Signature::Str, state("big".into())))]);
        assert_eq!(actions.change("app.", vec![], HashMap::new(), HashMap::new(), new).len(), 3);
        let look = |a: &Actions, i: &Item, key: &str| a.properties(i).get(key).map(|v| v.try_clone().unwrap());
        let quit = item(&[("label", "_Quit".into()), ("action", "app.quit".into()), ("accel", "<Primary><Shift>q".into())]);
        assert_eq!(look(&actions, &quit, "shortcut"), Some(vec![vec!["Control".to_owned(), "Shift".into(), "q".into()]].into()));
        assert_eq!(look(&actions, &quit, "icon-name"), Some("application-exit".into()));
        assert_eq!(look(&actions, &quit, "toggle-type"), None);
        assert_eq!(look(&actions, &named("Bold", "app.bold"), "toggle-state"), Some(1.into()));
        let big = item(&[("action", "app.size".into()), ("target", "big".into()), ("hidden-when", "action-disabled".into())]);
        assert_eq!((look(&actions, &big, "toggle-state"), look(&actions, &big, "visible")), (Some(1.into()), Some(false.into())));
        assert_eq!(look(&actions, &named("?", "app.missing"), "enabled"), Some(false.into()));
        assert_eq!(look(&actions, &named("Text", ""), "enabled"), Some(true.into()));
        // The same again is no news.
        let dirty = actions.change("app.", vec!["missing".into()], [("quit".into(), true), ("bold".into(), false)].into(), [("size".into(), Value::from("big").try_to_owned().unwrap())].into(), HashMap::new());
        assert_eq!(dirty, ["app.bold".to_owned()].into());
    }
}
