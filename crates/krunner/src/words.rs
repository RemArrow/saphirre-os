// SPDX-FileCopyrightText: 2012 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

//! What somebody has typed after `krunner`. A second start sends its words to the first one, so both read them here.
use saphirre_kde::text::Texts;

/// What somebody wants from the window
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Hide,
    Show,
    /// Opens the window, or closes it.
    Toggle,
    /// Searches for the text that is selected on the screen.
    Selection,
    /// Only with this runner, if there is a name.
    Search { runner: String, term: String },
    /// Ends the program.
    Quit,
}

#[derive(Debug, Default, PartialEq)]
pub struct Words {
    pub is_list: bool,
    pub is_help: bool,
    pub is_version: bool,
    pub replaces: bool,
    /// The first thing that makes no sense. Whoever is running already doesn't mind.
    pub wrong: Option<String>,
    is_hidden: bool,
    is_selection: bool,
    runner: Option<String>,
    term: Option<String>,
}

impl Words {
    /// Without the program's name
    pub fn read(all: &[String]) -> Self {
        let mut words = Self::default();
        let mut all = all.iter();
        while let Some(word) = all.next() {
            if word == "--" {
                all.by_ref().for_each(|w| words.add(w));
            } else if let Some(long) = word.strip_prefix("--") {
                let (name, value) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
                if name == "runner" {
                    let value = value.or_else(|| all.next().map(|w| &**w));
                    if value.is_none() {
                        words.complain(format!("Missing value after '{word}'."));
                    }
                    words.runner = Some(value.unwrap_or_default().to_owned());
                } else if !words.set(name) {
                    words.complain(format!("Unknown option '{name}'."));
                } else if value.is_some() {
                    words.complain(format!("Unexpected value after '--{name}'."));
                }
            } else if word.len() > 1 && let Some(letters) = word.strip_prefix('-') {
                for letter in letters.chars() {
                    let name = match letter {
                        'c' => "clipboard",
                        'd' => "daemon",
                        'h' => "help",
                        'v' => "version",
                        _ => "",
                    };
                    if !words.set(name) {
                        words.complain(format!("Unknown option '{letter}'."));
                    }
                }
            } else {
                words.add(word);
            }
        }
        words
    }

    fn set(&mut self, name: &str) -> bool {
        let field = match name {
            "clipboard" => &mut self.is_selection,
            "daemon" => &mut self.is_hidden,
            "replace" => &mut self.replaces,
            "list" => &mut self.is_list,
            "help" | "help-all" => &mut self.is_help,
            "version" => &mut self.is_version,
            _ => return false,
        };
        *field = true;
        true
    }

    /// Only the first one counts.
    fn add(&mut self, term: &str) { self.term.get_or_insert_with(|| term.to_owned()); }

    fn complain(&mut self, what: String) { self.wrong.get_or_insert(what); }

    pub fn wish(&self) -> Wish {
        let term = self.term.clone().unwrap_or_default();
        if self.is_hidden {
            Wish::Hide
        } else if self.is_selection {
            Wish::Selection
        } else if self.runner.is_none() && term.is_empty() {
            Wish::Toggle
        } else {
            Wish::Search { runner: self.runner.clone().unwrap_or_default(), term }
        }
    }
}

/// In the user's language, as far as KDE has translated it
pub fn help(texts: &Texts) -> String {
    let get = |text| texts.get("", text);
    let options = [
        ("-c, --clipboard", "Use the clipboard contents as query for KRunner"),
        ("-d, --daemon", "Start KRunner in the background, don't show it."),
        ("--replace", "Replace an existing instance"),
        ("--runner <runner>", "Show only results from the given plugin"),
        ("--list", "List available plugins"),
        ("query", "The query to run, only used if -c is not provided"),
    ];
    let lines: String = options.iter().map(|(name, text)| format!("  {name:<19}{}\n", get(text))).collect();
    format!("krunner [options] [query]\n{}\n\n{lines}", get("Run Command interface"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Words { Words::read(&line.split(' ').filter(|w| !w.is_empty()).map(str::to_owned).collect::<Vec<_>>()) }

    fn search(runner: &str, term: &str) -> Wish { Wish::Search { runner: runner.into(), term: term.into() } }

    #[test]
    fn wishes() {
        for (line, wish) in [
            ("", Wish::Toggle),
            ("--daemon", Wish::Hide),
            ("-d fire", Wish::Hide),
            ("-dc", Wish::Hide),
            ("-c fire", Wish::Selection),
            ("--clipboard", Wish::Selection),
            ("fire fox", search("", "fire")),
            ("--runner calculator", search("calculator", "")),
            ("--runner=calculator 1+1", search("calculator", "1+1")),
            ("--runner a --runner b", search("b", "")),
            ("1+1 --runner=a=b", search("a=b", "1+1")),
            ("--replace", Wish::Toggle),
            ("-- --daemon", search("", "--daemon")),
            ("-", search("", "-")),
        ] {
            let words = read(line);
            assert_eq!((words.wish(), words.wrong), (wish, None), "{line}");
        }
        assert!(read("--replace -d").replaces && read("--list").is_list && read("-h").is_help && read("--version").is_version);
    }

    #[test]
    fn an_empty_word_is_a_query() {
        // It is the first one, so what comes after it doesn't count.
        assert_eq!(Words::read(&[String::new(), "fire".into()]).wish(), Wish::Toggle);
    }

    #[test]
    fn nonsense() {
        for (line, wrong) in [
            ("--fire", "Unknown option 'fire'."),
            ("-dx", "Unknown option 'x'."),
            ("--runner", "Missing value after '--runner'."),
            ("--daemon=yes", "Unexpected value after '--daemon'."),
        ] {
            assert_eq!(read(line).wrong.as_deref(), Some(wrong), "{line}");
        }
        assert_eq!(read("--fire -d").wish(), Wish::Hide);
    }

    #[test]
    fn everything_is_explained() {
        let help = help(&Texts::default());
        assert!(help.lines().count() == 9 && help.contains("  --list             List available plugins\n"), "{help}");
    }
}
