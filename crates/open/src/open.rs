// SPDX-FileCopyrightText: 1999-2006 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! `kde-open` and `kioclient exec`: opens a file or a link with the program that is meant for it. The second one also runs
//! what is a program itself. Whatever KDE would ask or complain about in a window is left to KDE's program. What
//! `kioclient` does with files is in another place.
use crate::address::{self, Address};
use crate::files;
use crate::start::{self, Outcome, Start};
use crate::recent;
use rustix::fs::{Access, access, statfs};
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use saphirre_kde::openers::{Openers, Program, SCHEME, is_trusted};
use saphirre_kde::options::{AUTHOR, ENTRY, End, Given, HELP, HELP_ALL, LICENSE, Option as Choice, Tool, VERSION, flag};
use saphirre_kde::text::{Texts, fill};
use std::mem;
use std::path::Path;

pub const VERSION_OF_KDE: &str = "6.8.4";
pub const DOMAIN: &str = "kioclient";
pub const SHELL: &str = "@info:shell";
const INTERACTIVE: Choice = flag(&["interactive"], "Use message boxes and other native notifications");
const QUIET: Choice = flag(&["noninteractive"], "Non-interactive use: no message boxes. If you don't want a graphical connection, use --platform offscreen");

pub const OPEN: Tool = Tool {
    domain: DOMAIN,
    about: "Command-line tool for network-transparent operations",
    version: VERSION_OF_KDE,
    options: &[HELP, HELP_ALL, VERSION, AUTHOR, LICENSE, ENTRY, INTERACTIVE, QUIET],
    words: &[["url", "file or URL", "urls..."]],
    has_window: true,
    ..Tool::NONE
};
pub const CLIENT: Tool = Tool {
    options: &[
        HELP,
        HELP_ALL,
        VERSION,
        AUTHOR,
        LICENSE,
        ENTRY,
        INTERACTIVE,
        QUIET,
        flag(&["overwrite"], "Overwrite destination if it exists (for copy and move)"),
        flag(&["commands"], "Show available commands"),
    ],
    words: &[["command", "Command (see --commands)", "command"], ["URLs", "Arguments for command", "urls..."]],
    ..OPEN
};

pub const COPY: Tool = Tool {
    options: &[HELP, HELP_ALL, VERSION, AUTHOR, LICENSE, ENTRY, INTERACTIVE, QUIET, flag(&["overwrite"], "Overwrite destination if it exists (for copy and move)")],
    words: &[["src", "Source URL or URLs", "urls..."], ["dest", "Destination URL", "url"]],
    ..OPEN
};

/// Kinds of files, as the freedesktop.org calls them
const ENTRY_KIND: &str = "application/x-desktop";
const PROGRAM: &str = "application/x-executable";
const PLAIN: &str = "text/plain";
/// File systems that are somewhere else, or that only a program makes up. They can take long to answer.
const FAR: [u32; 9] = [0x6969, 0x517b, 0xff53_4d42, 0xfe53_4d42, 0x6573_5546, 0x0187, 0x7375_7245, 0x5346_414f, 0x0102_1997];
/// A link in a file can lead to another such file.
const STEPS: usize = 9;

/// Whether somebody wants to know who has written it. KDE's program knows that.
pub fn asks_for_authors(given: &Given) -> bool { given.has("author") || given.has("license") }

fn wrong_count(given: &Given, text: &str) -> Option<End> {
    let complaint = Texts::load(DOMAIN).get(SHELL, text).replace("%1", given.name());
    Some(End { complaint, ..End::code(1) })
}

pub fn open(given: &Given) -> Option<End> {
    if asks_for_authors(given) {
        return None;
    }
    match &given.words[..] {
        [] => wrong_count(given, "%1: Syntax error, not enough arguments\n"),
        // It has never said anything about more than one.
        [address, ..] => go(given, address, "", false),
    }
}

