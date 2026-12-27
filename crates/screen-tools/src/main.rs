// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's command-line tools for screens. It looks at the name it is called by, like saphirre-tools.
mod compositor;
mod console;
mod doctor;
mod json;
mod numbers;
// The same words, complaints and help as KDE's other tools have.
#[allow(dead_code)]
#[path = "../../tools/src/options.rs"]
mod options;
mod orders;
mod screens;
mod show;

use options::{End, Given, Tool};
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

type Work = fn(&Given) -> End;

const TOOLS: [(&str, &Tool, Work); 2] = [("kscreen-console", &console::TOOL, console::run), ("kscreen-doctor", &doctor::TOOL, doctor::run)];

fn main() -> ExitCode {
    let name = env::args_os().next().map(|n| n.to_string_lossy().rsplit('/').next().unwrap_or_default().to_owned()).unwrap_or_default();
    let Some((_, tool, work)) = TOOLS.iter().find(|(n, ..)| *n == name) else {
        eprintln!("This stands for {}. It has to be called by one of these names.", TOOLS.map(|(n, ..)| n).join(", "));
        return ExitCode::FAILURE;
    };
    let (Ok(mut end) | Err(mut end)) = tool.read(env::args_os()).map(|given| work(&given));
    if name == "kscreen-console" {
        end.text.extend(std::mem::take(&mut end.complaint).bytes());
    }
    // Nobody may be there to read it.
    let _ = io::stdout().write_all(&end.text).and_then(|()| io::stdout().flush());
    let _ = io::stderr().write_all(end.complaint.as_bytes());
    end.code.into()
}
