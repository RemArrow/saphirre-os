// SPDX-FileCopyrightText: 2017 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! A letter that a program wants to send. The person's mail program shows it, and only a person can send it there.
use crate::questions::{Answer, DONE, Questions};
use crate::values::{Options, list, text};
use anyhow::{Result, ensure};
use saphirre_portal::{Ask, Mail, What};
use std::collections::HashMap;
use zbus::zvariant::OwnedObjectPath;

type Call = (OwnedObjectPath, String, String, Options);

pub async fn ask(questions: Questions, (_, id, _, options): Call) -> Result<Answer> {
    let one = |key| text(&options, key).unwrap_or_default();
    let mail = Mail {
        // Old programs only know one address.
        to: text(&options, "address").map_or_else(|| list(&options, "addresses"), |to| vec![to]),
        cc: list(&options, "cc"),
        bcc: list(&options, "bcc"),
        subject: one("subject"),
        body: one("body"),
        files: list(&options, "attachments"),
        token: one("activation_token"),
    };
    ensure!(questions.ask(Ask { program: id, what: What::Mail(mail), ..Ask::default() }).await?.yes, "there is no program for mail");
    Ok((DONE, HashMap::new()))
}
