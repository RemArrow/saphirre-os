// SPDX-FileCopyrightText: 2013 Laszlo Papp <lpapp@kde.org>
// SPDX-FileCopyrightText: 2013 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What people write behind the name of a command, and the help that it shows. After Qt's `QCommandLineParser`, because
//! scripts rely on the ways that it takes.
use super::{VERSION, complain, leave, say};
use saphirre_kde::text::{QtTexts, fill};
use std::env;

/// The start of a line in the help
const EDGE: &str = "  ";
/// Lines aren't longer than this.
const WIDTH: usize = 79;
/// Longer names go on in the next line.
const WIDEST: usize = 50;

pub struct Choice {
    /// Short and long ones. The last one is what we call it.
    names: &'static [&'static str],
    /// What its value is called, if it wants one
    value: String,
    help: String,
}

impl Choice {
    fn name(&self) -> &'static str { self.names.last().copied().unwrap_or_default() }
}

struct Argument {
    name: String,
    /// How it looks in the line that shows how to call the program
    form: String,
    help: String,
}

pub struct Program {
    /// How it calls itself when something is wrong
    name: &'static str,
    about: String,
    choices: Vec<Choice>,
    arguments: Vec<Argument>,
    qt: QtTexts,
}

/// What somebody has written
#[derive(Debug, Default, PartialEq)]
pub struct Given {
    set: Vec<&'static str>,
    values: Vec<(&'static str, String)>,
    pub rest: Vec<String>,
}

impl Given {
    pub fn has(&self, name: &str) -> bool { self.set.contains(&name) }

    /// The last one counts.
    pub fn value(&self, name: &str) -> Option<&str> { self.values(name).pop() }

    pub fn values(&self, name: &str) -> Vec<&str> { self.values.iter().filter(|v| v.0 == name).map(|v| &*v.1).collect() }
}

impl Program {
    pub fn new(name: &'static str, about: String) -> Self { Self { name, about, choices: Vec::new(), arguments: Vec::new(), qt: QtTexts::of_qt() } }

    pub fn choice(mut self, names: &'static [&'static str], value: &str, help: String) -> Self {
        self.choices.push(Choice { names, value: value.into(), help });
        self
    }

    pub fn argument(mut self, name: &str, form: &str, help: String) -> Self {
        self.arguments.push(Argument { name: name.into(), form: form.into(), help });
        self
    }

    pub fn with_help(self) -> Self {
        let [help, all] = ["Displays help on commandline options.", "Displays help, including generic Qt options."].map(|t| self.qt.get("", t));
        self.choice(&["h", "help"], "", help).choice(&["help-all"], "", all)
    }

    pub fn with_version(self) -> Self {
        let help = self.qt.get("", "Displays version information.");
        self.choice(&["v", "version"], "", help)
    }

    fn find(&self, name: &str) -> Option<&Choice> { self.choices.iter().find(|c| c.names.contains(&name)) }

    /// Also says what is wrong.
    pub fn read(&self, mut words: impl Iterator<Item = String>) -> Result<Given, String> {
        let (mut given, mut unknown, mut problem) = (Given::default(), Vec::new(), None);
        while let Some(word) = words.next() {
            if word == "--" {
                given.rest.extend(words);
                break;
            }
            let Some(letters) = word.strip_prefix('-').filter(|l| !l.is_empty()) else {
                given.rest.push(word);
                continue;
            };
            // Only the last one can have its value in the next word.
            let mut last = None;
            if let Some(long) = letters.strip_prefix('-') {
                let name = long.split('=').next().unwrap_or_default();
                last = self.find(name);
                match last {
                    Some(choice) => given.set.push(choice.name()),
                    None => unknown.push(name.to_owned()),
                }
            } else {
                for (at, letter) in letters.char_indices() {
                    let (name, rest) = letters[at..].split_at(letter.len_utf8());
                    last = self.find(name);
                    let Some(choice) = last else {
                        unknown.push(name.to_owned());
                        continue;
                    };
                    given.set.push(choice.name());
                    if !choice.value.is_empty() {
                        if !rest.is_empty() {
                            given.values.push((choice.name(), rest.strip_prefix('=').unwrap_or(rest).into()));
                            last = None;
                        }
                        break;
                    }
                    if rest.starts_with('=') {
                        break;
                    }
                }
            }
            let Some(choice) = last else { continue };
            match (word.split_once('='), choice.value.is_empty()) {
                (Some((_, value)), false) => given.values.push((choice.name(), value.into())),
                (Some((start, _)), true) => problem = Some(("Unexpected value after '%1'.", start.to_owned())),
                (None, false) => match words.next() {
                    Some(value) => given.values.push((choice.name(), value)),
                    None => problem = Some(("Missing value after '%1'.", word)),
                },
                (None, true) => {}
            }
        }
        let problem = problem.or_else(|| match &unknown[..] {
            [] => None,
            [one] => Some(("Unknown option '%1'.", one.clone())),
            all => Some(("Unknown options: %1.", all.join(", "))),
        });
        problem.map_or(Ok(given), |(text, what)| Err(fill(&self.qt.get("", text), &[&what])))
    }

