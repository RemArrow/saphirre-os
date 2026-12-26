// SPDX-FileCopyrightText: 2021 Slava Aseev <nullptrnine@basealt.ru>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! What wallets and their entries are called: in files, on the bus and for people.

/// Where entries are that belong in no folder
const REST: &str = "Secret Service/";

fn is_plain(byte: u8) -> bool { byte.is_ascii_alphanumeric() || b"^&'@{}[],$=!-#()%.+_~\r\n\t\x0c\x0b ".contains(&byte) }

/// A name can have a slash or something else in it that a file can't.
pub fn to_file(name: &str) -> String { name.bytes().map(|b| if is_plain(b) { char::from(b).to_string() } else { format!(";{b:02X}") }).collect() }

pub fn from_file(file: &str) -> String {
    let mut parts = file.split(';');
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        if let Some((code, rest)) = part.split_at_checked(2) && let Ok(byte) = u8::from_str_radix(code, 16) {
            out.push(byte);
            out.extend(rest.bytes());
        } else {
            out.push(b';');
            out.extend(part.bytes());
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Only a few characters are allowed there.
pub fn to_path(name: &str) -> String { name.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'_' { char::from(b).to_string() } else { format!("_{b:02x}") }).collect() }

/// If a name is taken already, the next one gets a number that people don't see. One that looks as if it had such a number
/// gets another one, so that nobody takes a part of the name for it.
pub fn free(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let own = Some(name.to_owned()).filter(|n| label(n) == n);
    own.into_iter().chain((0..).map(|n| format!("{name}__{n}_"))).find(|n| !is_taken(n)).unwrap_or_default()
}

/// Without that number
pub fn label(name: &str) -> &str {
    let without = || {
        let rest = name.strip_suffix('_')?;
        let start = rest.trim_end_matches(|c: char| c.is_ascii_digit());
        rest[start.len()..].parse::<i32>().ok()?;
        start.strip_suffix("__").filter(|s| !s.contains('\n'))
    };
    without().unwrap_or(name)
}

/// Where an entry with this label belongs: its folder and its name there.
pub fn place(label: &str) -> (&str, &str) {
    match label.split_once('/') {
        Some((folder, name)) if !name.is_empty() => (folder, name),
        _ => (&REST[..REST.len() - 1], label),
    }
}

/// What people call an entry. `place` is its folder and its name, with a slash between them.
pub fn entry_label(place: &str) -> &str {
    let label = label(place);
    label.strip_prefix(REST).unwrap_or(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files() {
        for (name, file) in [("kdewallet", "kdewallet"), ("a/b;ä", "a;2Fb;3B;C3;A4"), ("My wallet (1)", "My wallet (1)")] {
            assert_eq!((&*to_file(name), &*from_file(file)), (file, name));
        }
        assert_eq!((&*from_file("a;zz;2"), &*from_file(";;")), ("a;zz;2", ";;"));
        assert_eq!(to_path("a_b/ü 1"), "a_b_2f_c3_bc_201");
    }

    #[test]
    fn numbers() {
        let taken = ["a", "a__0_", "b"];
        assert_eq!((&*free("a", |n| taken.contains(&n)), &*free("b", |n| taken.contains(&n)), &*free("c", |n| taken.contains(&n))), ("a__1_", "b__0_", "c"));
        assert_eq!((&*free("x__1_", |_| false), label("x__1___0_")), ("x__1___0_", "x__1_"));
        for (name, seen) in [("a__1_", "a"), ("a___12_", "a_"), ("__0_", ""), ("a_1_", "a_1_"), ("a___", "a___"), ("a__1_ ", "a__1_ "), ("a__99999999999_", "a__99999999999_"), ("1_", "1_")] {
            assert_eq!(label(name), seen);
        }
    }

    #[test]
    fn places() {
        for (label, at) in [("mail", ("Secret Service", "mail")), ("a/b/c", ("a", "b/c")), ("a/", ("Secret Service", "a/")), ("/x", ("", "x")), ("", ("Secret Service", ""))] {
            assert_eq!(place(label), at);
        }
        assert_eq!((entry_label("Secret Service/mail__3_"), entry_label("Passwords/mail"), entry_label("a/b__0_")), ("mail", "Passwords/mail", "a/b"));
    }
}
