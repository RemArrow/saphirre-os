// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the portal and its window (crates/portal-window) tell each other, one line of JSON each. The window is a program of
//! its own, so that nothing of Qt has to stay in memory while nobody asks for anything.
pub mod camera;

use saphirre_kde::key_names::Steps;
use serde::{Deserialize, Serialize};

/// Where the window is, next to the portal
pub const WINDOW: &str = "portal-window";

/// A question. All texts are in the user's language, and nothing in them is formatting.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Ask {
    pub title: String,
    /// The question itself
    pub text: String,
    /// What else there is to know, if anything
    pub more: String,
    pub icon: String,
    /// The ID of the program that asks. Unlike its name, it can't choose that. Without one, this warns people.
    pub program: String,
    /// The window that this one belongs to, the way the portal's front half says it
    pub parent: String,
    pub modal: bool,
    /// What the buttons say, if that isn't the usual
    pub yes: String,
    pub no: String,
    pub what: What,
}

/// What is in the window, apart from the question
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    #[default]
    Nothing,
    /// If the picture isn't on this computer, there is only its address: nothing is loaded before somebody agrees.
    Picture { address: String, is_here: bool },
    Launcher(Launcher),
    Choices { body: String, choices: Vec<Choice> },
    /// The one in front of the computer, with the address of a picture
    Person { name: String, login: String, picture: String },
    /// What they are called, and who made them. People can take some off the list.
    Devices { devices: Vec<(String, String)> },
    Programs(Programs),
    Shot(Shot),
    Shortcuts(Shortcuts),
    /// No window at all: it starts the program for mail.
    Mail(Mail),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Launcher {
    pub name: String,
    /// The picture itself, as an address
    pub picture: String,
    /// The website, if it's for one
    pub address: String,
    /// What people may change
    pub can_rename: bool,
    pub can_change_icon: bool,
    /// Next to the name, and on the button that lets people change something
    pub label: String,
    pub change: String,
}

/// Something to tick, or to pick one of several
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    /// IDs and what they are called. Without any, it's something to tick: "true" or "false".
    pub all: Vec<(String, String)>,
    pub chosen: String,
}

/// "Open with": the window finds the programs itself. `mark` is what is below the name of one.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Programs {
    /// The IDs of those that fit. Without any, those for this kind of file.
    pub choices: Vec<String>,
    /// The kind of file, if it is known
    pub opens: String,
    /// The one that somebody has picked before
    pub last: String,
    pub usual_mark: String,
    pub last_mark: String,
    pub remember: String,
    pub all: String,
    pub more: String,
    pub no_match: String,
    pub nothing: String,
}

/// A picture of the screen, which people take and see before they agree. These are the texts for that.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Shot {
    pub mode: String,
    pub area: String,
    pub areas: Vec<String>,
    pub delay: String,
    /// For each number of seconds
    pub delays: Vec<String>,
    pub content: String,
    pub pointer: String,
    pub borders: String,
    pub take: String,
    /// Where the window puts its pictures
    pub folder: String,
}

/// Keys that a program would like to have everywhere. People can choose other ones.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Shortcuts {
    /// What each does, and the keys in the words of the program
    pub all: Vec<(String, String)>,
    /// What the settings call the program, if it has other keys already
    pub program: String,
    pub others: String,
    pub others_hint: String,
    /// When keys mean something already: an action of a program, a usual one, or several of these
    pub taken: String,
    pub usual: String,
    pub several: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Mail {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    /// Paths
    pub files: Vec<String>,
    /// Lets the program come to the front
    pub token: String,
}

/// The window is gone after this. If it goes without a word, something is wrong with it.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Reply {
    pub yes: bool,
    /// For each choice
    pub choices: Vec<String>,
    /// Which devices are still on the list
    pub kept: Vec<usize>,
    pub name: String,
    /// The file of an icon that somebody has picked, or that stands for a missing picture
    pub icon: String,
    /// Which one in the folder for pictures of the screen people have seen last
    pub picture: String,
    /// With this, a program that starts can put its window in front of the others.
    pub token: String,
    /// For each shortcut, the keys that somebody has chosen, and those that the program wanted
    pub keys: Vec<Steps>,
    pub usual: Vec<Steps>,
}
