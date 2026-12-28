// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands behind the name of a program. Everything is read, complained about and explained as by Qt's
//! QCommandLineParser, in the user's language: scripts depend on the one, people on the other.
use crate::qt;
use crate::text::{QtTexts, Texts, fill};
use std::ffi::OsString;
use std::iter;

/// Who has written the texts of an option, and so its translations
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Program,
    Qt,
    /// Of the library that has the program's name and authors
    About,
}

#[derive(Clone, Copy)]
pub struct Option {
    pub names: &'static [&'static str],
    pub about: &'static str,
    /// What the value is called, if it has one
    pub value: &'static str,
    /// Without the option
    pub usual: &'static str,
    pub whose: Whose,
}

pub const fn flag(names: &'static [&'static str], about: &'static str) -> Option { with(names, about, "") }

pub const fn with(names: &'static [&'static str], about: &'static str, value: &'static str) -> Option { Option { names, about, value, usual: "", whose: Whose::Program } }

pub const fn usually(usual: &'static str, option: Option) -> Option { Option { usual, ..option } }

const fn of(whose: Whose, option: Option) -> Option { Option { whose, ..option } }

pub const HELP: Option = of(Whose::Qt, flag(&["h", "help"], "Displays help on commandline options."));
pub const HELP_ALL: Option = of(Whose::Qt, flag(&["help-all"], "Displays help, including generic Qt options."));
pub const VERSION: Option = of(Whose::Qt, flag(&["v", "version"], "Displays version information."));
/// What the programs of KDE have that know their authors, after the three above
pub const AUTHOR: Option = of(Whose::About, flag(&["author"], "Show author information."));
pub const LICENSE: Option = of(Whose::About, flag(&["license"], "Show license information."));
pub const ENTRY: Option = of(Whose::About, with(&["desktopfile"], "The base file name of the desktop entry for this application.", "file name"));

/// The only one of Qt's own that every program has. It means nothing to us.
const DEBUGGER: &str = "qmljsdebugger";
/// And those of programs with windows
const WINDOW: [Option; 9] = [
    with(&["platform"], "QPA plugin. See QGuiApplication documentation for available options for each plugin.", "platformName[:options]"),
    with(&["platformpluginpath"], "Path to the platform plugins.", "path"),
    with(&["platformtheme"], "Platform theme.", "theme"),
    with(&["plugin"], "Additional plugins to load, can be specified multiple times.", "plugin"),
    with(&["qwindowgeometry"], "Window geometry for the main window, using the X11-syntax, like 100x100+50+50.", "geometry"),
    with(&["qwindowicon"], "Default window icon.", "icon"),
    with(&["qwindowtitle"], "Title of the first window.", "title"),
    flag(&["reverse"], "Sets the application's layout direction to Qt::RightToLeft (debugging helper)."),
    with(&["session"], "Restores the application from an earlier session.", "session"),
];
const QTS: Option = with(&[DEBUGGER], "Activates the QML/JS debugger with a specified port. The value must be of format port:1234[,block]. \"block\" makes the application wait for a connection.", "value");

pub struct Tool {
    /// What it calls itself, or nothing for the name that it is called by
    pub name: &'static str,
    /// Of its translations
    pub domain: &'static str,
    pub about: &'static str,
    pub version: &'static str,
    pub options: &'static [Option],
    /// What comes without a dash: how it is called, what it is, and how the first line shows it
    pub words: &'static [[&'static str; 3]],
    /// Qt has more options of its own for these, also if they never show one.
    pub has_window: bool,
    /// The first word ends the options. Everything after it belongs to another program.
    pub ends_at_word: bool,
}

/// Everything that a program says at once, and its exit code
#[derive(Debug, Default, PartialEq, Eq)]
pub struct End {
    pub text: Vec<u8>,
    pub complaint: String,
    pub code: u8,
}

impl End {
    pub fn code(code: u8) -> Self { Self { code, ..Self::default() } }

    /// One line
    pub fn says(text: impl Into<Vec<u8>>) -> Self {
        let mut text = text.into();
        text.push(b'\n');
        Self { text, ..Self::default() }
    }

    pub fn complains(complaint: impl Into<String>, code: u8) -> Self { Self { complaint: complaint.into() + "\n", ..Self::code(code) } }
}

