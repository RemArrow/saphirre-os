// SPDX-FileCopyrightText: 2007 Matthew Woehlke <mw_triad@users.sourceforge.net>
// SPDX-FileCopyrightText: 2007 Olaf Schmidt <ojschmidt@kde.org>
// SPDX-FileCopyrightText: 2021 Benjamin Port <benjamin.port@enioka.com>
// SPDX-FileCopyrightText: 2022 Tanbir Jishan <tantalising007@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Colour schemes: what KDE calculates with colours, and how a scheme gets into the settings that all programs read.
use crate::config::{Config, INSIDE, Value};
use crate::mime::data_folders;
use anyhow::{Context, Result};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use zbus::Connection;

/// 16 bits for each part, and rounded where Qt rounds, so that the numbers in the settings are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color([u16; 4]);

const FULL: f32 = 65535.;
/// How bright red, green and blue are
const WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];
const WHITE: Color = Color::rgb(255, 255, 255);
const BLACK: Color = Color::rgb(0, 0, 0);

/// Qt keeps colours outside of the range in 16-bit floating point numbers.
fn half(x: f32) -> f32 {
    let step = f32::from_bits(x.to_bits() & 0x7f80_0000).max(2f32.powi(-14)) / 1024.;
    (x / step).round_ties_even() * step
}

/// Qt goes from sRGB to its linear form through two matrices that should cancel out. What rounding leaves of them still
/// decides about the last digit of some colours.
fn through_matrices([r, g, b]: [f32; 3]) -> [f32; 3] {
    [r * 0.999_999_94 + g * 3.725_290_3e-8 + b * -2.980_232_2e-8, r * 2.342_858_4e-8 + g, b * 0.999_999_9]
}

fn between(a: f64, b: f64, part: f64) -> f64 { a + (b - a) * part }
fn normal(x: f64) -> f64 { if x < 1. { x.max(0.) } else { 1. } }

impl Color {
    /// KDE means "none" with this.
    pub const CLEAR: Self = Self([0; 4]);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self { Self([r as u16 * 0x101, g as u16 * 0x101, b as u16 * 0x101, 0xffff]) }

    /// Red, green, blue and how opaque it is, with 16 bits each
    pub const fn deep(all: [u16; 4]) -> Self { Self(all) }

    /// As in Qt's `QRgb`
    pub fn argb(all: u32) -> Self {
        let [a, r, g, b] = all.to_be_bytes().map(|p| u16::from(p) * 0x101);
        Self([r, g, b, a])
    }

    fn real(parts: [f64; 3], alpha: f64) -> Self {
        let mut parts = parts.map(|p| p as f32);
        if parts.iter().any(|p| !(0. ..=1.).contains(p)) {
            parts = parts.map(|p| half(p).clamp(0., 1.));
        }
        let [r, g, b] = parts.map(|p| (p * FULL).round() as u16);
        Self([r, g, b, (alpha as f32 * FULL).round() as u16])
    }

    fn parts(self) -> [f64; 3] {
        let [r, g, b, _] = self.0;
        [r, g, b].map(|p| f64::from(f32::from(p) / FULL))
    }

    fn alpha(self) -> f64 { f64::from(f32::from(self.0[3]) / FULL) }
    fn bytes(self) -> [u8; 4] { self.0.map(|p| ((u32::from(p) + 128) / 257) as u8) }
    fn luma(self) -> f64 { self.parts().iter().zip(WEIGHTS).map(|(p, w)| p.powf(2.2) * w).sum() }

    fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luma() + 0.05, other.luma() + 0.05);
        if a > b { a / b } else { b / a }
    }

    /// More light and less colour
    fn lighten(self, light: f64, less: f64) -> Self {
        let mut c = Hcy::from(self);
        c.y = 1. - normal((1. - c.y) * (1. - light));
        c.c = 1. - normal((1. - c.c) * less);
        c.into()
    }

    fn darken(self, dark: f64, more: f64) -> Self {
        let mut c = Hcy::from(self);
        c.y = normal(c.y * (1. - dark));
        c.c = normal(c.c * more);
        c.into()
    }

    fn shade(self, light: f64) -> Self {
        let mut c = Hcy::from(self);
        c.y = normal(c.y + light);
        c.into()
    }

    /// Half as bright
    pub fn darker(self) -> Self { Self::real(self.parts().map(|p| p / 2.), self.alpha()) }

    /// Half as bright again. What doesn't fit makes it paler.
    pub fn lighter(self) -> Self {
        let parts = self.parts();
        let (high, low) = (parts.iter().fold(0., |a: f64, b| a.max(*b)), parts.iter().fold(1., |a: f64, b| a.min(*b)));
        if high == low {
            return Self::real([(high * 1.5).min(1.); 3], self.alpha());
        }
        let (light, strong) = (high * 1.5, (high - low) / high);
        let strong = (strong - (light - 1.).max(0.)).max(0.);
        Self::real(parts.map(|p| light.min(1.) * (1. - strong * (high - p) / (high - low))), self.alpha())
    }

    /// Red, green and blue from 0 to 1, as Qt says them
    pub fn floats(self) -> [f64; 3] {
        let [r, g, b, _] = self.0;
        [r, g, b].map(|p| f64::from(f32::from(p) / FULL))
    }

    /// `#rrggbb`
    pub fn hex(self) -> String {
        let [r, g, b, _] = self.bytes();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    pub fn is_dark(self) -> bool {
        let [r, g, b, _] = self.bytes().map(u32::from);
        (r * 11 + g * 16 + b * 5) / 32 < 192
    }

    pub fn mix(self, other: Self, part: f64) -> Self {
        if part <= 0. {
            return self;
        } else if part >= 1. {
            return other;
        }
        let alpha = between(self.alpha(), other.alpha(), part);
        if alpha <= 0. {
            return Self::CLEAR;
        }
        let (a, b) = (self.parts(), other.parts());
        let all = [0, 1, 2].map(|i| between(a[i] * self.alpha(), b[i] * other.alpha(), part).clamp(0., 1.) / alpha);
        Self::real(all, alpha)
    }

    /// As much of the other colour as this contrast allows
    fn tint(self, other: Self, part: f64) -> Self {
        if part <= 0. {
            return self;
        } else if part >= 1. {
            return other;
        }
        let light = self.luma();
        let contrast = |a: f64, b: f64| if a > b { (a + 0.05) / (b + 0.05) } else { (b + 0.05) / (a + 0.05) };
        let wanted = 1. + (contrast(light, other.luma()) + 1.) * part * part * part;
        let (mut low, mut high, mut at) = (0., 1., 0.5);
        for _ in 0..12 {
            at = 0.5 * (low + high);
            let mixed = self.mix(other, f64::powf(at, 0.3));
            if contrast(light, between(light, mixed.luma(), at)) > wanted { high = at } else { low = at }
        }
        let mut c = Hcy::from(self.mix(other, f64::powf(at, 0.3)));
        c.y = between(light, c.y, at);
        c.into()
    }

    /// This much of it on top of an opaque colour
    fn over(self, below: Self, alpha: f64) -> Self {
        let alpha = (alpha as f32 * FULL).round() / FULL;
        let (a, b) = (self.bytes(), below.bytes());
        let [r, g, b] = [0, 1, 2].map(|i| (f64::from(alpha * f32::from(a[i])) + (1. - f64::from(alpha)) * f64::from(b[i])) as u8);
        Self::rgb(r, g, b)
    }

    /// An accent colour as background
    fn background(self, below: Self) -> Self { self.over(below, 0.7) }

    /// Text on this one
    fn writing(self, active: bool) -> Self {
        let text = if self.contrast(WHITE) < 4.5 { BLACK } else { WHITE };
        text.over(self, if active { 1. } else { 0.6 })
    }

    /// The same lightness, and some of the other one's hue. That is done in Oklab, where the two don't depend on each other.
    fn hue_of(self, other: Self, part: f64) -> Self {
        let ([l, a, b], [_, c, d]) = (self.lab(), other.lab());
        let blend = |a: f64, b: f64| {
            let (a, b, part) = (a as f32, b as f32, part as f32);
            f64::from((f64::from(a) * (1. - f64::from(part)) + f64::from(b * part)) as f32)
        };
        Self::from_lab([l, blend(a, c), blend(b, d)], self.alpha())
    }

    /// The matrices are from Björn Ottosson, in the public domain.
    fn lab(self) -> [f64; 3] {
        let linear = |x: f64| {
            let x = x as f32;
            if x < 0.04045 { 1. / 12.92 * x } else { (1. / 1.055 * x + 0.055 / 1.055).powf(2.4) }
        };
        let [r, g, b] = Self::real(through_matrices(self.parts().map(linear)).map(f64::from), 1.).parts();
        let l = f64::powf(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b, 1. / 3.);
        let m = f64::powf(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b, 1. / 3.);
        let s = f64::powf(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b, 1. / 3.);
        [
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        ]
    }

    fn from_lab([l, a, b]: [f64; 3], alpha: f64) -> Self {
        let cube = |x: f64| x * x * x;
        let (l, m, s) = (
            cube(l + 0.3963377774 * a + 0.2158037573 * b),
            cube(l - 0.1055613458 * a - 0.0638541728 * b),
            cube(l - 0.0894841775 * a - 1.2914855480 * b),
        );
        let linear = Self::real([
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ], 1.);
        let bent = |x: f32| {
            f64::from(if x < 0.04045 / 12.92 { 12.92 * x } else { (1.055f32.powf(2.4) * x).powf(1. / 2.4) - 0.055 })
        };
        Self::real(through_matrices(linear.parts().map(|p| p as f32)).map(bent), alpha)
    }
}

