// SPDX-FileCopyrightText: 2016-2019 Red Hat Inc
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! "Open with": the person picks a program for a file or an address. The front half starts it then, and remembers how often
//! it was the same one.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, clean, text};
use anyhow::{Result, ensure};
use async_channel::Receiver;
use saphirre_kde::plain::plain;
use saphirre_kde::text::{Texts, fill};
use saphirre_portal::{Ask, Programs, What};
use std::collections::HashMap;
use zbus::zvariant::{OwnedObjectPath, Value};

type Call = (OwnedObjectPath, String, String, Vec<String>, Options);

/// The front half can have other programs right after its question, long before there is a window.
pub fn ask(questions: Questions, call: Call) -> impl Future<Output = Result<Answer>> + Send + 'static {
    let news = questions.news(call.0.as_str());
    choose(questions, news, call)
}

async fn choose(questions: Questions, news: Receiver<Vec<u8>>, (_, id, parent, choices, options): Call) -> Result<Answer> {
    let who = Who::find(&id).await;
    let word = |context, text| who.words.get(context, text);
    // The name of a file is in quotes, as in KDE's: otherwise it could go on with the sentence.
    let quoted = Texts::load("ki18n6").get("tag-format-pattern <filename> plain", "‘%1’");
    let with = |text: &str, what: &str| fill(&plain(&who.words.get("@info", text).replace("<filename>%1</filename>", &quoted)), &[what]);
    // Below the name of a program
    let mark = |text: &str| plain(&who.words.get("@info", text).replace("emphasis>", "em>")).rsplit('\n').next().unwrap_or_default().trim().to_owned();
    let file = clean(&text(&options, "filename").or_else(|| text(&options, "uri")).unwrap_or_default());
    let programs = Programs {
        choices,
        opens: text(&options, "content_type").unwrap_or_default(),
        last: text(&options, "last_choice").unwrap_or_default(),
        usual_mark: mark("%1<nl/><emphasis>Default app for this file type</emphasis>"),
        last_mark: mark("%1<nl/><emphasis>Last used app for this file type</emphasis>"),
        remember: word("@option:check %1 is description of a file type, like 'PNG image'", "Set as default app to open %1 files"),
        all: word("", "Show All Installed Applications"),
        more: word("Find some more apps that can open this content using the Discover app store", "Find More in Discover…"),
        no_match: word("", "No matches"),
        nothing: with("No installed applications can open <filename>%1</filename>", &file),
    };
    let ask = Ask {
        title: word("@title:window", "Choose Application"),
        text: with("Choose an application to open <filename>%1</filename>", &file),
        icon: "applications-all".into(),
        what: What::Programs(programs),
        ..who.ask(parent, &options)
    };
    let reply = questions.ask_with_news(ask, news).await?;
    if !reply.yes {
        return Ok((CANCELLED, HashMap::new()));
    }
    ensure!(!reply.name.is_empty(), "a yes without a program");
    Ok((DONE, HashMap::from([("choice", Value::from(reply.name)), ("activation_token", Value::from(reply.token))])))
}
