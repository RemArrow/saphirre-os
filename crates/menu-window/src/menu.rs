// SPDX-FileCopyrightText: 2009 Canonical
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What a program says about its menu, in the words of our window.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zbus::zvariant::{OwnedValue, Type, Value};

/// As it comes over the bus: a number, properties, and what is inside.
#[derive(Debug, Deserialize, Type)]
pub struct Layout(i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Plain,
    Line,
    Menu,
    Check,
    Radio,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: i32,
    pub kind: Kind,
    pub text: String,
    pub enabled: bool,
    pub visible: bool,
    pub checked: bool,
    pub icon: String,
    /// A picture, for programs that bring their own.
    #[serde(skip)]
    pub picture: Vec<u8>,
    pub shortcut: String,
    /// What is in its menu, as far as that is known already.
    pub items: Vec<Item>,
}

/// The letter after `_` is the one to press. Qt has `&` for that.
fn label(text: &str) -> String {
    let (mut out, mut found) = (String::new(), false);
    let mut all = text.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '_' if all.next_if_eq(&'_').is_some() => out.push('_'),
            '_' if !found && all.peek().is_some() => {
                found = true;
                out.push('&');
            }
            '_' => {}
            '&' => out += "&&",
            c => out.push(c),
        }
    }
    out
}

fn shortcut(presses: &[Vec<String>]) -> String {
    let key = |k: &String| match &**k {
        "Control" => "Ctrl".into(),
        "Super" => "Meta".into(),
        "plus" => "+".into(),
        "minus" => "-".into(),
        other => other.to_owned(),
    };
    presses.iter().map(|keys| keys.iter().map(key).collect::<Vec<String>>().join("+")).collect::<Vec<_>>().join(", ")
}

impl From<Layout> for Item {
    fn from(Layout(id, mut about, inside): Layout) -> Self {
        fn take<T: TryFrom<OwnedValue>>(about: &mut HashMap<String, OwnedValue>, key: &str) -> Option<T> { about.remove(key).and_then(|v| v.try_into().ok()) }
        let text = |about: &mut _, key| take::<String>(about, key).unwrap_or_default();
        let toggle = text(&mut about, "toggle-type");
        let kind = if text(&mut about, "type") == "separator" {
            Kind::Line
        } else if text(&mut about, "children-display") == "submenu" {
            Kind::Menu
        } else {
            match &*toggle {
                "" => Kind::Plain,
                "radio" => Kind::Radio,
                _ => Kind::Check,
            }
        };
        let presses = about.remove("shortcut").and_then(|v| <Vec<Vec<String>>>::try_from(v).ok());
        Self {
            id,
            kind,
            text: label(&text(&mut about, "label")),
            enabled: take(&mut about, "enabled").unwrap_or(true),
            visible: take(&mut about, "visible").unwrap_or(true),
            checked: take(&mut about, "toggle-state") == Some(1),
            icon: text(&mut about, "icon-name"),
            picture: take(&mut about, "icon-data").unwrap_or_default(),
            shortcut: shortcut(&presses.unwrap_or_default()),
            items: inside.into_iter().filter_map(|v| layout(&v)).map(Self::from).collect(),
        }
    }
}

/// What is inside comes wrapped up.
fn layout(value: &Value<'_>) -> Option<Layout> {
    if let Value::Value(inner) = value {
        return layout(inner);
    }
    let Value::Structure(all) = value else { return None };
    let [id, about, inside] = all.fields() else { return None };
    let Value::Array(inside) = inside else { return None };
    Some(Layout(id.try_into().ok()?, about.try_clone().ok()?.try_into().ok()?, inside.iter().filter_map(|v| v.try_to_owned().ok()).collect()))
}

impl Item {
    /// Whether there is anything to see in it.
    pub fn is_empty(&self) -> bool { !self.items.iter().any(|i| i.visible && i.kind != Kind::Line) }

    pub fn find(&mut self, id: i32) -> Option<&mut Self> {
        if self.id == id {
            return Some(self);
        }
        self.items.iter_mut().find_map(|i| i.find(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::serialized::Context;
    use zbus::zvariant::{LE, to_bytes};

    type Raw = (i32, HashMap<&'static str, Value<'static>>, Vec<Value<'static>>);

    fn sent(raw: &Raw) -> Item {
        let bytes = to_bytes(Context::new_dbus(LE, 0), raw).unwrap();
        Item::from(bytes.deserialize::<Layout>().unwrap().0)
    }

    #[test]
    fn labels() {
        let all = ["_File", "Save _As…", "a__b", "R&D", "_a_b", "end_", "__", "_", ""].map(label);
        assert_eq!(all, ["&File", "Save &As…", "a_b", "R&&D", "&ab", "end", "_", "", ""]);
    }

    #[test]
    fn shortcuts() {
        let keys = |all: &[&[&str]]| shortcut(&all.iter().map(|k| k.iter().map(|k| (*k).into()).collect()).collect::<Vec<_>>());
        assert_eq!(keys(&[&["Control", "Shift", "S"]]), "Ctrl+Shift+S");
        assert_eq!(keys(&[&["Control", "K"], &["Super", "plus"]]), "Ctrl+K, Meta++");
        assert_eq!(keys(&[&["Alt", "minus"], &["F4"]]), "Alt+-, F4");
        assert_eq!(keys(&[]), "");
    }

    #[test]
    fn layouts() {
        let line: Raw = (3, HashMap::from([("type", "separator".into())]), vec![]);
        let save: Raw = (2, HashMap::from([("label", "_Save".into()), ("enabled", false.into()), ("icon-name", "document-save".into()), ("shortcut", vec![vec!["Control", "S"]].into())]), vec![]);
        let wrap: Raw = (4, HashMap::from([("label", "Wrap".into()), ("toggle-type", "checkmark".into()), ("toggle-state", 1.into()), ("visible", false.into())]), vec![]);
        let file: Raw = (1, HashMap::from([("label", "_File".into()), ("children-display", "submenu".into())]), vec![Value::new(save), Value::new(line), Value::new(wrap)]);
        let mut all = sent(&(0, HashMap::new(), vec![Value::new(file)]));
        let item = |id, text: &str| Item { id, text: text.into(), enabled: true, visible: true, ..Item::default() };
        let inside = vec![
            Item { enabled: false, icon: "document-save".into(), shortcut: "Ctrl+S".into(), ..item(2, "&Save") },
            Item { kind: Kind::Line, ..item(3, "") },
            Item { kind: Kind::Check, checked: true, visible: false, ..item(4, "Wrap") },
        ];
        assert_eq!(all, Item { items: vec![Item { kind: Kind::Menu, items: inside, ..item(1, "&File") }], ..item(0, "") });
        assert_eq!(all.find(4).map(|i| i.text.clone()).as_deref(), Some("Wrap"));
        assert!(all.find(5).is_none() && !all.is_empty() && all.find(4).unwrap().is_empty());
        let only_lines = Item { items: vec![Item { kind: Kind::Line, ..item(3, "") }], ..item(1, "") };
        assert!(only_lines.is_empty());
    }

    #[test]
    fn nonsense() {
        let odd: Raw = (1, HashMap::from([("label", 5.into()), ("enabled", "no".into()), ("shortcut", "Ctrl".into())]), vec!["x".into(), Value::new((1, 2))]);
        assert_eq!(sent(&odd), Item { id: 1, enabled: true, visible: true, ..Item::default() });
    }
}
