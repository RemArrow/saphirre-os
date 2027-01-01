// SPDX-FileCopyrightText: 2001 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! When a new version of a program calls its settings differently, it brings a script that changes the user's, and a file
//! that says when to run it. This runs each of them once, in place of KDE's `kconf_update`. Both remember in the same file
//! what has been done.
use rustix::process::{Pid, Signal, kill_process_group};
use saphirre_kde::config::Config;
use saphirre_kde::mime::{data_folders, names_in};
use saphirre_kde::openers::executable;
use saphirre_kde::options::{End, Given, HELP, HELP_ALL, Tool, VERSION, flag, with};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

const TOOL: Tool = Tool {
    name: "kconf_update",
    about: "KDE Tool for updating user configuration files",
    version: "6.33.0",
    options: &[
        VERSION,
        HELP,
        HELP_ALL,
        flag(&["debug"], "Keep output results from scripts"),
        flag(&["testmode"], "For unit tests only: do not write the done entries, so that with every re-run, the scripts are executed again"),
        with(&["check"], "Check whether config file itself requires updating", "update-file"),
    ],
    words: &[["files", "File(s) to read update instructions from", "[files...]"]],
    ..Tool::NONE
};
const DONE: &str = "kconf_updaterc";
/// What is in no group
const TOP: &str = "<default>";
/// Below the folders for data
const FOLDER: &str = "kconf_update";
/// Programs, which aren't data
const PROGRAMS: &str = "/usr/lib/kconf_update_bin";
/// The name of KDE's messages for developers
const LOG: &str = "kf.config.kconf_update";
/// For one script
const PATIENCE: Duration = Duration::from_secs(60);
/// For all of them. After a login, somebody waits for us, and what is left will be done after the next one.
const LIMIT: Duration = Duration::from_secs(100);
/// The files say in a few lines what to run.
const MOST: u64 = 1 << 20;

fn main() -> ExitCode {
    let end = match TOOL.read(env::args_os()) {
        Ok(given) => {
            Update::new(&given).all(&given);
            return ExitCode::SUCCESS;
        }
        Err(end) => end,
    };
    let _ = io::stdout().write_all(&end.text).and_then(|()| io::stdout().flush());
    let _ = io::stderr().write_all(end.complaint.as_bytes());
    let End { code, .. } = end;
    code.into()
}

struct Update {
    done: Config,
    folders: Vec<PathBuf>,
    is_test: bool,
    /// Everything runs again, also what is done.
    is_check: bool,
    says_more: bool,
    start: Instant,
    /// Also the rest of this update waits for another time, or was done long ago.
    skips: bool,
    arguments: Vec<String>,
}

/// Where we are, for messages
struct Place<'a> {
    file: &'a str,
    line: &'a str,
    number: usize,
}

impl Update {
    fn new(given: &Given) -> Self {
        let (is_test, mut folders) = (given.has("testmode"), data_folders());
        if is_test {
            folders[0] = env::home_dir().unwrap_or_default().join(".qttest/share");
        }
        Self { done: Config::open(DONE), folders, is_test, is_check: given.has("check"), says_more: given.has("debug"), start: Instant::now(), skips: false, arguments: Vec::new() }
    }

    fn say(&self, what: impl FnOnce() -> String) {
        if self.says_more {
            eprintln!("{LOG}: {}", what());
        }
    }

    fn say_at(&self, place: &Place, what: &str) { self.say(|| format!("{} : {} :' {} ':  {what}", quoted(place.file), place.number, quoted(place.line))); }

    fn all(&mut self, given: &Given) {
        if self.says_more {
            eprintln!("Automatically enabled the debug logging category {LOG}");
        }
        if let Some(name) = given.value("check") {
            match self.find(name) {
                Some(file) => _ = self.file(&file),
                None => {
                    eprintln!("File '{name}' not found.");
                    self.say(|| format!("File {} passed on command line not found", quoted(name)));
                }
            }
        } else if !given.words.is_empty() {
            _ = given.words.iter().try_for_each(|f| self.file(Path::new(f)));
        } else if self.is_test {
            eprintln!("Test mode enabled, but no files given.");
        } else if !self.done.get(TOP, "autoUpdateDisabled", false) {
            let all = self.new_ones();
            if all.iter().try_for_each(|f| self.file(f)).is_some() && !self.done.get(TOP, "updateInfoAdded", false) {
                self.done.set(TOP, "updateInfoAdded", &true);
                self.save();
            }
        }
    }

    fn save(&mut self) {
        if let Err(e) = self.done.save() {
            eprintln!("What is done is forgotten: {e:#}");
        }
    }