/// `r,g,b`, with a fourth number if it isn't opaque, or `#rrggbb`
impl Value for Color {
    fn read(text: &str) -> Option<Self> {
        if let Some(hex) = text.trim().strip_prefix('#') {
            let hex = match hex.len() {
                3 => hex.chars().flat_map(|c| [c, c]).collect(),
                6 | 8 => hex.to_owned(),
                _ => return None,
            };
            let all = u32::from_str_radix(&hex, 16).ok()?;
            return Some(Self::argb(if hex.len() == 6 { 0xff00_0000 | all } else { all }));
        }
        let all: Vec<u8> = text.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let (rgb, alpha) = all.split_first_chunk()?;
        let [r, g, b] = *rgb;
        match alpha {
            [] => Some(Self::rgb(r, g, b)),
            [a] => Some(Self::argb(u32::from_be_bytes([*a, r, g, b]))),
            _ => None,
        }
    }

    fn text(&self) -> String {
        let [r, g, b, a] = self.bytes();
        if a == 255 { format!("{r},{g},{b}") } else { format!("{r},{g},{b},{a}") }
    }
}

/// Hue, chroma and luma: what looks equally bright has the same luma.
struct Hcy {
    h: f64,
    c: f64,
    y: f64,
    alpha: f64,
}

impl From<Color> for Hcy {
    fn from(color: Color) -> Self {
        let [r, g, b] = color.parts().map(|p| normal(p).powf(2.2));
        let y = r * WEIGHTS[0] + g * WEIGHTS[1] + b * WEIGHTS[2];
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let size = 6. * (high - low);
        let h = if low == high {
            0.
        } else if r == high {
            (g - b) / size
        } else if g == high {
            (b - r) / size + 1. / 3.
        } else {
            (r - g) / size + 2. / 3.
        };
        let c = if low == high { 0. } else { f64::max((y - low) / y, (high - y) / (1. - y)) };
        Self { h, c, y, alpha: color.alpha() }
    }
}

impl From<Hcy> for Color {
    fn from(Hcy { h, c, y, alpha }: Hcy) -> Self {
        let (h, c, y) = (h.rem_euclid(1.) * 6., normal(c), normal(y));
        // Which part is the highest, which is in the middle, and how far up
        let (high, middle, up) = match h {
            0. ..1. => (0, 1, h),
            1. ..2. => (1, 0, 2. - h),
            2. ..3. => (1, 2, h - 2.),
            3. ..4. => (2, 1, 4. - h),
            4. ..5. => (2, 0, h - 4.),
            _ => (0, 2, 6. - h),
        };
        let own = WEIGHTS[high] + WEIGHTS[middle] * up;
        let (top, between, bottom) = if own >= y {
            (y + y * c * (1. - own) / own, y + y * c * (up - own) / own, y - y * c)
        } else {
            let rest = 1. - y;
            (y + rest * c, y + rest * c * (up - own) / (1. - own), y - rest * c * own / (1. - own))
        };
        let mut all = [bottom; 3];
        (all[high], all[middle]) = (top, between);
        Self::real(all.map(|p| normal(p).powf(1. / 2.2)), alpha)
    }
}

