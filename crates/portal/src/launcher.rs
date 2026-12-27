// SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL

//! A program wants another entry in the menu: for a website, or for something that it can start.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, clean, flag, number, text};
use anyhow::Result;
use saphirre_kde::base64;
use saphirre_portal::{Ask, Launcher, What};
use std::collections::HashMap;
use std::fs;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Structure, Value};

/// Its icon is a structure in a variant: the kind, and the content.
type Call = (OwnedObjectPath, String, String, String, OwnedValue, Options);

const WEBSITE: u32 = 2;

/// Stores for programs
pub fn needs_no_question(id: &str) -> bool { ["org.gnome.Software", "org.gnome.SoftwareDevel", "io.elementary.appcenter", "org.kde.discover"].contains(&id) }

/// The picture as an address, for the window. There is only one kind.
fn picture(icon: &Value) -> Option<String> {
    let Value::Structure(icon) = icon else { return None };
    let [Value::Str(kind), Value::Value(content)] = icon.fields() else { return None };
    let Value::Array(content) = &**content else { return None };
    let content = Vec::<u8>::try_from(content.try_clone().ok()?).ok().filter(|c| *kind == "bytes" && !c.is_empty())?;
    Some(format!("data:application/octet-stream;base64,{}", base64::encode(&content)))
}

fn icon(content: Vec<u8>) -> Value<'static> { Value::from(Structure::from(("bytes", Value::from(content)))) }

pub async fn ask(questions: Questions, (_, id, parent, name, wanted, options): Call) -> Result<Answer> {
    let who = Who::find(&id).await;
    let word = |context, text| who.words.get(context, text);
    // What people see is what they get.
    let name = clean(&name);
    // Of all other kinds, we say that they are programs.
    let (question, more) = if number(&options, "launcher_type") == Some(WEBSITE) {
        ("Create Web Application Launcher?", "A launcher to open the following website will appear in application launchers:")
    } else {
        ("Create Application Launcher?", "A launcher to open the following application will appear in application launchers:")
    };
    let (can_rename, can_change_icon) = (flag(&options, "editable_name") != Some(false), flag(&options, "editable_icon") == Some(true));
    let launcher = Launcher {
        name: name.clone(),
        picture: picture(&wanted).unwrap_or_default(),
        address: clean(&text(&options, "target").unwrap_or_default()),
        can_rename,
        can_change_icon,
        label: word("@label name of a launcher/application", "Name"),
        change: word("@action edit launcher name/icon", "Edit Info…"),
    };
    let ask = Ask {
        title: word("@title Something asked to create a launcher for an app or a website", "Launcher Requested"),
        text: word("@info", question),
        more: word("@info", more),
        yes: word("@action accept dialog and create launcher", "Create"),
        no: word("@action", "Cancel"),
        what: What::Launcher(launcher),
        ..who.ask(parent, &options)
    };
    let reply = questions.ask(ask).await?;
    if !reply.yes {
        return Ok((CANCELLED, HashMap::new()));
    }
    let mut results = HashMap::from([("name", Value::from(if can_rename { clean(&reply.name) } else { name }))]);
    let other = can_change_icon && !reply.icon.is_empty();
    let icon = if other { fs::read(&reply.icon).ok().map(icon) } else { Some(wanted.into()) };
    // Without one, the front half says that it hasn't worked.
    results.extend(icon.map(|i| ("icon", Value::Value(Box::new(i)))));
    Ok((DONE, results))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures() {
        assert_eq!(picture(&icon(b"\x89PNG".to_vec())).as_deref(), Some("data:application/octet-stream;base64,iVBORw=="));
        assert_eq!(icon(Vec::new()).value_signature(), "(sv)");
        let others = [icon(Vec::new()), Value::from("a"), Value::from(Structure::from(("themed", Value::from(vec!["a"])))), Value::from(Structure::from(("file", Value::from(b"/a".to_vec()))))];
        assert!(others.iter().all(|i| picture(i).is_none()));
        assert!(needs_no_question("org.kde.discover") && !needs_no_question("") && !needs_no_question("org.kde.discover.evil"));
    }
}