/// Writes the whole path of where something is to go in the place of a new name, and says what was there and what is now.
/// KDE's takes such a name for that of a computer, so it has to get the path, too.
pub fn complete(given: &mut Given) -> Option<(String, String)> {
    let least = match given.name() {
        name if name.starts_with("kdecp") || name.starts_with("kdemv") => 2,
        name if name.starts_with("kioclient") && given.words.first().is_some_and(|w| ["copy", "cp", "move", "mv"].contains(&&**w)) => 3,
        _ => return None,
    };
    let goal = given.words.get_mut(least - 1..)?.last_mut()?;
    let path = address::new_place(goal)?;
    Some((mem::replace(goal, path.clone()), path))
}

/// `kdecp` and `kdemv`
pub fn copy(given: &Given) -> Option<End> {
    let words: Vec<&str> = given.words.iter().map(|w| &**w).collect();
    if asks_for_authors(given) {
        return None;
    } else if words.len() < 2 {
        return wrong_count(given, "%1: Syntax error, not enough arguments\n");
    }
    files::work(given, if given.name().starts_with("kdemv") { "move" } else { "copy" }, &words)
}

pub fn client(given: &Given) -> Option<End> {
    let words: Vec<&str> = given.words.iter().map(|w| &**w).collect();
    if asks_for_authors(given) || given.has("commands") {
        return None;
    }
    let (command, words) = words.split_first()?;
    let (least, most) = match *command {
        "exec" => (1, 2),
        "cat" | "list" | "ls" | "mkdir" | "openProperties" | "stat" => (1, 1),
        "remove" | "rm" => (1, usize::MAX),
        "copy" | "cp" | "move" | "mv" => (2, usize::MAX),
        "appmenu" | "download" => (0, usize::MAX),
        _ => {
            let complaint = fill(&Texts::load(DOMAIN).get(SHELL, "%1: Syntax error, unknown command '%2'\n"), &[given.name(), command]);
            return Some(End { complaint, ..End::code(1) });
        }
    };
    if words.len() < least {
        return wrong_count(given, "%1: Syntax error, not enough arguments\n");
    } else if words.len() > most {
        return wrong_count(given, "%1: Syntax error, too many arguments\n");
    }
    match (*command, words) {
        ("exec", [address, kind @ ..]) => go(given, address, kind.first().unwrap_or(&""), true),
        // It asks for a folder in a window, but only if there is something to download.
        ("download", []) => Some(End::default()),
        _ => files::work(given, command, words),
    }
}

/// How something is opened
enum Way<'a> {
    With(&'a Program),
    /// It is an entry like those of the menu, and says itself what to start.
    Entry(Box<Program>),
    /// It is a program.
    Itself(String),
}

fn go(given: &Given, typed: &str, kind: &str, may_run: bool) -> Option<End> {
    let is_wayland = start::is_wayland(given.platform.as_deref())?;
    let settings = Config::open(&format!("{}rc", given.name()));
    if !start::is_usual(&settings) {
        return None;
    }
    let mut address = address::read(typed)?;
    let mut kind = kind.to_owned();
    let types = Types::load();
    let all = Openers::load(&types);
    let outcome = match way(&mut address, &mut kind, may_run, &types, &all)? {
        Way::With(program) => run(program, Some(&address), &kind, &types, &settings, is_wayland),
        Way::Entry(program) => run(&program, None, "", &types, &settings, is_wayland),
        Way::Itself(file) => {
            let folder = file.rsplit_once('/')?.0.to_owned() + "/";
            Start::file(file.clone(), &file, &[], folder).map_or(Outcome::Refused, |s| s.run())
        }
    };
    match outcome {
        Outcome::Runs => Some(End::default()),
        Outcome::Failed(problem) => Some(End::complains(problem, 1)),
        Outcome::Refused => None,
    }
}

