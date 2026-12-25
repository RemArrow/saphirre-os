//! Colours and widget shapes for applications: KDE colour scheme, Union style, Konsole, KDE's text editor.
use crate::color::{BLACK, Color, WHITE};
use crate::model::{Colors, Corner, Rice};
use crate::out::Out;
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::fmt::Write;

fn roles(c: &Colors, normal: Color, alternate: Color, text: Color) -> String {
    [("BackgroundNormal", normal), ("BackgroundAlternate", alternate), ("DecorationFocus", c.focus), ("DecorationHover", c.focus),
        ("ForegroundNormal", text), ("ForegroundInactive", c.muted), ("ForegroundActive", c.focus), ("ForegroundLink", c.focus),
        ("ForegroundVisited", c.muted), ("ForegroundNegative", c.danger), ("ForegroundNeutral", c.warning), ("ForegroundPositive", c.ok)]
        .iter().fold(String::new(), |mut s, (k, v)| { let _ = writeln!(s, "{k}={}", v.kde()); s })
}

/// The colour groups of a scheme. The same groups go into kdeglobals, where programs look first.
pub fn color_groups(c: &Colors) -> String {
    // Everything on a selection has to be readable on the accent colour.
    let on_accent = Colors { focus: c.accent_text, muted: c.accent_text, danger: c.accent_text, warning: c.accent_text, ok: c.accent_text, ..c.clone() };
    let mut s = format!("[ColorEffects:Disabled]\nColor={}\nColorAmount=0\nColorEffect=0\nContrastAmount=0.55\nContrastEffect=1\nIntensityAmount=0\nIntensityEffect=0\n\n\
        [ColorEffects:Inactive]\nChangeSelectionColor=true\nColor={}\nColorAmount=0\nColorEffect=0\nContrastAmount=0\nContrastEffect=0\nEnable=false\nIntensityAmount=0\nIntensityEffect=0\n\n",
        c.line.kde(), c.muted.kde());
    for (group, text) in [
        ("Button", roles(c, c.raised, c.selected, c.text)),
        ("Complementary", roles(c, c.surface, c.raised, c.text)),
        ("Header", roles(c, c.raised, c.surface, c.text)),
        ("Header][Inactive", roles(c, c.surface, c.raised, c.muted)),
        ("Selection", roles(&on_accent, c.accent, c.accent, c.accent_text)),
        ("Tooltip", roles(c, c.raised, c.surface, c.text)),
        ("View", roles(c, c.base, c.surface, c.text)),
        ("Window", roles(c, c.surface, c.raised, c.text)),
    ] {
        let _ = write!(s, "[Colors:{group}]\n{text}\n");
    }
    let _ = write!(s, "[WM]\nactiveBackground={}\nactiveBlend={}\nactiveForeground={}\ninactiveBackground={}\ninactiveBlend={}\ninactiveForeground={}\n",
        c.raised.kde(), c.text.kde(), c.text.kde(), c.surface.kde(), c.muted.kde(), c.muted.kde());
    s
}

/// The sixteen colours of terminals: eight normal ones, then the same brighter.
pub fn terminal(c: &Colors) -> [[Color; 8]; 2] {
    let read = |v: Color| v.readable(c.base, c.text);
    let hues = [c.danger, c.ok, c.warning, c.focus, c.danger.mix(c.focus, 0.5), c.focus.mix(c.ok, 0.5)].map(read);
    let light = c.base.contrast(BLACK) > c.base.contrast(WHITE);
    // Programs use black as a background too, so on a dark one it stays dark, as everywhere. Bright black is for small print.
    let (black, white) = if light { (c.text, c.muted) } else { (c.raised, read(c.text.mix(c.muted, 0.4))) };
    let [r, g, y, b, m, t] = hues;
    let [br, bg, by, bb, bm, bt] = hues.map(|v| read(v.mix(c.text, 0.3)));
    [[black, r, g, y, b, m, t, read(white)], [read(c.muted), br, bg, by, bb, bm, bt, c.text]]
}

fn konsole(name: &str, c: &Colors) -> String {
    let [normal, bright] = terminal(c);
    let mut s = format!("[General]\nDescription={name}\nOpacity=1\nBlur=false\n");
    let mut add = |key: String, v: Color| { let _ = write!(s, "\n[{key}]\nColor={}\n", v.kde()); };
    for (suffix, text, colors) in [("", c.text, normal), ("Faint", c.text.mix(c.base, 0.25), normal.map(|v| v.mix(c.base, 0.25))), ("Intense", c.text, bright)] {
        add(format!("Background{suffix}"), c.base);
        add(format!("Foreground{suffix}"), text);
        for (i, v) in colors.iter().enumerate() { add(format!("Color{i}{suffix}"), *v); }
    }
    s
}

