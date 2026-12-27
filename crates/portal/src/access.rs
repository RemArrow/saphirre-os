// SPDX-FileCopyrightText: 2017 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The front half's own questions, about the camera or the location for example. It has the words for them.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, clean, clean_lines, text};
use anyhow::{Result, ensure};
use saphirre_portal::{Ask, Choice, What};
use std::collections::{BTreeMap, HashMap};
use zbus::zvariant::{OwnedObjectPath, Value};

type Call = (OwnedObjectPath, String, String, String, String, String, Options);

/// Its ID, and what the window shows
fn choice(from: &Value) -> Option<(String, Choice)> {
    let Value::Structure(from) = from else { return None };
    let [Value::Str(id), Value::Str(label), Value::Array(all), Value::Str(chosen)] = from.fields() else { return None };
    let pair = |v: &Value| if let Value::Structure(s) = v && let [Value::Str(id), Value::Str(name)] = s.fields() { Some((id.to_string(), clean(name))) } else { None };
    Some((id.to_string(), Choice { label: clean(label), all: all.iter().map(pair).collect::<Option<_>>()?, chosen: chosen.to_string() }))
}

fn choices(options: &Options) -> Vec<(String, Choice)> {
    let Some(Value::Array(all)) = options.get("choices").map(|v| &**v) else { return Vec::new() };
    all.iter().filter_map(choice).collect()
}

pub async fn ask(questions: Questions, (_, id, parent, title, subtitle, body, options): Call) -> Result<Answer> {
    let who = Who::find(&id).await;
    let word = |key| clean(&text(&options, key).unwrap_or_default());
    let title = Some(clean(&title)).filter(|t| !t.is_empty()).unwrap_or_else(|| who.words.get("", "Request device access"));
    let (ids, choices): (Vec<_>, Vec<_>) = choices(&options).into_iter().unzip();
    let ask = Ask {
        title: title.clone(),
        text: title,
        more: clean_lines(&subtitle),
        // Only names: a program could have its picture there.
        icon: Some(word("icon")).filter(|i| !i.is_empty() && !i.contains(['/', ':'])).unwrap_or_else(|| "dialog-question".into()),
        yes: word("grant_label"),
        no: word("deny_label"),
        what: What::Choices { body: clean_lines(&body), choices },
        ..who.ask(parent, &options)
    };
    let reply = questions.ask(ask).await?;
    ensure!(reply.choices.len() == ids.len(), "the window has other choices");
    let chosen: BTreeMap<_, _> = ids.into_iter().zip(reply.choices).collect();
    let results = HashMap::from([("choices", Value::from(chosen.into_iter().collect::<Vec<_>>()))]);
    Ok((if reply.yes { DONE } else { CANCELLED }, results))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_of_a_program() {
        type One<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, &'a str);
        let read = |all: Value| choices(&HashMap::from([("choices".to_owned(), all.try_to_owned().unwrap())]));
        let all: Vec<One> = vec![("a", "Tick\u{202e}", vec![], "true"), ("b", "Pick", vec![("1", "One"), ("2", "Two\n")], "2")];
        let found = read(all.into());
        assert_eq!(found[0], ("a".into(), Choice { label: "Tick".into(), all: vec![], chosen: "true".into() }));
        assert_eq!(found[1].1.all, [("1".into(), "One".into()), ("2".into(), "Two".into())]);
        assert!(read(Value::from("a")).is_empty() && read(Value::from(vec![("a", "b")])).is_empty() && choices(&HashMap::new()).is_empty());
        let chosen = Value::from(vec![("a".to_owned(), "b".to_owned())]);
        assert_eq!(chosen.value_signature(), "a(ss)");
    }
}