    fn help(&self, start: &str, everything: bool) -> String {
        let qt = |text| self.qt.get("", text);
        let more = everything.then(|| Choice { names: &["qmljsdebugger"], value: "value".into(), help: qt("Activates the QML/JS debugger with a specified port. The value must be of format port:1234[,block]. \"block\" makes the application wait for a connection.") });
        let label = |c: &Choice| {
            let names: Vec<_> = c.names.iter().map(|n| format!("{}{n}", if n.chars().count() == 1 { "-" } else { "--" })).collect();
            format!("{}{}", names.join(", "), if c.value.is_empty() { String::new() } else { format!(" <{}>", c.value) })
        };
        let choices: Vec<_> = self.choices.iter().chain(&more).map(|c| (label(c), &c.help)).collect();
        let width = (choices.iter().map(|c| c.0.chars().count()).max().unwrap_or(0) + 1).min(WIDEST);
        let forms: Vec<_> = [start.to_owned(), qt("[options]")].into_iter().chain(self.arguments.iter().map(|a| a.form.clone())).collect();
        let mut text = fill(&qt("Usage: %1"), &[&forms.join(" ")]) + "\n";
        if !self.about.is_empty() {
            text += &format!("{}\n", self.about);
        }
        text += &format!("\n{}\n", qt("Options:"));
        choices.iter().for_each(|(name, help)| text += &lines(name, width, help));
        text += &format!("\n{}\n", qt("Arguments:"));
        self.arguments.iter().for_each(|a| text += &lines(&a.name, width, &a.help));
        text
    }

    /// Ends the program with the help. Also when something is wrong, it isn't written as an error.
    pub fn show_help(&self, code: u8) -> ! { self.end_with_help(false, code) }

    fn end_with_help(&self, everything: bool, code: u8) -> ! {
        say(self.help(&env::args().next().unwrap_or_default(), everything));
        leave(code)
    }

