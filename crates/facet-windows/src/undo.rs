// SPDX-FileCopyrightText: 2026 Kai Uwe Broulik <kde@broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later

//! Somebody has made a window cover the whole screen or has taken away its border, and the mouse can't undo that. We say
//! which keys can, and undo it if it wasn't meant.
use crate::ask::{Ask, Button, Paragraph};
use crate::words::Words;
use anyhow::Result;
use saphirre_kde::config::Config;
use saphirre_kde::text::{Texts, fill};

pub const NAME: &str = "kwin_dialog_helper";
pub const OPTIONS: [&str; 3] = ["wid", "timestamp", "message"];
/// The compositor does it when we end like this.
pub const UNDO: u8 = 2;

pub struct Message {
    /// What the compositor calls the keys that undo it
    action: &'static str,
    /// With these keys, with the keys for the window's menu, and without any
    texts: [&'static str; 3],
    context: &'static str,
    undo: &'static str,
    icon: &'static str,
}

const MENU: &str = "Window Operations Menu";
const FULL: Message = Message {
    action: "Window Fullscreen",
    texts: [
        "You have selected to show a window in fullscreen mode.\nIf the application itself does not have an option to turn the fullscreen mode off you will not be able to disable it again using the mouse: use the %1 keyboard shortcut instead.",
        "You have selected to show a window in fullscreen mode.\nIf the application itself does not have an option to turn the fullscreen mode off you will not be able to disable it again using the mouse: use the window menu instead, activated using the %1 keyboard shortcut.",
        "You have selected to show a window in fullscreen mode.\nIf the application itself does not have an option to turn the fullscreen mode off you will not be able to disable it again using the mouse.",
    ],
    context: "@action:button Un-fullscreen",
    undo: "Undo Fullscreen",
    icon: "view-restore",
};
const BORDER: Message = Message {
    action: "Window No Border",
    texts: [
        "You have selected to show a window without its border.\nWithout the border, you will not be able to enable the border again using the mouse: use the %1 keyboard shortcut instead.",
        "You have selected to show a window without its border.\nWithout the border, you will not be able to enable the border again using the mouse: use the window menu instead, activated using the %1 keyboard shortcut.",
        "You have selected to show a window without its border.\nWithout the border, you will not be able to enable the border again using the mouse.",
    ],
    context: "@action:button",
    undo: "Restore Border",
    icon: "edit-undo",
};

pub fn message(words: &Words) -> Option<&'static Message> {
    match words.get("message")? {
        "fullscreen" => Some(&FULL),
        "noborder" => Some(&BORDER),
        _ => None,
    }
}

/// `keys` says what to press for something that the compositor can do, or nothing.
pub fn ask(message: &Message, texts: &Texts, ok: String, keys: impl Fn(&str) -> String) -> Ask {
    let [own, menu] = [message.action, MENU].map(|a| Some(keys(a)).filter(|k| !k.is_empty()));
    let text = match (own, menu) {
        (Some(keys), _) => fill(&texts.get("", message.texts[0]), &[&keys]),
        (_, Some(keys)) => fill(&texts.get("", message.texts[1]), &[&keys]),
        _ => texts.get("", message.texts[2]),
    };
    Ask {
        name: texts.get("", "Window Manager"),
        // Qt takes the name then.
        title: String::new(),
        icon: "kwin".into(),
        has_warning: false,
        text: text.lines().map(|l| Paragraph { text: l.into(), is_strong: false }).collect(),
        details: String::new(),
        facts: Vec::new(),
        remember: texts.get("", "Do not show again"),
        buttons: [Button { text: ok, icon: "dialog-ok".into(), is_usual: true }, Button { text: texts.get(message.context, message.undo), icon: message.icon.into(), is_usual: false }],
        busy: String::new(),
    }
}

/// The compositor looks here before it starts us.
pub fn never_again() -> Result<()> {
    let mut settings = Config::open("kwin_dialogsrc");
    settings.set("Notification Messages", "altf3warning", &true);
    settings.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_the_keys() {
        let words = |what: &str| Words::read(&["--message".into(), what.into()], &OPTIONS).unwrap();
        assert!(message(&words("other")).is_none());
        for (what, own) in [("fullscreen", "Window Fullscreen"), ("noborder", "Window No Border")] {
            let message = message(&words(what)).unwrap();
            let text = |all: &[&str]| {
                let ask = ask(message, &Texts::default(), "OK".into(), |a| if all.contains(&a) { format!("<{a}>") } else { String::new() });
                assert!(ask.text.len() == 2 && ask.buttons[0].is_usual && !ask.buttons[1].is_usual);
                ask.text[1].text.clone()
            };
            assert!(text(&[own, MENU]).ends_with(&format!("use the <{own}> keyboard shortcut instead.")));
            assert!(text(&[MENU]).ends_with("use the window menu instead, activated using the <Window Operations Menu> keyboard shortcut."));
            assert!(text(&[]).ends_with("using the mouse."));
        }
    }
}
