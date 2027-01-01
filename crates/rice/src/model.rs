//! What a rice may contain. `docs/RICES.md` describes it for people.
use crate::color::Color;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Theme, Full }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode { Dark, Light }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner { Cut, Round, Square }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align { Left, Center, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge { Bottom, Top, Left, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Length { Fill, Fit }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place { Start, Center, End }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hide { Never, Auto, Dodge }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button { Menu, Pin, Above, Below, Shade, Help, Minimize, Maximize, Close }

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Colors {
    pub base: Color, pub surface: Color, pub raised: Color, pub line: Color,
    pub text: Color, pub muted: Color, pub accent: Color, pub accent_text: Color,
    pub focus: Color, pub selected: Color, pub danger: Color, pub warning: Color, pub ok: Color,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Shape { pub corner: Corner, pub size: u32, pub border: u32 }
impl Default for Shape {
    fn default() -> Self { Shape { corner: Corner::Cut, size: 8, border: 1 } }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Fonts { pub ui: String, pub mono: String, pub size: u32 }
impl Default for Fonts {
    fn default() -> Self { Fonts { ui: "Noto Sans".into(), mono: "Noto Sans Mono".into(), size: 11 } }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case", default)]
pub struct Icons { pub theme: Option<String>, pub cursor: Option<String>, pub cursor_size: Option<u32> }

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Wallpaper { pub file: Option<String>, pub installed: Option<String> }

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case", default)]
pub struct Window { pub title_height: u32, pub title_align: Align, pub buttons_left: Vec<Button>, pub buttons_right: Vec<Button> }
impl Default for Window {
    fn default() -> Self {
        Window {
            title_height: 32, title_align: Align::Center,
            buttons_left: vec![Button::Menu], buttons_right: vec![Button::Minimize, Button::Maximize, Button::Close],
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Motion { pub speed: f64 }
impl Default for Motion {
    fn default() -> Self { Motion { speed: 1.0 } }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Panel {
    pub edge: Edge, pub size: u32, pub floating: bool, pub length: Length, pub align: Place, pub hide: Hide,
    pub start: Vec<String>, pub middle: Vec<String>, pub end: Vec<String>,
}
impl Default for Panel {
    fn default() -> Self {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Panel {
            edge: Edge::Bottom, size: 44, floating: false, length: Length::Fill, align: Place::Center, hide: Hide::Never,
            start: list(&["launcher"]), middle: list(&["tasks"]), end: list(&["pip", "tray", "clock"]),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub kind: Kind,
    pub name: String,
    #[serde(default)] pub author: String,
    #[serde(default)] pub description: String,
    #[serde(default)] pub license: String,
    pub mode: Mode,
    pub colors: Colors,
    #[serde(default)] pub shape: Shape,
    #[serde(default)] pub fonts: Fonts,
    #[serde(default)] pub icons: Icons,
    #[serde(default)] pub wallpaper: Wallpaper,
    #[serde(default)] pub window: Window,
    #[serde(default)] pub motion: Motion,
    #[serde(default, rename = "panel")] pub panels: Vec<Panel>,
}

#[derive(Clone, Debug)]
pub struct Rice { pub id: String, pub dir: PathBuf, pub m: Manifest }

/// Widgets a theme may place, and the Plasma widget behind each name.
pub const WIDGETS: &[(&str, &str)] = &[
    ("launcher", "org.saphirre.launcher"),
    ("tasks", "org.saphirre.tasks"),
    ("tray", "org.kde.plasma.systemtray"),
    ("clock", "org.kde.plasma.digitalclock"),
    ("desktops", "org.kde.plasma.pager"),
    ("spacer", "org.kde.plasma.panelspacer"),
    ("line", "org.kde.plasma.marginsseparator"),
    ("media", "org.kde.plasma.mediacontroller"),
    ("trash", "org.kde.plasma.trash"),
    ("show-desktop", "org.kde.plasma.showdesktop"),
    ("windows", "org.kde.plasma.windowlist"),
    ("menu", "org.kde.plasma.appmenu"),
    ("pip", "org.saphirre.pip"),
];

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "svg"];

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 48 && !id.starts_with('-')
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Letters, digits and a few harmless signs. These end up in configuration files and scripts.
fn plain(what: &str, s: &str) -> Result<()> {
    ensure!(s.len() <= 200, "{what} is too long");
    ensure!(!s.chars().any(|c| c.is_control() || "\"\\<>[]{}$`".contains(c)), "{what} contains a character that is not allowed: {s:?}");
    Ok(())
}

impl Rice {
    pub fn load(dir: &Path) -> Result<Rice> {
        let id = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        ensure!(valid_id(&id), "the folder name {id:?} can't be a rice id: use lowercase letters, digits and dashes");
        let path = dir.join("rice.toml");
        let text = fs::read_to_string(&path).with_context(|| format!("could not read {}", path.display()))?;
        let m: Manifest = toml::from_str(&text).with_context(|| format!("{} is not right", path.display()))?;
        let rice = Rice { id, dir: dir.to_path_buf(), m };
        rice.validate()?;
        Ok(rice)
    }

    fn validate(&self) -> Result<()> {
        let m = &self.m;
        ensure!(m.format == 1, "this rice needs a newer Saphirre (format {})", m.format);
        ensure!(!m.name.trim().is_empty(), "the rice has no name");
        for (what, s) in [("name", &m.name), ("author", &m.author), ("description", &m.description), ("license", &m.license),
            ("fonts.ui", &m.fonts.ui), ("fonts.mono", &m.fonts.mono)] {
            plain(what, s)?;
        }
        ensure!(!m.fonts.ui.contains(',') && !m.fonts.mono.contains(','), "a font name can't contain a comma");
        for (what, s) in [("icons.theme", &m.icons.theme), ("icons.cursor", &m.icons.cursor), ("wallpaper.installed", &m.wallpaper.installed)] {
            if let Some(s) = s {
                plain(what, s)?;
                ensure!(!s.contains('/') && !s.starts_with('.'), "{what} must be a name, not a path");
            }
        }
        let range = |what: &str, n: u32, low: u32, high: u32| {
            if (low..=high).contains(&n) { Ok(()) } else { bail!("{what} is {n}, but must be {low} to {high}") }
        };
        range("shape.size", m.shape.size, 0, 20)?;
        range("shape.border", m.shape.border, 0, 3)?;
        range("fonts.size", m.fonts.size, 7, 18)?;
        range("icons.cursor-size", m.icons.cursor_size.unwrap_or(24), 12, 128)?;
        range("window.title-height", m.window.title_height, 20, 56)?;
        ensure!((0.0..=4.0).contains(&m.motion.speed), "motion.speed must be 0 to 4");
        ensure!(m.panels.len() <= 4, "a rice can have at most 4 panels");
        for p in &m.panels {
            range("panel.size", p.size, 24, 160)?;
            ensure!(!(p.start.is_empty() && p.middle.is_empty() && p.end.is_empty()), "a panel needs at least one widget");
            for w in p.start.iter().chain(&p.middle).chain(&p.end) {
                let known = WIDGETS.iter().any(|(name, _)| name == w);
                let plugin = w.contains('.') && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
                ensure!(known || (m.kind == Kind::Full && plugin), "a theme can't place the widget {w:?}");
            }
        }
        if let Some(f) = &m.wallpaper.file {
            let ok = Path::new(f).extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()));
            plain("wallpaper.file", f)?;
            ensure!(ok && !f.contains('/') && !f.starts_with('.'), "wallpaper.file must be a picture in the rice's folder");
            ensure!(fs::symlink_metadata(self.dir.join(f)).is_ok_and(|d| d.is_file()), "the wallpaper {f} is missing");
            ensure!(m.wallpaper.installed.is_none(), "wallpaper: give file or installed, not both");
        }
        for e in fs::read_dir(&self.dir)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let kind = e.file_type()?;
            let expected = if kind.is_file() {
                name == "rice.toml" || name == "preview.png" || Some(&name) == m.wallpaper.file.as_ref()
                    || matches!(name.as_str(), "README.md" | "LICENSE")
            } else {
                kind.is_dir() && m.kind == Kind::Full && matches!(name.as_str(), "widgets" | "shell")
            };
            ensure!(expected, "{name} doesn't belong in a {} rice", if m.kind == Kind::Full { "full" } else { "theme" });
        }
        Ok(())
    }

    /// Folders with code, for the warning. Empty for themes.
    pub fn code(&self) -> Vec<String> {
        ["widgets", "shell"].into_iter().filter(|d| self.dir.join(d).is_dir()).map(String::from).collect()
    }

    /// Widgets that are there twice because a panel leaves out `start`, `middle` or `end` and gets the usual ones.
    pub fn doubled(&self) -> Result<Vec<String>> {
        let text: toml::Table = toml::from_str(&fs::read_to_string(self.dir.join("rice.toml"))?)?;
        let written = text.get("panel").and_then(|p| p.as_array()).cloned().unwrap_or_default();
        let all: Vec<&String> = self.m.panels.iter().flat_map(|p| p.start.iter().chain(&p.middle).chain(&p.end)).collect();
        let mut out = Vec::new();
        for (n, (p, written)) in self.m.panels.iter().zip(&written).enumerate() {
            for (part, widgets) in [("start", &p.start), ("middle", &p.middle), ("end", &p.end)] {
                let twice: Vec<&str> = widgets.iter().filter(|w| all.iter().filter(|o| **o == *w).count() > 1).map(String::as_str).collect();
                if written.get(part).is_none() && !twice.is_empty() {
                    out.push(format!("panel {} has no {part}, so it gets the usual one. There twice now: {}. For none, write {part} = []", n + 1, twice.join(", ")));
                }
            }
        }
        Ok(out)
    }

    /// Text that would be hard to read, worst first.
    pub fn weak_contrast(&self) -> Vec<String> {
        let c = &self.m.colors;
        let mut out = Vec::new();
        for (bn, b) in [("base", c.base), ("surface", c.surface), ("raised", c.raised), ("selected", c.selected)] {
            for (fname, f) in [("text", c.text), ("muted", c.muted), ("focus", c.focus), ("danger", c.danger), ("warning", c.warning), ("ok", c.ok)] {
                out.push((f.contrast(b), fname, bn));
            }
        }
        out.push((c.accent_text.contrast(c.accent), "accent-text", "accent"));
        out.retain(|(n, ..)| *n < 4.5);
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(n, f, b)| format!("{f} on {b}: {n:.1}, needs 4.5")).collect()
    }
}