    /// Reads the words behind our name. Ends the program when they are wrong, or only ask for help.
    pub fn given(&self) -> Given {
        let given = self.read(env::args_os().skip(1).map(|w| w.to_string_lossy().into_owned())).unwrap_or_else(|problem| {
            complain(format!("{}: {problem}\n", self.name));
            leave(1)
        });
        if given.has("version") {
            say(format!("{} {VERSION}\n", self.name));
            leave(0)
        }
        if given.has("help") || given.has("help-all") {
            self.end_with_help(!given.has("help"), 0)
        }
        given
    }
}

/// A name and its help in two columns. It breaks lines at the same places as Qt, even where that looks strange.
fn lines(name: &str, width: usize, help: &str) -> String {
    let (name, help): (Vec<char>, Vec<char>) = (name.chars().collect(), help.chars().collect());
    let mut names = name.chunks(width).map(String::from_iter);
    let most = WIDTH - (EDGE.len() + width + 1);
    let (mut text, mut start, mut space, mut count, mut at) = (String::new(), 0, None, 0, 0);
    while at < help.len() {
        count += 1;
        if help[at].is_whitespace() {
            space = Some(at);
        }
        let (end, next) = match space {
            Some(space) if count > most => (space, space + 1),
            _ if at + 1 == help.len() || (space.is_none() && count >= most) => (at + 1, at + 1),
            _ if help[at] == '\n' => (at, at + 1),
            _ => {
                at += 1;
                continue;
            }
        };
        text += &format!("{EDGE}{:width$} {}\n", names.next().unwrap_or_default(), String::from_iter(&help[start..end]));
        (start, space, count) = (next, None, 0);
        if help.get(start).is_some_and(|c| c.is_whitespace()) {
            start += 1;
        }
        // Qt doesn't look at the first letter of the new line.
        at = start + 1;
    }
    names.for_each(|n| text += &format!("{EDGE}{n}\n"));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program() -> Program {
        let program = Program { name: "Test", about: "About it".into(), choices: Vec::new(), arguments: Vec::new(), qt: QtTexts::default() };
        program.choice(&["l", "limit"], "limit", "The most".into()).choice(&["i", "id"], "", "Numbers".into()).choice(&["only"], "", "Long".into()).argument("words", "word [more]", "What to look for".into())
    }

    fn read(words: &str) -> Result<Given, String> { program().read(words.split_whitespace().map(Into::into)) }

    fn given(set: &[&'static str], values: &[(&'static str, &str)], rest: &[&str]) -> Result<Given, String> {
        Ok(Given { set: set.into(), values: values.iter().map(|v| (v.0, v.1.into())).collect(), rest: rest.iter().map(|r| (*r).into()).collect() })
    }

    #[test]
    fn words_and_values() {
        assert_eq!(read("cat -l 5 dog"), given(&["limit"], &[("limit", "5")], &["cat", "dog"]));
        for text in ["-il5", "-il=5", "-il 5", "-i -l=5", "--id --limit 5", "--id --limit=5"] {
            assert_eq!(read(text), given(&["id", "limit"], &[("limit", "5")], &[]), "{text}");
        }
        // Whatever comes next is the value.
        assert_eq!(read("-l -i - -- -i --"), given(&["limit"], &[("limit", "-i")], &["-", "-i", "--"]));
        assert_eq!(read("-li"), given(&["limit"], &[("limit", "i")], &[]));
        assert_eq!(read("--limit="), given(&["limit"], &[("limit", "")], &[]));
        let several = read("-l1 -l2").unwrap();
        assert_eq!((several.value("limit"), several.values("limit"), several.value("id")), (Some("2"), vec!["1", "2"], None));
    }

    #[test]
    fn mistakes() {
        let wrong = |text| read(text).unwrap_err();
        assert_eq!(wrong("--no=5"), "Unknown option 'no'.");
        assert_eq!(wrong("-xl=5 --no cat"), "Unknown options: x, no.");
        assert_eq!(wrong("-x=1"), "Unknown options: x, =, 1.");
        assert_eq!(wrong("-x=i"), "Unexpected value after '-x'.");
        assert_eq!(wrong("--no --id=5 -il"), "Missing value after '-il'.");
        assert_eq!(wrong("-i=l"), "Unexpected value after '-i'.");
    }

    #[test]
    fn help() {
        assert_eq!(program().help("me", false), "Usage: me [options] word [more]\nAbout it\n\nOptions:\n  -l, --limit <limit>  The most\n  -i, --id             Numbers\n  --only               Long\n\nArguments:\n  words                What to look for\n");
        assert!(program().help("me", true).contains("\n  --qmljsdebugger <value>  Activates the QML/JS debugger with a specified port.\n                           The value must be of format port:1234[,block].\n"));
    }

    #[test]
    fn long_lines() {
        assert_eq!(lines("a", 3, "one\ntwo"), "  a   one\n      two\n");
        // The first letter after a break is never looked at, so the second of two empty lines stays in the text.
        assert_eq!(lines("a", 3, "one\n\n\nEnd:\nxy"), "  a   one\n      \nEnd:\n      xy\n");
        let word = "x".repeat(80);
        assert_eq!(lines("a", 3, &word), format!("  a   {}\n      {}\n", &word[..73], &word[73..]));
        assert_eq!(lines("abcde", 3, "one"), "  abc one\n  de\n");
        assert_eq!(lines("a", 3, ""), "  a\n");
    }
}
