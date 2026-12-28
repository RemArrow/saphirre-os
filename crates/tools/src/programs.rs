// SPDX-FileCopyrightText: 2006 Aaron Seigo <aseigo@kde.org>
// SPDX-FileCopyrightText: 2017 Valerio Pilo <vpilo@coldshock.net>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kquitapp6` asks a program to end, and `plasma_waitforname` waits until one is there.
use saphirre_kde::options::{End, Given, HELP, HELP_ALL, Option as Choice, Tool, flag, usually, with};
use saphirre_kde::say;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

const VERSION: Choice = flag(&["v", "version"], "Displays version information.");

pub const QUIT: Tool = Tool {
    name: "kquitapp",
    about: "Quit a D-Bus enabled application easily",
    version: "2.0",
    options: &[
        with(&["service"], "Full service name, overrides application name provided", "service"),
        usually("/MainApplication", with(&["path"], "Path in the D-Bus interface to use", "path")),
        HELP,
        HELP_ALL,
        VERSION,
    ],
    words: &[["[application]", "The name of the application to quit", "[application]"]],
    ..Tool::NONE
};

pub const WAIT: Tool = Tool {
    name: "plasma_waitforname",
    about: "Waits for D-Bus registration of the Notifications service.\nPrevents notifications from being processed before the desktop is ready.",
    version: "1.0",
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        usually("60", with(&["timeout"], "Timeout in seconds. Use -1 to disable", "seconds")),
        flag(&["unregistered"], "Wait for service unregistration, instead of registration"),
    ],
    words: &[["service", "Optionally listen for a service different than 'org.freedesktop.Notifications'", "[service]"]],
    ..Tool::NONE
};

mod raw {
    use std::ffi::c_int;

    unsafe extern "C" {
        pub fn signal(number: c_int, handler: extern "C" fn(c_int)) -> usize;
        pub fn _exit(code: c_int) -> !;
    }

    pub extern "C" fn end(_: c_int) {
        // SAFETY: this is one of the few things that are allowed here.
        unsafe { _exit(255) }
    }
}

/// As Qt shows text to developers
fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out += "\\n",
            '\t' => out += "\\t",
            '\r' => out += "\\r",
            _ => out.push(c),
        }
    }
    out + "\""
}

pub fn quit(given: &Given) -> Result<End, End> {
    let name = match (given.value("service"), given.words.first()) {
        (Some(service), _) => service.to_owned(),
        (None, Some(program)) => format!("org.kde.{program}"),
        (None, None) => return Err(given.help(1)),
    };
    let path = given.value("path").unwrap_or_default();
    // KDE's crashes without a program, and also when the name or the path can't exist.
    let shown = if given.words.is_empty() { name.clone() } else { given.words.join(" ") };
    // The bus isn't one.
    let owner = say::owner(&name).ok().filter(|_| name != "org.freedesktop.DBus" && path.starts_with('/'));
    let Some(owner) = owner else {
        let program = given.words.first().unwrap_or(&shown);
        return Err(End::complains(quoted(&format!("Application {program} could not be found using service {name} and path {path}.")), 1));
    };
    let wrong = |e: say::Wrong| End::complains(quoted(&format!("Quitting application {shown} failed. Error reported was:\n\n     {} : {}", e.name, e.text)), 1);
    say::ask(&owner, path, "", "quit", &()).map(|()| End::code(0)).map_err(wrong)
}

pub fn wait(given: &Given) -> Result<End, End> {
    const ME: &str = "org.kde.plasma.waitforname";
    // SAFETY: nothing else in this program cares about signals, and the function only ends it.
    unsafe { raw::signal(15, raw::end) };
    let name = given.words.first().map_or("org.freedesktop.Notifications", |n| n).to_owned();
    let is_wanted = !given.has("unregistered");
    // KDE's would wait forever.
    let Some(time) = given.value("timeout").and_then(|t| t.trim().parse::<i32>().ok()) else { return Err(End::complains(format!("{ME}: Invalid timeout value"), 1)) };
    let (tell, news) = channel();
    thread::spawn(move || {
        // First listen, then look, so that nothing gets lost in between.
        let watch = say::watch(&name);
        match say::has(&name) {
            Ok(is_there) => _ = tell.send(is_there),
            // What can't be a name isn't there. In all other cases, nobody knows.
            Err(zbus::Error::MethodError(..)) => _ = tell.send(false),
            Err(_) => {}
        }
        watch.into_iter().flatten().for_each(|is_there| _ = tell.send(is_there));
        // Without a bus there is nothing to wait for, but whoever has called us expects us to take the time.
        loop {
            thread::park();
        }
    });
    let end = Some(time).filter(|t| *t > 0).map(|t| std::time::Instant::now() + Duration::from_secs(t as u64));
    loop {
        let news = match end {
            Some(end) => news.recv_timeout(end.saturating_duration_since(std::time::Instant::now())),
            None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match news {
            Ok(is_there) if is_there == is_wanted => return Ok(End::code(0)),
            Ok(_) => {}
            Err(_) => return Err(End::complains(format!("{ME}: WaitForName: Service was not registered within timeout"), 1)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes() { assert_eq!(quoted("a \"b\"\n\\ü"), "\"a \\\"b\\\"\\n\\\\ü\""); }
}
