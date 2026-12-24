//! Making a rice from a few choices: one colour is enough, and the text is always readable.
use crate::apply::Places;
use crate::color::{BLACK, Color, WHITE};
use crate::model::{Colors, Corner, Edge, Mode, Rice, valid_id};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    pub name: String,
    pub accent: Color,
    pub mode: Mode,
    pub corner: Corner,
    pub size: u32,
    pub edge: Edge,
    pub floating: bool,
    /// A picture to copy, or nothing for the wallpaper of Saphirre.
    pub wallpaper: Option<PathBuf>,
}

/// OKLCH: lightness 0 to 1, colourfulness, and hue in radians. Equal steps look equal, unlike in RGB.
#[derive(Clone, Copy)]
struct Lch(f64, f64, f64);

impl Lch {
    fn of(c: Color) -> Lch {
        let [r, g, b] = c.0.map(|c| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let (a, b) = (1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s);
        Lch(0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, a.hypot(b), b.atan2(a))
    }

    fn rgb(self) -> [f64; 3] {
        let Lch(l, c, h) = self;
        let (a, b) = (c * h.cos(), c * h.sin());
        let x = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let y = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let z = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        [4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z, -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z,
            -0.0041960863 * x - 0.7034186147 * y + 1.7076147010 * z]
    }

    /// The nearest colour a screen can show, keeping lightness and hue.
    fn color(self) -> Color {
        let fits = |c: Lch| c.rgb().iter().all(|v| (-0.0005..=1.0005).contains(v));
        let mut c = Lch(self.0.clamp(0.0, 1.0), self.1, self.2);
        while !fits(c) && c.1 > 0.0 { c.1 = (c.1 - 0.004).max(0.0); }
        Color(c.rgb().map(|v| {
            let v = v.clamp(0.0, 1.0);
            ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
        }))
    }
}

/// All colours of a rice from its accent.
pub fn palette(accent: Color, mode: Mode) -> Colors {
    let Lch(_, strength, hue) = Lch::of(accent);
    let dark = mode == Mode::Dark;
    // Greys take a hint of the accent, as much as it has to give.
    let grey = |l: f64, tint: f64| Lch(l, (strength * tint).min(0.045), hue).color();
    let [base, surface, raised, line] = if dark { [(0.165, 0.16), (0.215, 0.2), (0.275, 0.24), (0.435, 0.3)] } else { [(0.945, 0.08), (0.99, 0.03), (0.905, 0.12), (0.72, 0.25)] }
        .map(|(l, t)| grey(l, t));
    let selected = Lch(if dark { 0.3 } else { 0.86 }, strength.min(if dark { 0.09 } else { 0.07 }), hue).color();
    // Moves away from the background until it can be read on every one of them.
    let readable = |c: Lch, needed: f64| {
        let mut c = c;
        for _ in 0..100 {
            let shown = c.color();
            if [base, surface, raised, selected].iter().all(|b| shown.contrast(*b) >= needed) { return shown; }
            c.0 += if dark { 0.01 } else { -0.01 };
        }
        if dark { WHITE } else { BLACK }
    };
    let sign = |hue: f64| readable(Lch(if dark { 0.79 } else { 0.5 }, 0.13, hue.to_radians()), 4.6);
    Colors {
        base, surface, raised, line, selected, accent,
        text: readable(Lch(if dark { 0.975 } else { 0.22 }, (strength * 0.06).min(0.02), hue), 7.0),
        muted: readable(Lch(if dark { 0.79 } else { 0.45 }, (strength * 0.2).min(0.035), hue), 4.6),
        accent_text: if WHITE.contrast(accent) >= 4.5 || WHITE.contrast(accent) > BLACK.contrast(accent) { WHITE } else { BLACK },
        focus: readable(Lch(if dark { 0.77 } else { 0.5 }, strength.min(0.16), hue), 4.6),
        danger: sign(22.0), warning: sign(80.0), ok: sign(165.0),
    }
}

fn word<T: std::fmt::Debug>(v: T) -> String { format!("{v:?}").to_lowercase() }

pub fn list(c: &Colors) -> [(&'static str, Color); 13] {
    [("base", c.base), ("surface", c.surface), ("raised", c.raised), ("line", c.line), ("text", c.text), ("muted", c.muted), ("accent", c.accent),
        ("accent-text", c.accent_text), ("focus", c.focus), ("selected", c.selected), ("danger", c.danger), ("warning", c.warning), ("ok", c.ok)]
}

/// Lowercase letters, digits and dashes from a name, for the folder.
pub fn id(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() { out.push(c); } else if !out.is_empty() && !out.ends_with('-') { out.push('-'); }
    }
    out.truncate(48);
    let out = out.trim_end_matches('-');
    if out.is_empty() { "my-rice".into() } else { out.into() }
}

/// Write the rice into the user's rices. An existing one is never touched.
pub fn save(p: &Places, d: &Design) -> Result<Rice> {
    let id = id(&d.name);
    ensure!(valid_id(&id) && !p.rices().join(&id).exists(), "you already have a rice called {id}; choose another name");
    let staging = p.rices().join(format!(".new-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let dir = staging.join(&id);
    fs::create_dir_all(&dir)?;
    let result = (|| {
        let mut t = format!("# Every setting is described in https://github.com/RemArrow/saphirre-os/blob/main/docs/RICES.md\nformat = 1\nkind = \"theme\"\n\
            name = {}\nmode = \"{}\"\n\n[colors]\n", toml::Value::from(d.name.trim()), word(d.mode));
        for (name, c) in list(&palette(d.accent, d.mode)) { let _ = writeln!(t, "{name} = \"{c}\""); }
        let _ = write!(t, "\n[shape]\ncorner = \"{}\"\nsize = {}\n\n[wallpaper]\n", word(d.corner), d.size);
        if let Some(from) = &d.wallpaper {
            let ext = from.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
            fs::copy(from, dir.join(format!("wallpaper.{ext}")))?;
            let _ = writeln!(t, "file = {}", toml::Value::from(format!("wallpaper.{ext}")));
        } else {
            let _ = writeln!(t, "installed = \"{}\"", if d.mode == Mode::Dark { "Saphirre" } else { "SaphirreLight" });
        }
        let _ = write!(t, "\n[[panel]]\nedge = \"{}\"\nfloating = {}\n", word(d.edge), d.floating);
        if d.floating { t += "length = \"fit\"\n"; }
        fs::write(dir.join("rice.toml"), t)?;
        Rice::load(&dir)?;
        fs::rename(&dir, p.rices().join(&id))?;
        Rice::load(&p.rices().join(&id))
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}
