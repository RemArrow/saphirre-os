// SPDX-FileCopyrightText: 2011-2016 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the rest of the desktop has to do when activities change: shortcuts, and things that a person wants started.
use saphirre_kde::text::Texts;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, thread};
use zbus::Connection;
use zbus::zvariant::DynamicType;

const COMPONENT: &str = "ActivityManager";
const ACTION: &str = "switch-to-activity-";
/// This is what the action has now, and this is what it had from the start.
const PRESENT: u32 = 2;
const DEFAULT: u32 = 8;

pub fn activity_of(action: &str) -> Option<&str> { action.strip_prefix(ACTION) }

/// Shortcuts for switching to one activity. They have no keys until a person picks some.
pub struct Shortcuts {
    pub bus: Connection,
    pub texts: Texts,
}

impl Shortcuts {
    async fn call(&self, method: &str, body: &(impl serde::Serialize + DynamicType)) {
        let done = self.bus.call_method(Some("org.kde.kglobalaccel"), "/kglobalaccel", Some("org.kde.KGlobalAccel"), method, body).await;
        if let Err(e) = done {
            eprintln!("Shortcuts for activities: {e}");
        }
    }

    pub async fn add(&self, activity: &str, name: &str) {
        let component = self.texts.get("", "Activity Manager");
        let text = self.texts.get("@action", "Switch to activity \"%1\"").replace("%1", name);
        let action = [COMPONENT.to_owned(), format!("{ACTION}{activity}"), component, text];
        let action = &action[..];
        self.call("doRegister", &(action,)).await;
        let none: Vec<(Vec<i32>,)> = Vec::new();
        self.call("setShortcutKeys", &(action, &none, PRESENT)).await;
        self.call("setShortcutKeys", &(action, &none, DEFAULT)).await;
    }

    pub async fn remove(&self, activity: &str) { self.call("unregister", &(COMPONENT, format!("{ACTION}{activity}"))).await; }
}

/// Start or open everything in a folder.
pub fn run_all(folder: &Path) {
    let mut files: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for file in files {
        let hidden = file.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        let script = file.extension().is_some_and(|e| e == "sh") && file.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
        let mut command = if script { Command::new(&file) } else { Command::new("kioclient") };
        if !script {
            command.arg("exec").arg(&file);
        }
        if hidden {
            continue;
        }
        match command.stdin(Stdio::null()).spawn() {
            Ok(mut child) => _ = thread::spawn(move || child.wait()),
            Err(e) => eprintln!("Can't start {}: {e}", file.display()),
        }
    }
}
