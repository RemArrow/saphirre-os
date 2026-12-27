// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands behind the name of a tool. Everything is read, complained about and explained as by Qt's QCommandLineParser,
//! which all of KDE's tools use: scripts depend on that.
use saphirre_kde::qt;
use std::ffi::OsString;
use std::iter;

#[derive(Clone, Copy)]
pub struct Option {
    pub names: &'static [&'static str],
    pub about: &'static str,
    /// What the value is called, if it has one
    pub value: &'static str,
    /// Without the option
    pub usual: &'static str,
}

pub const HELP: [Option; 2] = [
    flag(&["h", "help"], "Displays help on commandline options."),
    flag(&["help-all"], "Displays help, including generic Qt options."),
];
/// The only one of Qt's own that every program has. It means nothing to us.
const DEBUGGER: &str = "qmljsdebugger";
/// And those of programs with windows
const WINDOW: [Option; 9] = [
    with(&["platform"], "QPA plugin. See QGuiApplication documentation for available options for each plugin.", "platformName[:options]", ""),
    with(&["platformpluginpath"], "Path to the platform plugins.", "path", ""),
    with(&["platformtheme"], "Platform theme.", "theme", ""),
    with(&["plugin"], "Additional plugins to load, can be specified multiple times.", "plugin", ""),
    with(&["qwindowgeometry"], "Window geometry for the main window, using the X11-syntax, like 100x100+50+50.", "geometry", ""),
    with(&["qwindowicon"], "Default window icon.", "icon", ""),
    with(&["qwindowtitle"], "Title of the first window.", "title", ""),
    flag(&["reverse"], "Sets the application's layout direction to Qt::RightToLeft (debugging helper)."),
    with(&["session"], "Restores the application from an earlier session.", "session", ""),
];
const QTS: Option = with(&[DEBUGGER], "Activates the QML/JS debugger with a specified port. The value must be of format port:1234[,block]. \"block\" makes the application wait for a connection.", "value", "");

pub const fn flag(names: &'static [&'static str], about: &'static str) -> Option { with(names, about, "", "") }

pub const fn with(names: &'static [&'static str], about: &'static str, value: &'static str, usual: &'static str) -> Option { Option { names, about, value, usual } }

pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// Some have it for `-v`.
    pub version: &'static str,
    pub options: &'static [Option],
    /// What comes without a dash: how it is called, what it is, and how the first line shows it
    pub words: &'static [[&'static str; 3]],
    /// Qt has more options of its own for these, also if they never show one.
    pub has_window: bool,
}

/// Everything that a tool says at once, and its exit code
#[derive(Debug, PartialEq, Eq)]
pub struct End {
    pub text: Vec<u8>,
    pub complaint: String,
    pub code: u8,
}

impl End {
    pub fn code(code: u8) -> Self { Self { text: Vec::new(), complaint: String::new(), code } }

    /// One line
    pub fn says(text: impl Into<Vec<u8>>) -> Self {
        let mut text = text.into();
        text.push(b'\n');
        Self { text, ..Self::code(0) }
    }

    pub fn complains(complaint: impl Into<String>, code: u8) -> Self { Self { complaint: complaint.into() + "\n", ..Self::code(code) } }
}

pub struct Given {
    tool: &'static Tool,
    /// The name of the program as somebody has typed it, and everything after that
    pub all: Vec<String>,
    pub words: Vec<String>,
    /// With the number of the option
    values: Vec<(usize, String)>,
}

impl Tool {
    pub const NONE: Self = Self { name: "", about: "", version: "", options: &[], words: &[], has_window: false };

    /// What somebody wants, or the end if that is only help or makes no sense.
    pub fn read(&'static self, arguments: impl Iterator<Item = OsString>) -> Result<Given, End> {
        let mut given = Given { tool: self, all: self.without_qts(arguments.map(|a| qt::text(a.as_encoded_bytes()))), words: Vec::new(), values: Vec::new() };
        let (mut unknown, mut wrong) = (Vec::new(), String::new());
        let mut rest = given.all.iter().skip(1);
        while let Some(argument) = rest.next() {
            if argument == "--" {
                given.words.extend(rest.by_ref().cloned());
            } else if let Some(option) = argument.strip_prefix("--") {
                let (name, value) = option.split_once('=').map_or((option, None), |(n, v)| (n, Some(v)));
                match self.find(name) {
                    Some(n) => match self.value(n, argument, value, &mut rest) {
                        Ok(value) => given.values.push((n, value)),
                        Err(e) => wrong = e,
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
                        match self.value(n, argument, after.strip_prefix('='), &mut rest) {
                            Ok(value) => given.values.push((n, value)),
                            Err(e) => wrong = e,
                        }
                        break;
                    }
                    given.values.push((n, String::new()));
                }
            } else {
                given.words.push(argument.clone());
            }
        }
        if wrong.is_empty() && !unknown.is_empty() {
            wrong = if unknown.len() == 1 { format!("Unknown option '{}'.", unknown[0]) } else { format!("Unknown options: {}.", unknown.join(", ")) };
        }
        let name = given.name();
        if !wrong.is_empty() {
            return Err(End::complains(format!("{name}: {wrong}"), 1));
        } else if given.has("version") {
            return Err(End::says(format!("{name} {}", self.version)));
        } else if given.has("help") {
            return Err(End { text: self.help(&given.all[0], &[]).into(), ..End::code(0) });
        } else if given.has("help-all") {
            let more: Vec<_> = iter::once(QTS).chain(WINDOW.into_iter().filter(|_| self.has_window)).collect();
            return Err(End { text: self.help(&given.all[0], &more).into(), ..End::code(0) });
        }
        Ok(given)
    }