pub struct Given {
    tool: &'static Tool,
    /// The name of the program as somebody has typed it, and everything after that but what was for Qt
    pub all: Vec<String>,
    pub words: Vec<String>,
    /// What draws the windows, if somebody has said so
    pub platform: std::option::Option<String>,
    /// With the number of the option
    values: Vec<(usize, String)>,
}

impl Tool {
    pub const NONE: Self = Self { name: "", domain: "", about: "", version: "", options: &[], words: &[], has_window: false, ends_at_word: false };

    /// Those of Qt. A program without texts of its own in other languages doesn't load them.
    fn qts(&self) -> QtTexts { if self.domain.is_empty() { QtTexts::none() } else { QtTexts::of_qt() } }

    /// What somebody wants, or the end if that is only help or makes no sense.
    pub fn read(&'static self, arguments: impl Iterator<Item = OsString>) -> Result<Given, End> {
        let mut platform = None;
        let all = self.without_qts(arguments.map(|a| qt::text(a.as_encoded_bytes())), &mut platform);
        let mut given = Given { tool: self, all, words: Vec::new(), platform, values: Vec::new() };
        let texts = self.qts();
        let say = |text: &str, name: &str| fill(&texts.get("", text), &[name]);
        let (mut unknown, mut wrong) = (Vec::new(), String::new());
        let mut rest = given.all.iter().skip(1);
        // Who has no options takes everything as it is.
        if self.options.is_empty() {
            given.words.extend(rest.by_ref().cloned());
        }
        while let Some(argument) = rest.next() {
            if argument == "--" {
                given.words.extend(rest.by_ref().cloned());
            } else if let Some(option) = argument.strip_prefix("--") {
                let (name, value) = option.split_once('=').map_or((option, None), |(n, v)| (n, Some(v)));
                match self.find(name) {
                    Some(n) => match self.value(n, value, &mut rest) {
                        Ok(value) => given.values.push((n, value)),
                        Err(text) => wrong = say(text, argument.split('=').next().unwrap_or_default()),
                    },
                    None => unknown.push(name.to_owned()),
                }
            } else if let Some(letters) = argument.strip_prefix('-').filter(|l| !l.is_empty()) {
                // Several with one letter can stand together. Qt cuts letters outside of the usual planes in two.
                for (at, c) in letters.char_indices().flat_map(|(at, c)| iter::repeat_n((at, c), c.len_utf16())) {
                    let Some(n) = self.find(c.encode_utf8(&mut [0; 4])) else {
                        unknown.push(if c.len_utf16() == 1 { c.into() } else { "\u{fffd}".into() });
                        continue;
                    };
                    let after = &letters[at + c.len_utf8()..];
                    let has_value = !self.options[n].value.is_empty();
                    if has_value && !after.is_empty() {
                        given.values.push((n, after.strip_prefix('=').unwrap_or(after).into()));
                        break;
                    } else if has_value || after.is_empty() || after.starts_with('=') {
                        match self.value(n, after.strip_prefix('='), &mut rest) {
                            Ok(value) => given.values.push((n, value)),
                            Err(text) => wrong = say(text, argument.split('=').next().unwrap_or_default()),
                        }
                        break;
                    }
                    given.values.push((n, String::new()));
                }
            } else {
                given.words.push(argument.clone());
                if self.ends_at_word {
                    given.words.extend(rest.by_ref().cloned());
                }
            }
        }
        if wrong.is_empty() && !unknown.is_empty() {
            wrong = say(if unknown.len() == 1 { "Unknown option '%1'." } else { "Unknown options: %1." }, &unknown.join(", "));
        }
        let name = given.name();
        if !wrong.is_empty() {
            return Err(End::complains(format!("{name}: {wrong}"), 1));
        } else if given.has("version") {
            return Err(End::says(format!("{name} {}", self.version)));
        } else if given.has("help") {
            return Err(End { text: self.help(&given.all[0], &[]).into(), ..End::default() });
        } else if given.has("help-all") {
            let more: Vec<_> = iter::once(QTS).chain(WINDOW.into_iter().filter(|_| self.has_window)).map(|o| of(Whose::Qt, o)).collect();
            return Err(End { text: self.help(&given.all[0], &more).into(), ..End::default() });
        }
        Ok(given)
    }