    fn find(&self, name: &str) -> Option<PathBuf> { self.folders.iter().map(|f| f.join(FOLDER).join(name.trim_start_matches('/'))).find(|f| f.is_file()) }

    /// Files that nobody has looked at since they changed, or where nothing has been done yet
    fn new_ones(&self) -> Vec<PathBuf> {
        let mut all = Vec::new();
        for folder in self.folders.iter().map(|f| f.join(FOLDER)) {
            for name in names_in(&folder, false, |f| f.to_string_lossy().to_lowercase().ends_with(".upd") && f.exists()) {
                let file = folder.join(&name);
                let (made, changed) = times(&file);
                let time = |key| self.done.get(&name, key, 0i64);
                let is_done = !self.done.get(&name, "done", String::new()).is_empty();
                if time("ctime") != 0 && time("ctime") != made.unwrap_or_default() || time("mtime") != changed || time("mtime") != 0 && !is_done {
                    all.push(file);
                }
            }
        }
        all
    }

    /// Nothing if there is no time left. Otherwise nothing that is in a file can stop the next one.
    fn file(&mut self, file: &Path) -> Option<()> {
        let path = file.to_string_lossy().into_owned();
        let name = path.rsplit('/').next().unwrap_or_default();
        let bytes = fs::metadata(file).ok().filter(|m| m.is_file() && m.len() < MOST).and_then(|_| fs::read(file).ok());
        let Some(bytes) = bytes else {
            eprintln!("Could not open update-file '{path}'.");
            return Some(());
        };
        self.say(|| format!("Checking update-file {} for new updates", quoted(&path)));
        // KDE's still knows the last update of the file before this one, and writes down that this one had it, too. If it has
        // one with the same name, that never runs.
        let (mut now, mut is_new, mut number) = (None, false, 0);
        let text = text(&bytes);
        for line in text.lines().map(str::trim) {
            if let Some(version) = line.strip_prefix("Version=") {
                if version != "6" {
                    eprintln!("{LOG}: {path} defined {line} but Version=6 was expected");
                    return Some(());
                }
                is_new = true;
                continue;
            }
            number += 1;
            if line.is_empty() || line.starts_with('#') {
                continue;
            } else if let Some(id) = line.strip_prefix("Id=") {
                if !is_new {
                    self.say(|| format!("Missing 'Version=6', file '{path}' will be skipped."));
                    break;
                }
                self.finish(name, now);
                if id.is_empty() {
                    continue;
                }
                self.skips = !self.is_check && self.ids(name).iter().any(|d| d == id);
                if !self.skips {
                    self.say(|| format!("{} : {} {}", quoted(name), if self.is_check { "Checking update" } else { "Found new update" }, quoted(id)));
                    now = Some(id);
                }
            } else if self.skips {
                continue;
            } else if let Some(script) = line.strip_prefix("Script=") {
                self.skips = !self.script(script, &Place { file: name, line, number })?;
                self.arguments.clear();
            } else if let Some(arguments) = line.strip_prefix("ScriptArguments=") {
                self.arguments = split(arguments);
            } else {
                self.say_at(&Place { file: name, line, number }, "Parse error");
            }
        }
        self.finish(name, now);
        if !self.is_test {
            let (made, changed) = times(file);
            if let Some(made) = made {
                self.done.set(name, "ctime", &made);
            }
            self.done.set(name, "mtime", &changed);
            self.save();
        }
        Some(())
    }

    fn ids(&self, file: &str) -> Vec<String> { self.done.get(file, "done", Vec::new()) }

    /// Remembers that everything for this update has been done.
    fn finish(&mut self, file: &str, id: Option<&str>) {
        let Some(id) = id.filter(|_| !self.skips && !self.is_test) else { return };
        let mut ids = self.ids(file);
        if ids.iter().all(|d| d != id) {
            ids.push(id.into());
            self.done.set(file, "done", &ids);
            self.save();
        }
    }

