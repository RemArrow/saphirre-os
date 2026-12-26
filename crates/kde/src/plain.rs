// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Texts for people that come with formatting. Our windows show them as they are, because a server can say what it wants.

const LINES: [&str; 6] = ["br", "br/", "br /", "nl/", "p", "/p"];
const NOTHING: [&str; 18] = ["b", "/b", "i", "/i", "u", "/u", "strong", "/strong", "em", "/em", "qt", "/qt", "html", "/html", "filename", "/filename", "para", "/para"];

/// Without the usual tags. Everything else stays, also what only looks like one.
pub fn plain(text: &str) -> String {
    let (mut out, mut rest, mut is_formatted) = (String::new(), text, false);
    while let Some(at) = rest.find('<') {
        out += &rest[..at];
        rest = &rest[at..];
        let tag = rest.find('>').map(|end| (rest[1..end].to_lowercase(), end + 1));
        let with = tag.as_ref().and_then(|(t, _)| if LINES.contains(&&**t) { Some("\n") } else { NOTHING.contains(&&**t).then_some("") });
        if let (Some((_, end)), Some(with)) = (tag, with) {
            (is_formatted, rest) = (true, &rest[end..]);
            out += with;
        } else {
            out.push('<');
            rest = &rest[1..];
        }
    }
    out += rest;
    if is_formatted { out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&").trim().into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(plain("<b>a &amp;lt; b</b><br/>c < d > e <x>"), "a &lt; b\nc < d > e <x>");
        assert_eq!(plain("a &amp; b <3"), "a &amp; b <3");
        assert_eq!(plain("Die Datei <filename>x</filename><nl/>wurde"), "Die Datei x\nwurde");
        assert_eq!(plain(""), "");
    }
}
