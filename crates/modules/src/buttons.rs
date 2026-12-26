// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2014 Hugo Pereira Da Costa <hugo.pereira@free.fr>
// SPDX-FileCopyrightText: 2019, 2022 Mikhail Zolotukhin <zomial@protonmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pictures of the buttons in our title bars, for GTK programs, which draw their own title bars.
use saphirre_kde::colors::{Color, State, shades};
use saphirre_kde::config::Config;
use saphirre_kde::mime::data_folders;
use std::fs;
use usvg::roxmltree::{Document, Node, ParsingOptions};

/// How Breeze draws them, in a square of 18
const MARKS: [(&str, &str); 4] =
    [("close", "M5 5L13 13M13 5L5 13"), ("maximize", "M4 11L9 6L14 11"), ("maximized", "M4 9L9 4L14 9L9 14Z"), ("minimize", "M4 7L9 12L14 7")];
/// The names that GTK's theme expects, and what themes for our title bars call it, best first.
const STATES: [(&str, &[&str]); 6] = [
    ("normal", &["active-center"]),
    ("active", &["pressed-center", "active-center"]),
    ("hover", &["hover-center", "active-center"]),
    ("backdrop-normal", &["inactive-center", "active-center"]),
    ("backdrop-active", &["pressed-inactive-center", "pressed-center", "active-center"]),
    ("backdrop-hover", &["hover-inactive-center", "hover-center", "active-center"]),
];
/// Drawn only where something else refers to them
const HELPERS: [&str; 10] = ["defs", "style", "linearGradient", "radialGradient", "clipPath", "mask", "pattern", "filter", "marker", "symbol"];

/// Names of files and what belongs into them. `theme` is a file name's beginning for a theme, or nothing for Breeze.
pub fn pictures(compositor: &Config, shared: &Config, breeze: &Config) -> Vec<(String, String)> {
    let theme: String = compositor.get("org.kde.kdecoration2", "theme", "Breeze".into());
    let folders = theme.strip_prefix("__aurorae__svg__").map(|name| data_folders().into_iter().map(|f| f.join("aurorae/themes").join(name)).filter(|f| f.is_dir()).collect::<Vec<_>>()).unwrap_or_default();
    let read = |file: &str| {
        let path = folders.iter().flat_map(|f| [f.join(file), f.join(format!("{file}z"))]).find(|p| p.is_file())?;
        let bytes = fs::read(path).ok()?;
        String::from_utf8(if bytes.starts_with(&[0x1f, 0x8b]) { usvg::decompress_svgz(&bytes).ok()? } else { bytes }).ok()
    };
    let bar = Bar::read(shared, breeze.get("Common", "OutlineCloseButton", false));
    MARKS.iter().flat_map(|&(kind, mark)| {
        let file = if kind == "maximized" { read("restore.svg").or_else(|| read("maximize.svg")) } else { read(&format!("{kind}.svg")) };
        let own = |state, names: &[&str]| {
            let picture = file.as_deref().and_then(|f| names.iter().find_map(|name| cut(f, name)));
            (format!("{kind}-{state}.svg"), picture.unwrap_or_else(|| bar.draw(kind, mark, state)))
        };
        STATES.map(|(state, names)| own(state, names))
    }).collect()
}

struct Bar {
    /// Background and text of the title bar, in windows with and without focus
    colors: [[Color; 2]; 2],
    red: Color,
    outline: bool,
}

impl Bar {
    fn read(shared: &Config, outline: bool) -> Self {
        let title = |key, other| shared.get("WM", key, other);
        let (selection, window) = (shades(shared, "Selection", State::Active), shades(shared, "Window", State::Active));
        let text = title("activeForeground", selection.text);
        let frame = title("inactiveFrame", title("frame", window.back));
        Self {
            colors: [[title("activeBackground", selection.back), text], [title("inactiveBackground", frame), title("inactiveForeground", text.darker())]],
            red: shared.get("Colors:Window", "ForegroundNegative", Color::rgb(237, 21, 2)),
            outline,
        }
    }