const SETS: [&str; 7] = ["View", "Window", "Button", "Selection", "Tooltip", "Complementary", "Header"];
const COLORS: [&str; 12] = [
    "BackgroundNormal", "BackgroundAlternate", "ForegroundNormal", "ForegroundInactive", "ForegroundActive", "ForegroundLink",
    "ForegroundVisited", "ForegroundNegative", "ForegroundNeutral", "ForegroundPositive", "DecorationFocus", "DecorationHover",
];
const ACCENTED: [&str; 4] = ["ForegroundActive", "ForegroundLink", "DecorationFocus", "DecorationHover"];
const EFFECTS: [&str; 9] = ["Enable", "ChangeSelectionColor", "IntensityEffect", "IntensityAmount", "ColorEffect", "ColorAmount", "Color", "ContrastEffect", "ContrastAmount"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Inactive,
    Disabled,
}

/// What programs use of one set of colours
#[derive(Clone, Copy, Debug)]
pub struct Shades {
    pub back: Color,
    pub text: Color,
    pub link: Color,
    pub visited: Color,
    pub negative: Color,
    pub neutral: Color,
    pub positive: Color,
    pub focus: Color,
    pub hover: Color,
}

/// Breeze Light, for what a scheme leaves out: background, text, link, visited, negative, neutral, positive
fn built_in(set: &str) -> [Color; 7] {
    let c = Color::rgb;
    let (dark, light) = (c(35, 38, 41), c(252, 252, 252));
    let usual = |back, text, link| [back, text, link, c(155, 89, 182), c(218, 68, 83), c(246, 116, 0), c(39, 174, 96)];
    let link = c(41, 128, 185);
    match set {
        "Window" => usual(c(239, 240, 241), dark, link),
        "Button" => usual(light, dark, link),
        "Selection" => [c(61, 174, 233), WHITE, c(253, 188, 75), c(155, 89, 182), c(176, 55, 69), c(198, 92, 0), c(23, 104, 57)],
        "Tooltip" => usual(c(247, 247, 247), dark, link),
        "Complementary" => usual(c(42, 46, 50), light, c(29, 153, 243)),
        "Header" => usual(c(222, 224, 226), dark, link),
        _ => usual(WHITE, dark, link),
    }
}

/// The colours of `set`, for example "View", as programs show them in this state.
pub fn shades(settings: &Config, set: &str, state: State) -> Shades {
    let (mut set, mut tint) = (set, None);
    let effects = "ColorEffects:Inactive";
    if set == "Selection" && state == State::Disabled {
        set = "Window";
    } else if set == "Selection" && state == State::Inactive && settings.get(effects, "ChangeSelectionColor", settings.get(effects, "Enable", true)) {
        // Only a hint of the usual colour is left.
        tint = Some(settings.get("Colors:Selection", "BackgroundNormal", built_in("Selection")[0]));
        set = "Window";
    }
    let read = |group: &str, [back, text, link, visited, negative, neutral, positive]: [Color; 7], [focus, hover]: [Color; 2]| {
        let color = |key, other| settings.get(group, key, other);
        Shades {
            back: color("BackgroundNormal", back),
            text: color("ForegroundNormal", text),
            link: color("ForegroundLink", link),
            visited: color("ForegroundVisited", visited),
            negative: color("ForegroundNegative", negative),
            neutral: color("ForegroundNeutral", neutral),
            positive: color("ForegroundPositive", positive),
            focus: color("DecorationFocus", focus),
            hover: color("DecorationHover", hover),
        }
    };
    let (mut other, mut marks) = (built_in(set), [Color::rgb(61, 174, 233), Color::rgb(147, 206, 233)]);
    if set == "Header" {
        let s = read("Colors:Window", other, marks);
        (other, marks) = ([s.back, s.text, s.link, s.visited, s.negative, s.neutral, s.positive], [s.focus, s.hover]);
    }
    let group = format!("Colors:{set}");
    let inactive = format!("{group}{INSIDE}Inactive");
    let has_own = state == State::Inactive && !settings.keys(&inactive).is_empty();
    let mut all = read(if has_own { &inactive } else { &group }, other, marks);
    if let Some(tint) = tint {
        all.back = all.back.tint(tint, 0.4);
    }
    if state != State::Active {
        let effects = Effects::read(settings, state);
        let back = all.back;
        for c in [&mut all.text, &mut all.link, &mut all.visited, &mut all.negative, &mut all.neutral, &mut all.positive, &mut all.focus, &mut all.hover] {
            *c = effects.text(*c, back);
        }
        all.back = effects.all(back);
    }
    all
}

