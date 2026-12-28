// SPDX-FileCopyrightText: 2001 Red Hat, Inc.
// SPDX-FileCopyrightText: 2001 Luís Pedro Coelho <luis_pedro@netcabo.pt>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kreadconfig6` and `kwriteconfig6`: settings for scripts.
use crate::file_url;
use crate::options::{End, Given, HELP, Tool, flag, with};
use saphirre_kde::config::{Config, INSIDE, expanded, from_home, system_folders, user_folder};
use saphirre_kde::qt;
use saphirre_kde::say::{self, News};
use std::env;
use std::path::Path;

const FILE: crate::options::Option = with(&["file"], "Use <file> instead of global config", "file", "");
const GROUP: crate::options::Option = with(&["group"], "Group to look in. Use \"<default>\" for the root group, or use repeatedly for nested groups.", "group", "KDE");
const KEY: crate::options::Option = with(&["key"], "Key to look for", "key", "");

pub const READ: Tool = Tool {
    options: &[
        HELP[0],
        HELP[1],
        FILE,
        GROUP,
        KEY,
        with(&["default"], "Default value", "value", ""),
        with(&["type"], "Type of variable", "type", ""),
        flag(&["dump"], "Dump all entries"),
        flag(&["dump-defaults"], "Dump default values of all entries"),
        flag(&["include-globals"], "Include globals; by default, the global config files are not read if a file is specified"),
    ],
    ..Tool::NONE
};

pub const WRITE: Tool = Tool {
    options: &[
        HELP[0],
        HELP[1],
        FILE,
        GROUP,
        KEY,
        with(&["type"], "Type of variable. Use \"bool\" for a boolean, otherwise it is treated as a string", "type", ""),
        flag(&["delete"], "Delete the designated key if enabled"),
        flag(&["notify"], "Notify applications of the change"),
    ],
    words: &[["value", "The value to write. Mandatory, on a shell use '' for empty", "value"]],
    ..Tool::NONE
};

/// The group, with those that it is in
fn group(given: &Given) -> Result<String, End> {
    let all = given.values("group");
    if all.contains(&"") {
        return Err(End::complains(format!("{}: Group name cannot be empty, use \"<default>\" for the root group", given.name()), 2));
    }
    Ok(all.join(&INSIDE.to_string()))
}

/// The file that somebody means. One whose name isn't text would be mistaken for another.
fn file(given: &Given) -> Result<Option<&str>, End> {
    let file = given.value("file").filter(|f| !f.is_empty());
    let is_odd = |file: &str| file.contains('\u{fffd}') && env::args_os().any(|a| a.to_str().is_none() && qt::text(a.as_encoded_bytes()).ends_with(file));
    if file.is_some_and(is_odd) { Err(End::complains(format!("{}: the name of the file is not text", given.name()), 2)) } else { Ok(file) }
}

/// Text for the terminal. What comes after a zero is lost, as with KDE's.
fn shown(text: &str) -> &str { text.split('\0').next().unwrap_or_default() }

fn number<T: std::str::FromStr>(text: &str) -> Option<T> { text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b').parse().ok() }

pub fn read(given: &Given) -> Result<End, End> {
    let (usual, all) = (given.has("dump-defaults"), given.has("dump"));
    let key = match given.value("key") {
        Some(key) if given.words.is_empty() => key,
        _ if usual || all => "",
        _ => return Err(given.help(1)),
    };
    let config = match file(given)? {
        Some(file) => Config::at(file, user_folder(), system_folders(), given.has("include-globals")),
        // The settings of this program, which has none. So these are the ones that all programs share.
        None => {
            let chosen = given.all.iter().skip(1).skip_while(|a| *a != "--config").nth(1);
            Config::open(&chosen.cloned().unwrap_or_else(|| format!("{}rc", given.name())))
        }
    };
    let group = group(given)?;
    if usual || all {
        let mut text = String::new();
        for (group, pairs) in config.list(usual) {
            text += &format!("Group: {}\n", shown(&group));
            pairs.iter().for_each(|(key, value)| text += &format!("  {}: {}\n", shown(key), shown(value)));
            text.push('\n');
        }
        return Ok(End { text: text.into(), ..End::code(0) });
    }
    let (found, other) = (config.raw(&group, key), given.value("default").unwrap_or_default());
    let text = found.map(|(value, _)| qt::text(value));
    Ok(match &*given.value("type").unwrap_or_default().to_lowercase() {
        "bool" => {
            let usual = ["true", "on", "yes", "1"].contains(&&*other.to_lowercase());
            End::code(u8::from(!text.map_or(usual, |t| !["false", "no", "off", "0"].iter().any(|no| t.eq_ignore_ascii_case(no)))))
        }
        // An exit code only has room for the last eight bits.
        "num" | "int" => End::code(text.and_then(|t| number::<i64>(&t)).unwrap_or_else(|| number::<i32>(other).unwrap_or_default().into()) as u8),
        kind => {
            let has_variables = kind == "path" || found.is_some_and(|(_, has_variables)| has_variables);
            let text = text.unwrap_or_else(|| other.into());
            End::says(shown(&if has_variables { expanded(&text) } else { text }))
        }
    })
}

pub fn write(given: &Given) -> Result<End, End> {
    let mut is_gone = given.has("delete");
    let value = match given.words.first() {
        _ if is_gone => "",
        Some(value) => value,
        None => return Err(given.help(1)),
    };
    let file = file(given)?.unwrap_or("kdeglobals");
    let mut config = Config::at(file, user_folder(), system_folders(), false);
    let (group, key) = (group(given)?, given.value("key").unwrap_or_default());
    if !config.is_writable() || config.is_fixed(&group, key) {
        return Err(End::code(2));
    }
    match &*given.value("type").unwrap_or_default().to_lowercase() {
        _ if is_gone => config.delete(&group, key),
        "bool" => config.set(&group, key, &["true", "on", "yes", "1"].contains(&value)),
        "path" => match path(value) {
            Some(path) => config.set_raw(&group, key, path, true),
            None => {
                is_gone = true;
                config.delete(&group, key);
            }
        },
        _ => config.set(&group, key, &value.to_owned()),
    }
    let is_new = !config.changed().is_empty();
    // KDE's says nothing about this, and ends well.
    if let Err(e) = config.save() {
        return Err(End::complains(format!("{}: {e:#}", given.name()), 2));
    } else if is_new && given.has("notify") && !Path::new(file).is_absolute() {
        // Nobody has to be there.
        let _ = say::changed(&config.bus_path(), &News::from([(group, vec![key.into()])]));
    }
    Ok(if is_gone && key.is_empty() { End::complains("Internal KConfig error: cannot mark groups as deleted", 0) } else { End::code(0) })
}

/// The path as it is written, with `$HOME` in it. Nothing if there is none in the address of a file.
fn path(text: &str) -> Option<String> {
    // Other dollar signs stay what they are.
    let text = text.replace('$', "$$");
    if !text.get(..5).is_some_and(|t| t.eq_ignore_ascii_case("file:")) {
        return Some(from_home(&text));
    }
    let path = file_url::path(&text).filter(|p| !p.is_empty())?;
    Some(if path.starts_with('/') { file_url::url(&from_home(&path)) } else { path })
}