fn editor(name: &str, c: &Colors, license: &str) -> Value {
    let mut styles = Map::new();
    for (color, kinds) in [
        (c.text, "Normal Variable Operator Others"),
        (c.focus, "Keyword ControlFlow Function BuiltIn Extension Import Preprocessor RegionMarker Information"),
        (c.warning, "DecVal BaseN Float Constant SpecialChar SpecialString Warning"),
        (c.ok, "Char String VerbatimString DataType Attribute"),
        (c.muted, "Comment Documentation Annotation CommentVar"),
        (c.danger, "Alert Error"),
    ] {
        for kind in kinds.split(' ') {
            let mut style = json!({ "text-color": color.to_string(), "selected-text-color": c.accent_text.to_string() });
            match kind {
                "Keyword" | "ControlFlow" | "Alert" => style["bold"] = true.into(),
                "Comment" => style["italic"] = true.into(),
                "Error" => style["underline"] = true.into(),
                _ => {}
            }
            styles.insert(kind.into(), style);
        }
    }
    let mut colors = Map::new();
    for (color, places) in [
        (c.base, "BackgroundColor"),
        (c.surface, "IconBorder CurrentLine TemplateBackground"),
        (c.raised, "CodeFolding TemplateReadOnlyPlaceholder"),
        (c.selected, "BracketMatching TemplatePlaceholder TemplateFocusedPlaceholder"),
        (c.accent, "TextSelection MarkBookmark"),
        (c.line, "TabMarker IndentationLine WordWrapMarker Separator MarkBreakpointDisabled"),
        (c.muted, "LineNumbers"),
        (c.text, "CurrentLineNumber"),
        (c.warning, "ModifiedLines MarkWarning MarkBreakpointReached"),
        (c.danger, "SpellChecking MarkBreakpointActive MarkError"),
        (c.ok, "SavedLines MarkExecution"),
    ] {
        for p in places.split(' ') { colors.insert(p.into(), color.to_string().into()); }
    }
    // See-through, so the colours of the code stay visible under a match.
    colors.insert("SearchHighlight".into(), format!("#55{}", &c.warning.to_string()[1..]).into());
    colors.insert("ReplaceHighlight".into(), format!("#55{}", &c.ok.to_string()[1..]).into());
    json!({ "metadata": { "name": name, "revision": 1, "license": license }, "editor-colors": colors, "text-styles": styles, "custom-styles": {} })
}

pub fn write(rice: &Rice, name: &str, out: &mut Out) -> Result<()> {
    let m = &rice.m;
    let scheme = format!("[General]\nColorScheme={name}\nName={}\nshadeSortColumn=true\n\n[KDE]\ncontrast=4\n\n{}", m.name, color_groups(&m.colors));
    out.put(&format!("color-schemes/{name}.colors"), scheme.as_bytes())?;
    // KDE looks schemes up by a CamelCase version of their name and misses ours, so the global theme carries its own copy.
    out.put(&format!("plasma/look-and-feel/{}/contents/colors", crate::theme::package(name)), scheme.as_bytes())?;
    out.put(&format!("konsole/{name}.colorscheme"), konsole(&m.name, &m.colors).as_bytes())?;
    out.put(&format!("konsole/{name}.profile"), format!("[Appearance]\nColorScheme={name}\nFont={}\n\n[General]\nName={}\nParent=FALLBACK/\nTerminalMargin=8\n\n[Scrolling]\nHistoryMode=1\nHistorySize=20000\n",
        font(&m.fonts.mono, m.fonts.size, 400), m.name).as_bytes())?;
    out.json(&format!("org.kde.syntax-highlighting/themes/{name}.theme"), &editor(&m.name, &m.colors, &m.license))?;

    // Union has no cut corners, so controls inside apps are square in a cut rice.
    let radius = if m.shape.corner == Corner::Round { (m.shape.size / 2).max(2) } else { 0 };
    out.json(&format!("union/styles/{name}/metadata.json"), &json!({
        "input-type": "css", "input-version": 1, "name": m.name, "description": m.description, "version": "1", "license": m.license, "authors": [m.author],
    }))?;
    out.put(&format!("union/styles/{name}/contents/css/style.css"), format!("/* Made by saphirre-rice from rices/{}. */\n\
        @import \"/usr/share/union/styles/breeze/contents/css/style.css\";\n\n:root {{\n    --corner-radius: {radius}px;\n    --button-shadow: 0px 0px 0px 0px rgba(0, 0, 0, 0);\n}}\n\n\
        /* Breeze only marks the entry below the mouse, so nobody could see what the arrow keys had chosen. */\n\
        menuitem:active-focus {{\n    background-color: var(--focus-color);\n    border: 1px solid var(--highlight-color);\n}}\n",
        rice.id).as_bytes())
}

/// A font the way Qt writes it down.
pub fn font(family: &str, size: u32, weight: u32) -> String { format!("{family},{size},-1,5,{weight},0,0,0,0,0,0,0,0,0,0,1") }