/// How colours change where nothing can be done at the moment. Each has a kind and a strength.
#[derive(Default)]
struct Effects {
    light: (i32, f64),
    color: (i32, f64, Option<Color>),
    contrast: (i32, f64),
}

impl Effects {
    fn read(settings: &Config, state: State) -> Self {
        let is_disabled = state == State::Disabled;
        let group = if is_disabled { "ColorEffects:Disabled" } else { "ColorEffects:Inactive" };
        if !settings.get(group, "Enable", is_disabled) {
            return Self::default();
        }
        let effect = |name: &str, (kind, amount): (i32, f64)| (settings.get(group, &format!("{name}Effect"), kind), settings.get(group, &format!("{name}Amount"), amount));
        let usual = if is_disabled { [(2, 0.1), (0, 0.), (1, 0.65)] } else { [(0, 0.), (1, -0.9), (2, 0.25)] };
        let (kind, amount) = effect("Color", usual[1]);
        let color = settings.get(group, "Color", if is_disabled { Color::rgb(56, 56, 56) } else { Color::rgb(112, 111, 110) });
        Self { light: effect("Intensity", usual[0]), color: (kind, amount, Some(color)), contrast: effect("Contrast", usual[2]) }
    }

    fn all(&self, c: Color) -> Color {
        let (kind, light) = self.light;
        let c = match kind {
            1 => c.shade(light),
            2 => c.darken(light, 1.),
            3 => c.lighten(light, 1.),
            _ => c,
        };
        match self.color {
            (1, part, _) => c.darken(0., 1. - part),
            (2, part, Some(other)) => c.mix(other, part),
            (3, part, Some(other)) => c.tint(other, part),
            _ => c,
        }
    }

    fn text(&self, c: Color, back: Color) -> Color {
        self.all(match self.contrast {
            (1, part) => c.mix(back, part),
            (2, part) => c.tint(back, part),
            _ => c,
        })
    }
}

/// A colour scheme's file, without the settings of anybody.
struct Scheme(Config);

impl Scheme {
    fn color(&self, group: &str, key: &str, other: Color) -> Color { self.0.get(group, key, other) }

    /// The title bar's colours, for schemes without any of their own
    fn title(&self, state: State) -> [Color; 2] {
        let shades = shades(&self.0, "Header", state);
        [shades.back, shades.text]
    }
}

/// Settings with the colours that programs use now
pub fn now() -> Config {
    let settings = Config::open("kdeglobals");
    if !settings.keys("Colors:View").is_empty() {
        return settings;
    }
    let file = find(&settings.text("General", "ColorScheme").unwrap_or_default()).or_else(|| find("BreezeLight"));
    file.map_or(settings, |f| Config::at(&f.to_string_lossy(), PathBuf::new(), Vec::new(), false))
}

/// Where the file of a colour scheme is
pub fn find(name: &str) -> Option<PathBuf> { data_folders().iter().map(|f| f.join(format!("color-schemes/{name}.colors"))).find(|f| f.is_file()) }

/// What the settings know about the file of a scheme, to notice an update
pub fn mark(file: &[u8]) -> String { format!("{:x}", Sha1::digest(file)) }

/// Puts a scheme's colours into the settings that all programs read (kdeglobals), with an accent colour if there is one.
/// The caller saves them.
pub fn apply(file: &Path, settings: &mut Config, accent: Option<Color>) -> Result<()> {
    let bytes = fs::read(file).with_context(|| format!("can't read {}", file.display()))?;
    let name = file.to_str().context("odd name")?;
    apply_from(name, Some(&bytes), settings, accent, false);
    Ok(())
}

