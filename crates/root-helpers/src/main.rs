// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Does what KDE's programs may not do themselves. The system's bus starts it with the name of one helper, and polkit says
//! who may do what.
mod files;
mod fonts;
mod host;
mod login;
mod processes;

use anyhow::{Result, bail};
use rustix::fs::Mode;

fn main() -> Result<()> {
    // Whoever has started us may have hidden new files from others.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    match std::env::args().nth(1).as_deref() {
        Some("processes") => host::run(&processes::KIND),
        Some("login") => host::run(&login::KIND),
        Some("fonts") => host::run(&fonts::KIND),
        // Not for the bus: a helper starts itself this way.
        Some(files::ERRAND) => Ok(files::errand(std::env::args().skip(2))?),
        _ => bail!("the bus starts this with the name of a helper: processes, login or fonts"),
    }
}