    /// Whether it ran. How it ended doesn't matter: it wouldn't end in another way the next time. Nothing if there is no
    /// time left.
    fn script(&self, script: &str, place: &Place) -> Option<bool> {
        let (name, interpreter) = script.split_once(',').map_or((script, ""), |(s, i)| (s, i.trim()));
        let name = name.trim();
        if name.is_empty() {
            self.say_at(place, "Script fails to specify filename");
            return Some(false);
        }
        let program = || Some(Path::new(PROGRAMS).join(name.trim_start_matches('/'))).filter(|p| p.exists()).or_else(|| executable(name));
        let Some(path) = self.find(name).or_else(|| program().filter(|_| interpreter.is_empty())) else {
            self.say_at(place, &format!("Script {} not found", quoted(name)));
            return Some(false);
        };
        let shown = || format!("{} : Running script {}", quoted(place.file), quoted(name));
        self.say(|| if self.arguments.is_empty() { shown() } else { format!("{} with arguments QList({})", shown(), self.arguments.iter().map(|a| quoted(a)).collect::<Vec<_>>().join(", ")) });
        let mut command = Command::new(&path);
        if !interpreter.is_empty() {
            let Some(interpreter) = executable(interpreter) else {
                self.say_at(place, &format!("Cannot find interpreter {}", quoted(interpreter)));
                return Some(false);
            };
            command = Command::new(interpreter);
            command.arg(&path);
        }
        let shown = quoted(&command.get_program().to_string_lossy());
        self.say(|| format!("About to run {shown}"));
        self.say(|| format!("Script contents is:\n {}", quoted_bytes(&fs::read(&path).unwrap_or_default())));
        let left = LIMIT.checked_sub(self.start.elapsed())?;
        match run(command.args(&self.arguments), left.min(PATIENCE)) {
            Some(true) => self.say(|| format!("Successfully ran {shown}")),
            Some(false) => self.say(|| format!("{} : !! An error occurred while running {shown}", quoted(place.file))),
            None if self.start.elapsed() >= LIMIT => return None,
            None => {
                self.say_at(place, &format!("update script did not terminate within 60 seconds: {shown}"));
                return Some(false);
            }
        }
        Some(true)
    }
}

/// Whether it has done well, or nothing if it doesn't start or doesn't end. For KDE's, a script that reads something waits
/// for good. Here there is just nothing to read.
fn run(command: &mut Command, patience: Duration) -> Option<bool> {
    let start = Instant::now();
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().ok()?;
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status.success());
        } else if start.elapsed() > patience {
            // With everything that it has started. Whoever hangs in the disk doesn't even hear that, so nobody waits for it.
            _ = i32::try_from(child.id()).ok().and_then(Pid::from_raw).map(|group| kill_process_group(group, Signal::KILL));
            return None;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// When it was made, if the disk knows that, and when it was changed
fn times(file: &Path) -> (Option<i64>, i64) {
    let seconds = |t: SystemTime| t.duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    fs::metadata(file).map_or((None, 0), |m| (m.created().ok().map(seconds), m.mtime()))
}

/// Each byte is a letter, unless the file says at its beginning that it is something else.
fn text(bytes: &[u8]) -> String { bytes.strip_prefix(b"\xef\xbb\xbf").map_or_else(|| bytes.iter().map(|b| char::from(*b)).collect(), |b| String::from_utf8_lossy(b).into_owned()) }

/// Quotation marks hold words together, and three of them are one that is meant.
fn split(line: &str) -> Vec<String> {
    let (mut all, mut now, mut marks, mut is_inside) = (Vec::new(), String::new(), 0, false);
    for c in line.chars() {
        if c == '"' {
            marks += 1;
            if marks == 3 {
                marks = 0;
                now.push(c);
            }
            continue;
        }
        is_inside ^= marks == 1;
        marks = 0;
        if is_inside || !c.is_whitespace() {
            now.push(c);
        } else if !now.is_empty() {
            all.push(std::mem::take(&mut now));
        }
    }
    all.extend(Some(now).filter(|n| !n.is_empty()));
    all
}

/// As Qt shows text to developers
fn quoted(text: &str) -> String { format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\t', "\\t")) }

fn quoted_bytes(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    let mut was_number = false;
    for b in bytes {
        let is_number = !matches!(b, 8 | 12 | b'\n' | b'\r' | b'\t' | b'\\' | b'"' | 0x20..=0x7e);
        // Otherwise the next letter would belong to the number.
        if was_number && !is_number && b.is_ascii_hexdigit() {
            out += "\"\"";
        }
        out += &match b {
            8 => "\\b".into(),
            12 => "\\f".into(),
            _ if is_number => format!("\\x{b:02X}"),
            _ => b.escape_ascii().to_string().replace("\\'", "'"),
        };
        was_number = is_number;
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(split("a  \"b c\" d\"e f\"g \"\"\"h\"\"\""), ["a", "b c", "de fg", "\"h\""]);
        assert_eq!(split("\"a \"\" b\""), ["a  b"]);
        assert!(split(" ").is_empty() && split("\"\"").is_empty());
    }

    #[test]
    fn shown() {
        assert_eq!(quoted_bytes(b"a\n'\"\\\xc3a\x01g\x08"), r#""a\n'\"\\\xC3""a\x01g\b""#);
        assert_eq!(text(b"\xef\xbb\xbf\xc3\xbc"), "\u{fc}");
        assert_eq!(text(b"\xfc"), "\u{fc}");
    }
}
