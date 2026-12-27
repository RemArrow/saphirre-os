// SPDX-FileCopyrightText: 2025 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL

//! Devices that a program wants for itself.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, clean, flag, text};
use anyhow::Result;
use saphirre_kde::text::fill;
use saphirre_portal::{Ask, What};
use std::collections::HashMap;
use zbus::zvariant::{OwnedObjectPath, Value};

/// Here, the window comes before the program. Each device has an ID, what is known about it, and what the program wants.
type Call = (OwnedObjectPath, String, String, Vec<(String, Options, Options)>, Options);

/// udev writes some bytes as \x20.
fn decoded(text: &str) -> String {
    let (mut out, mut rest) = (Vec::new(), text.as_bytes());
    while let Some((first, others)) = rest.split_first() {
        let code = rest.strip_prefix(b"\\x").and_then(|r| r.get(..2)).and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &rest[4..] } else { others };
    }
    String::from_utf8_lossy(&out).into()
}

/// What udev calls the device or its maker
fn name(known: &Options, about: &str) -> String {
    let all = ["_FROM_DATABASE", "_ENC", "_ID"].iter().filter_map(|end| text(known, &format!("ID_{about}{end}")));
    all.map(|t| clean(&decoded(&t))).find(|t| !t.is_empty()).unwrap_or_default()
}

pub async fn ask(questions: Questions, (_, parent, id, devices, options): Call) -> Result<Answer> {
    let who = Who::find(&id).await;
    let word = |context, text| who.words.get(context, text);
    let known = |all: &Options| all.get("properties").and_then(|p| p.try_clone().ok()).and_then(|p| Options::try_from(p).ok()).unwrap_or_default();
    // Without any name, there is at least the number.
    let shown = |(id, about, _): &(String, Options, Options)| {
        let all = known(about);
        (Some(name(&all, "MODEL")).filter(|n| !n.is_empty()).unwrap_or_else(|| clean(id)), name(&all, "VENDOR"))
    };
    let count = devices.len() as u64;
    let text = if who.name.is_empty() {
        let [one, many] = ["Allow an unidentifiable application to access the following device?", "Allow an unidentifiable application to access the following devices?"];
        who.words.count("@info", one, many, count)
    } else {
        let text = who.words.count("@info %2 is the name of the application", "Allow %2 to access the following device?", "Allow %2 to access the following devices?", count);
        fill(&text, &[&count.to_string(), &who.name])
    };
    let ask = Ask {
        title: word("@title:window", "Device Access Requested"),
        text,
        icon: "drive-removable-media-usb".into(),
        yes: word("@action:button Allow the application to access devices", "Allow"),
        no: word("@action:button Deny the application's request to access devices", "Deny"),
        what: What::Devices { devices: devices.iter().map(shown).collect() },
        ..who.ask(parent, &options)
    };
    let reply = questions.ask(ask).await?;
    if !reply.yes {
        return Ok((CANCELLED, HashMap::new()));
    }
    let kept = devices.into_iter().enumerate().filter(|(i, _)| reply.kept.contains(i));
    let kept: Vec<_> = kept.map(|(_, (id, _, wanted))| (id, HashMap::from([("writable".to_owned(), Value::from(flag(&wanted, "writable") == Some(true)))]))).collect();
    Ok((DONE, HashMap::from([("devices", Value::from(kept))])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(["USB\\x20Stick", "a\\xc3\\xbcb", "\\x", "\\xzz\\x4", "a\\"].map(decoded), ["USB Stick", "aüb", "\\x", "\\xzz\\x4", "a\\"]);
        let known = |all: &[(&str, &str)]| all.iter().map(|(k, v)| ((*k).to_owned(), Value::from(*v).try_to_owned().unwrap())).collect::<Options>();
        assert_eq!(name(&known(&[("ID_MODEL_ENC", "A\\x20B"), ("ID_MODEL_ID", "0001"), ("ID_MODEL_FROM_DATABASE", "")]), "MODEL"), "A B");
        assert_eq!(name(&known(&[("ID_MODEL_ID", "0001"), ("ID_VENDOR_FROM_DATABASE", "Maker\n")]), "VENDOR"), "Maker");
        assert_eq!(name(&known(&[("ID_VENDOR_ID", "1d6b")]), "MODEL"), "");
        let kept: Vec<(String, HashMap<String, Value>)> = Vec::new();
        assert_eq!(Value::from(kept).value_signature(), "a(sa{sv})");
    }
}
