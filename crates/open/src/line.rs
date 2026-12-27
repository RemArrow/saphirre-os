// SPDX-FileCopyrightText: 1998-2006 David Faure <faure@kde.org>
// SPDX-FileCopyrightText: 2003, 2007 Oswald Buddenhagen <ossi@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! The line in an entry of the menu that says what to start, like `kate -b %U`. Lines that need a shell are left to KDE's
//! program.
use crate::address::Address;
use saphirre_kde::openers::{Program, executable};
use std::path::Path;

/// KDE's own helpers aren't in one of the usual folders.
const HELPERS: &str = "/usr/lib/kf6";

/// Something to start, with everything that it is told
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// As the line calls it
    pub name: String,
    pub words: Vec<String>,
}

/// Nothing if this isn't as simple as it looks
pub fn command(program: &Program, address: Option<&Address>) -> Option<Command> {
    if program.is("Terminal") || program.is("X-KDE-SubstituteUID") || program.is("PrefersNonDefaultGPU") {
        return None;
    }
    let line = Some(program.text("Exec")).filter(|l| !l.trim().is_empty())?;
    let mut words = words(&line, program, address)?;
    let name = words.first().filter(|w| !w.contains('=') && !w.is_empty())?.clone();
    words[0] = path(&name)?;
    Some(Command { name, words })
}

fn path(name: &str) -> Option<String> {
    if name.contains('/') {
        // It stays as it is written.
        return (name.starts_with('/') && executable(name).is_some()).then(|| name.into());
    }
    executable(name).or_else(|| executable(&format!("{HELPERS}/{name}")))?.into_os_string().into_string().ok()
}

/// What a shell would take as it is
pub fn is_plain(c: char) -> bool { !c.is_control() && (c.is_alphanumeric() || !c.is_ascii() && !c.is_whitespace() || "_-+=:,./%@^".contains(c)) }

/// Reads quotation marks like a shell and puts in what stands for something else. The parts of a file's name are never read
/// as anything but that.
fn words(line: &str, program: &Program, address: Option<&Address>) -> Option<Vec<String>> {
    let (mut all, mut now, mut quote) = (Vec::new(), None::<String>, None);
    let (mut has_place, mut has_link_place) = (false, false);
    let mut letters = line.chars();
    while let Some(c) = letters.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                now.get_or_insert_default();
            }
            (None, ' ' | '\t') => all.extend(now.take()),
            (_, '%') => {
                let mut put = |text: &str| now.get_or_insert_default().push_str(text);
                match letters.next()? {
                    '%' => put("%"),
                    'c' => put(&program.name()),
                    'k' => put(program.file.to_str()?),
                    'i' if quote.is_none() => {
                        put("--icon");
                        all.extend(now.replace(program.text("Icon")));
                    }
                    place @ ('u' | 'U' | 'f' | 'F') => {
                        has_place = true;
                        has_link_place |= matches!(place, 'u' | 'U');
                        match address {
                            Some(Address::File(path)) => put(path),
                            Some(Address::Link(link)) if matches!(place, 'u' | 'U') => put(&link.shown),
                            Some(Address::Link(_)) => return None,
                            None => {}
                        }
                    }
                    _ => return None,
                }
            }
            // A backslash has several meanings there, and a dollar sign stands for more.
            (Some('"'), '\\' | '$' | '`') => return None,
            (Some(_), _) => now.get_or_insert_default().push(c),
            (None, '~') if now.is_some() => now.get_or_insert_default().push(c),
            (None, _) if is_plain(c) => now.get_or_insert_default().push(c),
            _ => return None,
        }
    }
    all.extend(now);
    match address {
        _ if quote.is_some() => None,
        Some(Address::Link(link)) if !has_link_place || !knows(program, &link.scheme) => None,
        Some(Address::File(path)) if !has_place => {
            all.push(path.clone());
            Some(all)
        }
        _ => Some(all),
    }
}

/// Whether a program can read such links itself. For others KDE gets the file first.
fn knows(program: &Program, scheme: &str) -> bool {
    let kinds = program.list("MimeType");
    let mut all = kinds.iter().filter_map(|k| k.strip_prefix(saphirre_kde::openers::SCHEME)).peekable();
    if all.peek().is_some() || program.has("X-KDE-Protocols") {
        return all.any(|s| s.eq_ignore_ascii_case(scheme));
    }
    ["http", "https"].contains(&scheme) || program.list("Categories").iter().any(|c| c == "KDE")
}

/// Where a program begins to work: in the folder that its entry names, or else in that of the file
pub fn folder(program: &Program, address: Option<&Address>) -> Option<String> {
    let folder = program.text("Path");
    // It can begin with a sign for somebody's own folder.
    if !folder.is_empty() {
        return folder.starts_with('/').then_some(folder);
    }
    let Some(Address::File(file)) = address else { return Some(String::new()) };
    // Whoever has made this link may be ahead of the file.
    let Ok(file) = Path::new(file).canonicalize() else { return Some(String::new()) };
    Some(file.parent().unwrap_or(&file).to_str()?.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    fn read(line: &str, more: &str, address: Option<&Address>) -> Option<Vec<String>> {
        let file = env::temp_dir().join(format!("saphirre-line-{}-{:?}.desktop", std::process::id(), std::thread::current().id()));
        fs::write(&file, format!("[Desktop Entry]\nType=Application\nName=A 'b' %u\nIcon=pic\nExec=x\n{more}\n")).unwrap();
        let program = Program::read(&file, String::new()).unwrap();
        fs::remove_file(file).unwrap();
        words(line, &program, address)
    }

    #[test]
    fn places() {
        let file = Address::File("/a b/$x'\"%f\n".into());
        let odd = "/a b/$x'\"%f\n";
        for (line, wanted) in [
            ("kate -b %U", &["kate", "-b", odd] as &[&str]),
            ("kate", &["kate", odd]),
            ("x --file=%f \"in %F\" '%u'", &["x", &format!("--file={odd}"), &format!("in {odd}"), odd]),
            ("x %i %c 100%% %f", &["x", "--icon", "pic", "A 'b' %u", "100%", odd]),
            ("x '' a\"b c\"d %f", &["x", "", "ab cd", odd]),
        ] {
            assert_eq!(read(line, "", Some(&file)).unwrap(), wanted, "{line}");
        }
        assert_eq!(read("x %U -a \"%f\" --b=%f", "", None).unwrap(), ["x", "-a", "", "--b="]);
        assert!(["x $HOME", "x \"$a\"", "x `a`", "x a;b", "x 'a", "x %", "x %d", "x a\\ b", "x ~", "x a|b", "x \"a\\\\b\"", "x #a"].iter().all(|l| read(l, "", None).is_none()));
    }

    #[test]
    fn links() {
        let link = Address::Link(crate::address::Link { scheme: "https".into(), shown: "https://h.org".into(), encoded: String::new(), path: String::new() });
        assert_eq!(read("x %u", "", Some(&link)).unwrap(), ["x", "https://h.org"]);
        assert_eq!(read("x %u", "MimeType=x-scheme-handler/https;", Some(&link)).unwrap(), ["x", "https://h.org"]);
        for (line, more) in [("x", ""), ("x %f", ""), ("x %u", "MimeType=x-scheme-handler/http;"), ("x %u", "X-KDE-Protocols=ftp;")] {
            assert!(read(line, more, Some(&link)).is_none(), "{line} {more}");
        }
    }
}