/// What to do with this. Nothing if KDE would ask or complain.
fn way<'a>(address: &mut Address, kind: &mut String, may_run: bool, types: &Types, all: &'a Openers) -> Option<Way<'a>> {
    let is_executable = |file: &str| access(file, Access::EXEC_OK).is_ok();
    for _ in 0..STEPS {
        if kind.is_empty() {
            match address {
                Address::Link(link) => {
                    let best = |scheme: &str| all.best(&format!("{SCHEME}{scheme}"), types);
                    // The browser for both
                    return (if link.scheme.starts_with("http") { best("https").or_else(|| best("http")) } else { best(&link.scheme) }).map(Way::With);
                }
                Address::File(file) => *kind = kind_of(file, types)?,
            }
        }
        let is = |other: &str| types.is(kind, other);
        let is_script = is(PROGRAM) && (is(PLAIN) || kind.starts_with("text/"));
        let file = if let Address::File(file) = &*address { &**file } else { "" };
        if is(ENTRY_KIND) && !file.is_empty() {
            // Somebody may say that of anything.
            if !Path::new(file).is_file() {
                return None;
            }
            if file.ends_with("/.directory") || kind == "application/x-theme" {
                *kind = PLAIN.into();
                return with_program(kind, false, types, all);
            }
            let entry = Config::of(&[file.into()]);
            let text = |key: &str| entry.local("Desktop Entry", key).unwrap_or_default();
            match &*text("Type") {
                "" => return None,
                "Link" => {
                    let link = text("URL");
                    if entry.local("Desktop Entry", "X-KDE-LastOpenedWith").is_some() {
                        return None;
                    }
                    // Not a file next to this one: KDE takes that for the name of a computer.
                    *address = if link.starts_with('/') { address::read(&link) } else { address::far(&link) }?;
                    kind.clear();
                    continue;
                }
                "Application" | "Service" if may_run && !text("Exec").is_empty() => {
                    let program = Program::read(Path::new(file), String::new())?;
                    return is_trusted(Path::new(file)).then_some(Way::Entry(Box::new(program)));
                }
                _ => {}
            }
        } else if is_script {
            if may_run && !file.is_empty() && is_executable(file) {
                return Some(Way::Itself(file.into()));
            }
        } else if is(PROGRAM) || is("application/x-ms-dos-executable") {
            // Those of Windows need a helper that may not be there.
            let is_ours = may_run && !is("application/x-ms-dos-executable") && !file.is_empty() && is_executable(file);
            return is_ours.then(|| Way::Itself(file.into()));
        }
        return with_program(kind, is_script, types, all);
    }
    None
}

fn with_program<'a>(kind: &str, is_script: bool, types: &Types, all: &'a Openers) -> Option<Way<'a>> {
    let program = all.best(kind, types).or_else(|| all.best(PLAIN, types).filter(|_| is_script))?;
    // Those would come back to us.
    (!matches!(&*program.text("Exec"), "xdg-open" | "kde-open") && (program.id.is_empty() || is_trusted(&program.file))).then_some(Way::With(program))
}

fn kind_of(file: &str, types: &Types) -> Option<String> { (!is_far(Path::new(file))?).then(|| types.of(Path::new(file))) }

/// Nothing if it isn't there
pub fn is_far(file: &Path) -> Option<bool> {
    // Each kind of computer has its own number type for this.
    Some(FAR.contains(&(statfs(file).ok()?.f_type as u32)))
}

/// What kind of thing something is that nobody has looked at yet, by its name alone if it is a link
fn guess(address: &Address, types: &Types) -> String {
    match (address, address.name()) {
        (Address::File(file), _) => types.of(Path::new(file)),
        (_, Some(name)) if name.ends_with('/') => "inode/directory".into(),
        (_, Some(name)) => types.of_name(Path::new(name)),
        _ => "application/octet-stream".into(),
    }
}

/// Starts a program, maybe with something to open, which also gets into the list of what was opened
pub fn run(program: &Program, address: Option<&Address>, kind: &str, types: &Types, settings: &Config, is_wayland: bool) -> Outcome {
    let outcome = start::entry(program, address, is_wayland);
    if let Some(address) = address.filter(|_| !matches!(outcome, Outcome::Refused)) {
        let kind = if kind.is_empty() { guess(address, types) } else { kind.into() };
        if let Err(e) = recent::add(address, program, &kind, settings) {
            eprintln!("this isn't in the list of what was opened: {e:#}");
        }
    }
    outcome
}