    fn draw(&self, kind: &str, mark: &str, state: &str) -> String {
        let is_active = !state.starts_with("backdrop");
        let [back, text] = self.colors[usize::from(!is_active)];
        let (circle, line) = match state.trim_start_matches("backdrop-") {
            "active" if kind == "close" => (Some(self.red.darker()), back),
            "active" => (Some(back.mix(text, 0.3)), back),
            "hover" if kind == "close" => (Some(if is_active { self.red.lighter() } else { self.red }), back),
            "hover" => (Some(text), back),
            _ if kind == "close" && self.outline => (Some(if is_active { self.red } else { text }), back),
            _ => (None, text),
        };
        let circle = circle.map(|c| format!(r#"<circle cx="9" cy="9" r="9" fill="{}"/>"#, c.hex())).unwrap_or_default();
        let corner = if kind == "maximized" { "round" } else { "miter" };
        // Lines that are exactly 1 wide look skewed.
        framed("scale(2.5) translate(1 1)", "", "", &format!(
            r#"{circle}<path fill="none" stroke="{}" stroke-width="1.01" stroke-linecap="round" stroke-linejoin="{corner}" d="{mark}"/>"#, line.hex()))
    }
}

fn framed(transform: &str, names: &str, style: &str, inside: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg"{names} viewBox="0 0 50 50"><g transform="{transform}"{style}>{inside}</g></svg>"#)
}

fn parse(picture: &str) -> Option<usvg::Tree> { usvg::Tree::from_str(picture, &usvg::Options::default(), &usvg::Resolvers::default()).ok() }

/// One element of a picture, as a picture of its own that it fills.
fn cut(text: &str, id: &str) -> Option<String> {
    let document = Document::parse_with_options(text, ParsingOptions { allow_dtd: true, ..ParsingOptions::default() }).ok()?;
    let root = document.root_element();
    let wanted = root.descendants().find(|n| n.attribute("id") == Some(id))?;
    let above: Vec<Node> = wanted.ancestors().filter(Node::is_element).collect();
    let others = above.iter().skip(1).flat_map(Node::children).filter(|n| !above.contains(n) && !HELPERS.contains(&n.tag_name().name()));
    let mut others: Vec<_> = others.map(|n| n.range()).collect();
    others.sort_by_key(|r| r.start);
    let (mut inside, mut at) = (String::new(), root.first_child()?.range().start);
    for other in others {
        inside += text.get(at..other.start)?;
        at = other.end;
    }
    inside += text.get(at..root.last_child()?.range().end.max(at))?;

    // The size of the whole picture means nothing any more. Colours and the like hold for everything inside.
    let size = ["width", "height", "viewBox", "x", "y", "version", "preserveAspectRatio", "enable-background", "id"];
    let style: String = root.attributes().filter(|a| a.namespace().is_none() && !size.contains(&a.name())).map(|a| format!(" {}", &text[a.range()])).collect();
    let names: String = root.namespaces().filter(|n| !n.uri().contains(['"', '&', '<'])).filter_map(|n| Some(format!(r#" xmlns:{}="{}""#, n.name()?, n.uri()))).collect();
    let tree = parse(&framed("", &names, &style, &inside))?;
    let bounds = tree.root().abs_stroke_bounding_box()?;
    let (wide, high) = (50. / bounds.width(), 50. / bounds.height());
    let place = format!("scale({wide} {high}) translate({} {})", -bounds.x(), -bounds.y());
    (wide.is_finite() && high.is_finite()).then(|| framed(&place, &names, &style, &inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = r##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:ink="http://example.org/ink" width="80" height="40" viewBox="0 0 40 20" fill="red" ink:odd="1">
<metadata><ink:x/></metadata><defs><linearGradient id="blue"/></defs>
<g transform="translate(10 0)"><rect id="hover-center" x="5" y="5" width="10" height="5"/><circle r="99"/>
<g id="active-center"><path fill-opacity="0" d="M0 0h10v20h-10z"/><path ink:label="a" fill="url(#blue)" d="M2 2h1v1z"/></g></g><text>Hello</text></svg>"##;

    #[test]
    fn one_element() {
        let hover = cut(THEME, "hover-center").unwrap();
        assert!(hover.contains(r#"<g transform="scale(5 10) translate(-15 -5)" fill="red">"#) && hover.contains(r#"<rect id="hover-center""#), "{hover}");
        assert!(hover.contains("linearGradient") && !["circle", "active-center", "Hello", "ink:odd"].iter().any(|no| hover.contains(no)), "{hover}");
        let active = cut(THEME, "active-center").unwrap();
        assert!(active.contains(r#"scale(5 2.5) translate(-10 0)"#) || active.contains(r#"scale(5 2.5) translate(-10 -0)"#), "{active}");
        assert!(active.contains("ink:label") && !active.contains("hover-center"), "{active}");
        assert!(parse(&active).is_some());
        assert_eq!((cut(THEME, "nothing"), cut("<svg", "a"), cut("<a/>", "a")), (None, None, None));
    }

    #[test]
    fn breeze() {
        let [white, black] = [Color::rgb(255, 255, 255), Color::rgb(0, 0, 0)];
        let bar = Bar { colors: [[white, black], [black, white]], red: Color::rgb(200, 100, 100), outline: false };
        let normal = bar.draw("maximized", "M0 0", "normal");
        assert!(!normal.contains("circle") && normal.contains(r##"stroke="#000000""##) && normal.contains(r#"linejoin="round""#), "{normal}");
        assert!(bar.draw("close", "", "active").contains(r##"fill="#643232""##));
        // 300 of 255: as light as it gets, and paler by what is too much.
        assert!(bar.draw("close", "", "hover").contains(r##"fill="#ffadad""##), "{}", bar.draw("close", "", "hover"));
        assert!(bar.draw("close", "", "backdrop-hover").contains(r##"fill="#c86464""##));
        let pressed = bar.draw("minimize", "", "backdrop-active");
        assert!(pressed.contains(r##"fill="#4d4d4d""##) && pressed.contains(r##"stroke="#000000""##), "{pressed}");
    }
}