    /// Qt takes away what is for itself, with one dash or two.
    fn without_qts(&self, all: impl Iterator<Item = String>, platform: &mut std::option::Option<String>) -> Vec<String> {
        let mut all = all.peekable();
        let mut out: Vec<String> = all.next().into_iter().collect();
        while let Some(argument) = all.next() {
            let name = argument.strip_prefix("--").or(argument.strip_prefix('-')).unwrap_or_default();
            let is_debugger = name.starts_with("qmljsdebugger=") || name == DEBUGGER && all.peek().is_some();
            let window = WINDOW.iter().find(|o| self.has_window && o.names[0] == name).filter(|o| o.value.is_empty() || all.peek().is_some());
            if name == DEBUGGER && is_debugger || window.is_some_and(|o| !o.value.is_empty()) {
                let value = all.next();
                if name == "platform" {
                    *platform = value;
                }
            } else if !is_debugger && window.is_none() {
                out.push(argument);
            }
        }
        out
    }

    fn find(&self, name: &str) -> std::option::Option<usize> { self.options.iter().position(|o| o.names.contains(&name)) }

    fn value<'a>(&self, option: usize, value: std::option::Option<&str>, rest: &mut impl Iterator<Item = &'a String>) -> Result<String, &'static str> {
        match (self.options[option].value.is_empty(), value) {
            (false, Some(value)) => Ok(value.into()),
            // Whatever comes next is the value, also if it looks like an option.
            (false, None) => rest.next().cloned().ok_or("Missing value after '%1'."),
            (true, Some(_)) => Err("Unexpected value after '%1'."),
            (true, None) => Ok(String::new()),
        }
    }

    fn help(&self, program: &str, more: &[Option]) -> String {
        let (own, qts, about) = (Texts::load(self.domain), self.qts(), QtTexts::load("kcoreaddons6_qt"));
        let say = |whose: Whose, text: &str| match whose {
            _ if text.is_empty() => String::new(),
            Whose::Program => own.get("", text),
            Whose::Qt => qts.get("", text),
            Whose::About => about.get("", text),
        };
        let qt = |text: &str| say(Whose::Qt, text);
        let title = |o: &Option| {
            let names = o.names.iter().map(|n| if n.len() == 1 { format!("-{n}") } else { format!("--{n}") }).collect::<Vec<_>>().join(", ");
            if o.value.is_empty() { names } else { format!("{names} <{}>", say(if o.whose == Whose::About { o.whose } else { Whose::Program }, o.value)) }
        };
        let options: Vec<_> = self.options.iter().chain(more).map(|o| (title(o), say(o.whose, o.about))).collect();
        let words: String = self.words.iter().map(|[_, _, shown]| format!(" {}", say(Whose::Program, shown))).collect();
        let width = 50.min(1 + options.iter().map(|(title, _)| title.chars().count()).max().unwrap_or_default());
        let line = if self.about.is_empty() { String::new() } else { say(Whose::Program, self.about) + "\n" };
        let mut out = format!("{}\n{line}\n{}\n", fill(&qt("Usage: %1"), &[&format!("{program} {}{words}", qt("[options]"))]), qt("Options:"));
        options.iter().for_each(|(title, about)| lines(&mut out, title, width, about));
        if !self.words.is_empty() {
            out += &format!("\n{}\n", qt("Arguments:"));
            self.words.iter().for_each(|[name, about, _]| lines(&mut out, name, width, &say(Whose::Program, about)));
        }
        out
    }
}

impl Given {
    /// What the program calls itself: without the folder
    pub fn name(&self) -> &str {
        if self.tool.name.is_empty() { self.all[0].rsplit('/').next().unwrap_or_default() } else { self.tool.name }
    }

    pub fn has(&self, option: &str) -> bool { self.tool.find(option).is_some_and(|n| self.values.iter().any(|(o, _)| *o == n)) }

    /// The last one counts.
    pub fn value(&self, option: &str) -> std::option::Option<&str> { self.values(option).pop() }