/// The same for a scheme that may not be there. Then it is all as Breeze Light has it. Returns the groups and keys that KDE's
/// own programs tell the others about: more of them with `is_told`.
pub fn apply_if_there(file: Option<&Path>, settings: &mut Config, accent: Option<Color>, is_told: bool) -> Vec<(String, String)> {
    let bytes = file.and_then(|f| fs::read(f).ok());
    apply_from(&file.unwrap_or(Path::new("/dev/null")).to_string_lossy(), bytes.as_deref(), settings, accent, is_told)
}

fn apply_from(name: &str, bytes: Option<&[u8]>, settings: &mut Config, accent: Option<Color>, is_told: bool) -> Vec<(String, String)> {
    let mut news = Vec::new();
    // Only what is different counts. What has been taken away before that is.
    let mut tell = |settings: &mut Config, group: &str, key: &str, value: &str, is_told: bool| {
        let old = settings.plain(group, key);
        settings.set(group, key, &value.to_owned());
        if is_told && settings.plain(group, key) != old {
            news.push((group.to_owned(), key.to_owned()));
        }
    };
    let accent = accent.or_else(|| Color::read(&settings.local("General", "AccentColor")?)).filter(|a| *a != Color::CLEAR);
    // At the next login KDE looks at this to see whether the scheme has changed.
    if let Some(bytes) = bytes {
        settings.set("General", "ColorSchemeHash", &mark(bytes));
    }
    let from = Scheme(Config::at(name, PathBuf::new(), Vec::new(), false));
    let is_title_accented = from.0.get("General", "TitlebarIsAccentColored", from.0.get("General", "accentActiveTitlebar", false));
    let tints = from.0.text("General", "TintFactor").is_some();
    let part = from.0.get("General", "TintFactor", 0.15);
    let window = from.color("Colors:Window", "BackgroundNormal", BLACK);

    for set in SETS {
        let group = format!("Colors:{set}");
        let inactive = format!("{group}{INSIDE}Inactive");
        for old in [&group, &inactive] {
            settings.keys(old).iter().for_each(|key| settings.delete(old, key));
        }
        let is_there = !from.0.keys(&inactive).is_empty();
        // Without these, title bars look like the rest of the window.
        if set == "Header" && !is_there && from.0.keys(&group).is_empty() {
            continue;
        }
        for key in COLORS {
            match accent {
                Some(mut accent) if ACCENTED.contains(&key) => {
                    let back = from.color(&group, "BackgroundNormal", BLACK);
                    if key == "ForegroundLink" && back.contrast(accent) < 5. {
                        accent = if accent.luma() > back.luma() { accent.lighten(0.5, 1.) } else { accent.darken(0.5, 1.) };
                    }
                    settings.set(&group, key, &accent);
                }
                Some(accent) if tints => settings.set(&group, key, &from.color(&group, key, BLACK).hue_of(accent, part)),
                _ => copy(&from.0, &group, settings, &group, key),
            }
        }
        if let Some(accent) = accent {
            if set == "Selection" {
                let back = accent.background(from.color("Colors:View", "BackgroundNormal", BLACK));
                ["BackgroundNormal", "BackgroundAlternate"].iter().for_each(|key| settings.set(&group, key, &back));
                ["ForegroundNormal", "ForegroundInactive"].iter().for_each(|key| settings.set(&group, key, &back.writing(true)));
            } else if set == "Button" {
                settings.set(&group, "BackgroundAlternate", &accent.background(from.color(&group, "BackgroundNormal", BLACK)));
            }
        }
        if is_there {
            for key in COLORS {
                // Also without an accent color: black takes a part of the color away then.
                if tints {
                    settings.set(&inactive, key, &from.color(&inactive, key, BLACK).hue_of(accent.unwrap_or(BLACK), part));
                } else if let Some(text) = from.0.text(if set == "Header" { "Colors:Window" } else { &inactive }, key) {
                    tell(settings, &inactive, key, &text, is_told);
                }
            }
        }
        if let Some(accent) = accent.filter(|_| set == "Header" && is_title_accented) {
            for (group, back, active) in [(&group, accent.background(window), true), (&inactive, window.hue_of(accent, part), false)] {
                settings.set(group, "BackgroundNormal", &back);
                settings.set(group, "ForegroundNormal", &back.writing(active));
            }
        }
    }

    let ([back, text], [dim_back, dim_text]) = (from.title(State::Active), from.title(State::Inactive));
    let title = [("active", back, text), ("inactive", dim_back, dim_text)];
    for (state, back, text) in title {
        for (what, color) in [("Background", back), ("Foreground", text), ("Blend", back)] {
            let key = format!("{state}{what}");
            tell(settings, "WM", &key, &from.color("WM", &key, color).text(), is_told);
        }
    }
    tell(settings, "KDE", "frameContrast", &from.0.get("KDE", "frameContrast", 0.2f64).text(), true);
    tell(settings, "KDE", "contrast", &from.0.get("KDE", "contrast", 7).text(), true);
    if let Some(accent) = accent {
        let tinted = window.hue_of(accent, part);
        let title = if is_title_accented { Some(accent.background(window)) } else { tints.then_some(tinted) };
        for (state, back) in [("active", title), ("inactive", tints.then_some(tinted))] {
            if let Some(back) = back {
                tell(settings, "WM", &format!("{state}Background"), &back.text(), true);
                tell(settings, "WM", &format!("{state}Foreground"), &back.writing(state == "active").text(), true);
            }
        }
    }
    for state in ["Inactive", "Disabled"] {
        let group = format!("ColorEffects:{state}");
        EFFECTS.iter().for_each(|key| tell(settings, &group, key, &from.0.text(&group, key).unwrap_or_default(), true));
    }
    news.sort();
    news.dedup();
    news
}

