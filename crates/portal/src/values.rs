// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What programs send. Options of a wrong kind count as missing, so that nothing odd can mean yes.
use std::collections::HashMap;
use std::fmt::Write as _;
use zbus::zvariant::OwnedValue;

pub type Options = HashMap<String, OwnedValue>;

pub fn text(all: &Options, key: &str) -> Option<String> { all.get(key)?.downcast_ref::<String>().ok() }

pub fn flag(all: &Options, key: &str) -> Option<bool> { all.get(key)?.downcast_ref::<bool>().ok() }

pub fn number(all: &Options, key: &str) -> Option<u32> { all.get(key)?.downcast_ref::<u32>().ok() }

pub fn list<T: TryFrom<OwnedValue>>(all: &Options, key: &str) -> Vec<T>
where
    Vec<T>: TryFrom<OwnedValue>,
{
    all.get(key).and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).unwrap_or_default()
}

/// A text of somebody else, to be shown in our window. It could change the direction of what comes after it, or push that
/// out of the window.
pub fn clean(text: &str) -> String {
    let is_direction = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars().filter(|c| !is_direction(*c)).map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect::<String>().trim().into()
}

/// The same for a text of several lines
pub fn clean_lines(text: &str) -> String { text.lines().map(clean).collect::<Vec<_>>().join("\n").trim().into() }

/// The address of a file
pub fn address(path: &[u8]) -> String {
    path.iter().fold("file://".to_owned(), |mut all, b| {
        if b.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(b) {
            all.push(char::from(*b));
        } else {
            let _ = write!(all, "%{b:02X}");
        }
        all
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn odd_options() {
        let all = [("text", Value::from("a")), ("yes", true.into()), ("n", 7u32.into()), ("list", vec!["a", "b"].into()), ("empty", Vec::<&str>::new().into())];
        let all: Options = all.into_iter().map(|(k, v)| (k.to_owned(), v.try_to_owned().unwrap())).collect();
        assert_eq!((text(&all, "text").as_deref(), flag(&all, "yes"), number(&all, "n")), (Some("a"), Some(true), Some(7)));
        assert_eq!((text(&all, "yes"), flag(&all, "text"), number(&all, "yes"), flag(&all, "no")), (None, None, None, None));
        assert_eq!((list::<String>(&all, "list"), list::<String>(&all, "empty"), list::<String>(&all, "text")), (vec!["a".into(), "b".into()], vec![], vec![]));
    }

    #[test]
    fn texts_of_others() {
        assert_eq!(clean(" Fire\u{202e}fox\u{2069}\n\n\nsays\tyes\u{0} "), "Firefox   says yes");
        assert_eq!(clean_lines("\n a \u{2066}b\r\n\nc\u{7}\n\n"), "a b\n\nc");
        assert_eq!(clean("Größe <b>& 日本</b> \u{1f468}\u{200d}\u{1f469}"), "Größe <b>& 日本</b> \u{1f468}\u{200d}\u{1f469}");
        assert_eq!(address("/a b/50%#?ü.png".as_bytes()), "file:///a%20b/50%25%23%3F%C3%BC.png");
    }
}