    /// Qt takes away what is for itself, with one dash or two.
    fn without_qts(&self, all: impl Iterator<Item = String>) -> Vec<String> {
        let mut all = all.peekable();
        let mut out: Vec<String> = all.next().into_iter().collect();
        while let Some(argument) = all.next() {
            let name = argument.strip_prefix("--").or(argument.strip_prefix('-')).unwrap_or_default();
            let is_debugger = name.starts_with("qmljsdebugger=") || name == DEBUGGER && all.peek().is_some();
            let window = WINDOW.iter().find(|o| self.has_window && o.names[0] == name).filter(|o| o.value.is_empty() || all.peek().is_some());
            if name == DEBUGGER && is_debugger || window.is_some_and(|o| !o.value.is_empty()) {
                all.next();
            } else if !is_debugger && window.is_none() {
                out.push(argument);
            }
        }
        out
    }

    fn find(&self, name: &str) -> std::option::Option<usize> { self.options.iter().position(|o| o.names.contains(&name)) }

    fn value<'a>(&self, option: usize, argument: &str, value: std::option::Option<&str>, rest: &mut impl Iterator<Item = &'a String>) -> Result<String, String> {
        match (self.options[option].value.is_empty(), value) {
            (false, Some(value)) => Ok(value.into()),
            // Whatever comes next is the value, also if it looks like an option.
            (false, None) => rest.next().cloned().ok_or_else(|| format!("Missing value after '{argument}'.")),
            (true, Some(_)) => Err(format!("Unexpected value after '{}'.", argument.split('=').next().unwrap_or_default())),
            (true, None) => Ok(String::new()),
        }
    }

    fn help(&self, program: &str, more: &[Option]) -> String {
        let options = || self.options.iter().chain(more);
        let title = |o: &Option| {
            let names = o.names.iter().map(|n| if n.len() == 1 { format!("-{n}") } else { format!("--{n}") }).collect::<Vec<_>>().join(", ");
            if o.value.is_empty() { names } else { format!("{names} <{}>", o.value) }
        };
        let words: String = self.words.iter().map(|[_, _, shown]| format!(" {shown}")).collect();
        let width = 50.min(1 + options().map(|o| title(o).len()).max().unwrap_or_default());
        let about = if self.about.is_empty() { String::new() } else { format!("{}\n", self.about) };
        let mut out = format!("Usage: {program} [options]{words}\n{about}\nOptions:\n");
        options().for_each(|o| lines(&mut out, &title(o), width, o.about));
        if !self.words.is_empty() {
            out += "\nArguments:\n";
            self.words.iter().for_each(|[name, about, _]| lines(&mut out, name, width, about));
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

    /// All that somebody has said, or the usual one
    pub fn values(&self, option: &str) -> Vec<&str> {
        let Some(n) = self.tool.find(option) else { return Vec::new() };
        let all: Vec<_> = self.values.iter().filter(|(o, _)| *o == n).map(|(_, v)| &**v).collect();
        let usual = self.tool.options[n].usual;
        if all.is_empty() && !usual.is_empty() { vec![usual] } else { all }
    }

    /// The last one counts.
    pub fn value(&self, option: &str) -> std::option::Option<&str> { self.values(option).pop() }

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
        options: &[flag(&["h", "help"], "Help."), flag(&["help-all"], "More."), with(&["f", "file"], "A file with a name that is so long that nobody can read all of it in one line", "file", ""), with(&["group"], "", "group", "KDE")],
        words: &[["value", "What to write", "value"]],
        ..Tool::NONE
    };

    fn read(words: &[&str]) -> Result<Given, End> { TOOL.read(iter::once("/bin/tool").chain(words.iter().copied()).map(OsString::from)) }

    #[test]
    fn values() {
        let given = read(&["--file", "--help", "a", "--file=b=c", "-", "-fd", "--", "--help"]).ok().unwrap();
        assert_eq!((given.values("file"), given.value("group"), given.has("group"), given.has("help")), (vec!["--help", "b=c", "d"], Some("KDE"), false, false));
        assert_eq!(given.words, ["a", "-", "--help"]);
        let given = read(&["-qmljsdebugger", "x", "--qmljsdebugger=y", "-f=", "-f", "z", "--qmljsdebugger"]);
        assert_eq!(given.err().map(|e| e.complaint).unwrap(), "tool: Unknown option 'qmljsdebugger'.\n");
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
            assert_eq!(read(words).err().unwrap(), End::complains(format!("tool: {complaint}"), 1));
        }
    }

    #[test]
    fn help() {
        let text = String::from_utf8(read(&["-h"]).err().unwrap().text).unwrap();
        let options = "  -h, --help         Help.\n  --help-all         More.\n  -f, --file <file>  A file with a name that is so long that nobody can read\n                     all of it in one line\n  --group <group>\n";
        assert_eq!(text, format!("Usage: /bin/tool [options] value\n\nOptions:\n{options}\nArguments:\n  value              What to write\n"));
    }
}