/// Saves the settings, and tells the programs that run.
pub async fn save(bus: &Connection, settings: Config) -> Result<()> {
    let mut news = HashMap::<_, Vec<_>>::new();
    // Programs read the colours again when they hear about the palette.
    for (group, key) in settings.changed().into_iter().filter(|(group, key)| !group.starts_with("Colors:") && key != "ColorSchemeHash") {
        news.entry(group).or_default().push(key.into_bytes());
    }
    let path = settings.bus_path();
    settings.saved().await?;
    bus.emit_signal(None::<&str>, path, "org.kde.kconfig.notify", "ConfigChanged", &news).await?;
    // 0 is the palette.
    Ok(bus.emit_signal(None::<&str>, "/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(0i32, 0i32)).await?)
}

fn copy(from: &Config, group: &str, to: &mut Config, new: &str, key: &str) {
    if let Some(text) = from.text(group, key) {
        to.set(new, key, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        for text in ["1,2,3", "0,0,0,0", "255,255,255,254"] {
            assert_eq!(Color::read(text).unwrap().text(), text);
        }
        let read = |t: &str| Color::read(t).map(|c| c.text());
        assert_eq!([" 1, 2 ,3 ", "1,2,3,255", "#fff", "#010203", "#80010203"].map(|t| read(t).unwrap()), ["1,2,3", "1,2,3", "255,255,255", "1,2,3", "1,2,3,128"]);
        assert!(["", "1,2", "1,2,3,4,5", "1,2,256", "1,2,x", "invalid", "#12", "#xyz"].iter().all(|t| read(t).is_none()));
    }

    #[test]
    fn halves() {
        assert_eq!([0., 1., 0.5, 1.5, 1.0004, 1.0005, 1e-9, -0.1].map(half), [0., 1., 0.5, 1.5, 1., 1. + 1. / 1024., 0., -1638. / 16384.]);
    }

    #[test]
    fn there_and_back() {
        for argb in (0..0x100_0000).step_by(4099).chain([0, 0xffffff, 0xff0000, 0xff00, 0xff]) {
            let color = Color::argb(0xff00_0000 | argb);
            assert_eq!((Color::from(Hcy::from(color)).bytes(), color.hue_of(BLACK, 0.).bytes()), (color.bytes(), color.bytes()));
        }
    }

    /// As KDE's own code says
    #[test]
    fn tints() {
        let tint = |r, g, b| Color::rgb(r, g, b).hue_of(Color::rgb(23, 254, 138), 0.15).bytes();
        assert_eq!([tint(16, 236, 18), tint(200, 100, 50)], [[0, 236, 49, 255], [182, 114, 51, 255]]);
    }

    #[test]
    fn contrasts() {
        assert_eq!(WHITE.contrast(BLACK), 21.);
        assert_eq!((WHITE.writing(true), BLACK.writing(true), BLACK.writing(false)), (BLACK, WHITE, Color::rgb(153, 153, 153)));
    }
}