    /// All that somebody has said, or the usual one
    pub fn values(&self, option: &str) -> Vec<&str> {
        let Some(n) = self.tool.find(option) else { return Vec::new() };
        let all: Vec<_> = self.values.iter().filter(|(o, _)| *o == n).map(|(_, v)| &**v).collect();
        let usual = self.tool.options[n].usual;
        if all.is_empty() && !usual.is_empty() { vec![usual] } else { all }
    }

    /// What to do when something is missing
    pub fn help(&self, code: u8) -> End { End { text: self.tool.help(&self.all[0], &[]).into(), ..End::code(code) } }
}

/// Two columns, 79 letters wide. Breaks lines where Qt does.
fn lines(out: &mut String, title: &str, width: usize, about: &str) {
    let (max, about) = (79 - 3 - width, about.chars().collect::<Vec<_>>());
    let mut title = title.chars();
    let (mut start, mut space, mut count, mut at) = (0, None, 0, 0);
    while at < about.len() {
        count += 1;
        if about[at].is_whitespace() {
            space = Some(at);
        }
        let end = match space {
            Some(space) if count > max => Some((space, space + 1)),
            None if count >= max => Some((at + 1, at + 1)),
            _ if at + 1 == about.len() => Some((at + 1, at + 1)),
            _ => (about[at] == '\n').then_some((at, at + 1)),
        };
        if let Some((end, next)) = end {
            let (title, text) = (title.by_ref().take(width).collect::<String>(), about[start..end].iter().collect::<String>());
            *out += &format!("  {title:width$} {text}\n");
            (space, count) = (None, 0);
            start = next + usize::from(about.get(next).is_some_and(|c| c.is_whitespace()));
            at = start;
        }
        at += 1;
    }
    while title.as_str() != "" {
        *out += &format!("  {}\n", title.by_ref().take(width).collect::<String>());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOOL: Tool = Tool {
        options: &[HELP, usually("KDE", with(&["group"], "", "group")), flag(&["all"], "More."), with(&["f", "file"], "A file with a name that is so long that nobody can read all of it in one line", "file")],
        words: &[["value", "What to write", "value"]],
        has_window: true,
        ..Tool::NONE
    };
    const RUNNER: Tool = Tool { ends_at_word: true, ..TOOL };

    fn read(tool: &'static Tool, words: &[&str]) -> Result<Given, End> { tool.read(iter::once("/bin/tool").chain(words.iter().copied()).map(OsString::from)) }

    #[test]
    fn values() {
        let given = read(&TOOL, &["--file", "--help", "a", "--file=b=c", "-platform", "offscreen", "-", "-fd", "--", "--help"]).ok().unwrap();
        assert_eq!((given.values("file"), given.has("help"), given.platform.as_deref()), (vec!["--help", "b=c", "d"], false, Some("offscreen")));
        assert_eq!((given.value("file"), given.value("group"), given.has("group"), given.value("all")), (Some("d"), Some("KDE"), false, None));
        assert_eq!(given.words, ["a", "-", "--help"]);
        let given = read(&RUNNER, &["--all", "ls", "--all", "-x", "--"]).ok().unwrap();
        assert_eq!((given.has("all"), given.words), (true, ["ls", "--all", "-x", "--"].map(str::to_owned).to_vec()));
    }

    #[test]
    fn mistakes() {
        for (words, complaint) in [
            (&["--x"] as &[&str], "Unknown option 'x'."),
            (&["-xh", "--y=1", "---z"], "Unknown options: x, y, -z."),
            (&["-\u{1f43e}"], "Unknown options: \u{fffd}, \u{fffd}."),
            (&["--file"], "Missing value after '--file'."),
            (&["--x", "-h=5", "--help"], "Unexpected value after '-h'."),
        ] {
            assert_eq!(read(&TOOL, words).err().unwrap(), End::complains(format!("tool: {complaint}"), 1));
        }
    }

    #[test]
    fn help() {
        let text = String::from_utf8(read(&TOOL, &["-h"]).err().unwrap().text).unwrap();
        let options = "  -h, --help         Displays help on commandline options.\n  --group <group>\n  --all              More.\n  -f, --file <file>  A file with a name that is so long that nobody can read\n                     all of it in one line\n";
        assert_eq!(text, format!("Usage: /bin/tool [options] value\n\nOptions:\n{options}\nArguments:\n  value              What to write\n"));
    }
}
