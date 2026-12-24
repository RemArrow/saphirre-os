//! SVG files with named parts, the way KDE's frame engine wants them: eight borders and a middle.
use crate::color::Color;
use crate::model::Corner;
use std::fmt::Write;

#[derive(Clone, Copy, Debug)]
pub struct Paint(pub Color, pub f64);
impl From<Color> for Paint {
    fn from(c: Color) -> Self { Paint(c, 1.0) }
}
impl Paint {
    fn attr(self) -> String {
        if self.1 >= 1.0 { format!("fill=\"{}\"", self.0) } else { format!("fill=\"{}\" fill-opacity=\"{:.3}\"", self.0, self.1) }
    }
}
const NOTHING: Paint = Paint(Color([0, 0, 0]), 0.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Top, Right, Bottom, Left }
pub const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];
impl Side {
    pub fn name(self) -> &'static str {
        match self { Side::Top => "top", Side::Right => "right", Side::Bottom => "bottom", Side::Left => "left" }
    }
}

/// Top left, top right, bottom right, bottom left.
pub type Corners = [bool; 4];
pub const ALL: Corners = [true; 4];
pub const TOP: Corners = [true, true, false, false];
pub const BOTTOM: Corners = [false, false, true, true];

#[derive(Clone, Debug)]
pub struct Frame {
    pub fill: Option<Paint>,
    pub line: Option<Paint>,
    pub width: f64,
    pub size: f64,
    pub corners: Corners,
    /// A thick line along one side, inside the frame.
    pub bar: Option<(Side, f64, Paint)>,
    /// Room kept free around the contents: top, right, bottom, left.
    pub margin: Option<[f64; 4]>,
    /// Shadow around the frame, drawn as part of it: how far it reaches, and how dark.
    pub shadow: Option<(f64, f64)>,
}
impl Default for Frame {
    fn default() -> Self {
        Frame { fill: None, line: None, width: 0.0, size: 0.0, corners: ALL, bar: None, margin: None, shadow: None }
    }
}

pub struct Svg { style: Corner, defs: String, body: String, y: f64, n: u32 }

/// A point in a box of side `e`, mirrored so that every corner can be described as the top left one.
#[derive(Clone, Copy)]
struct Mirror { x: f64, y: f64, e: f64, right: bool, bottom: bool }
impl Mirror {
    fn at(&self, px: f64, py: f64) -> String {
        let x = if self.right { self.e - px } else { px };
        let y = if self.bottom { self.e - py } else { py };
        format!("{:.3} {:.3}", self.x + x, self.y + y)
    }
}

impl Svg {
    pub fn new(style: Corner) -> Svg { Svg { style, defs: String::new(), body: String::new(), y: 0.0, n: 0 } }

    pub fn finish(self) -> String {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" width=\"200\" height=\"{0:.0}\" viewBox=\"0 0 200 {0:.0}\">\n<defs>{1}</defs>\n{2}</svg>\n",
            self.y.max(1.0), self.defs, self.body)
    }

    /// Start a named part, `w` by `h`, and get its top left corner. `draw` puts pictures in it.
    pub fn part(&mut self, id: &str, w: f64, h: f64) -> (f64, f64) {
        let (x, y) = (2.0, self.y + 2.0);
        // The clear box gives the part its exact size, whatever is drawn in it.
        let _ = writeln!(self.body, "<g id=\"{id}\"><path fill=\"#000\" fill-opacity=\"0\" d=\"M{x:.3} {y:.3}h{w:.3}v{h:.3}h-{w:.3}z\"/></g>");
        self.y += h.ceil() + 4.0;
        (x, y)
    }

    pub fn draw(&mut self, art: &str) {
        if let Some(at) = self.body.rfind("</g>") { self.body.insert_str(at, art); }
    }

    /// A size that KDE reads, with nothing to see. A part without size would count as missing.
    pub fn hint(&mut self, id: &str, w: f64, h: f64) { self.part(id, w.max(0.001), h.max(0.001)); }

    pub fn rect(x: f64, y: f64, w: f64, h: f64, p: Paint) -> String {
        if w <= 0.0 || h <= 0.0 { return String::new(); }
        format!("<path {} d=\"M{x:.3} {y:.3}h{w:.3}v{h:.3}h-{w:.3}z\"/>", p.attr())
    }

    pub fn set_style(&mut self, style: Corner) { self.style = style; }

    /// The left end of a bar, or the right end if `flip`.
    pub fn end_path(&self, x: f64, y: f64, w: f64, h: f64, size: f64, flip: bool) -> String {
        let s = size.min(w).min(h / 2.0).max(0.0);
        let at = |px: f64, py: f64| format!("{:.3} {:.3}", x + if flip { w - px } else { px }, y + py);
        let turn = |to: String| match self.style {
            Corner::Round if s > 0.0 => format!("A{s} {s} 0 0 {} {to}", u8::from(!flip)),
            _ => format!("L{to}"),
        };
        let s = if self.style == Corner::Square { 0.0 } else { s };
        format!("M{}L{}L{}L{}{}L{}{}z", at(s, 0.0), at(w, 0.0), at(w, h), at(s, h), turn(at(0.0, h - s)), at(0.0, s), turn(at(s, 0.0)))
    }

    /// A whole shape with this rice's corners.
    pub fn shape(&self, x: f64, y: f64, w: f64, h: f64, size: f64, p: Paint) -> String {
        format!("<path {} d=\"{}\"/>", p.attr(), self.shape_path(x, y, w, h, size))
    }

    pub fn shape_path(&self, x: f64, y: f64, w: f64, h: f64, size: f64) -> String {
        let s = size.min(w / 2.0).min(h / 2.0).max(0.0);
        let (r, b) = (x + w, y + h);
        match self.style {
            Corner::Square => format!("M{x} {y}H{r}V{b}H{x}z"),
            Corner::Cut => format!("M{} {y}H{}L{r} {}V{}L{} {b}H{}L{x} {}V{}z", x + s, r - s, y + s, b - s, r - s, x + s, b - s, y + s),
            Corner::Round => format!("M{} {y}H{}A{s} {s} 0 0 1 {r} {}V{}A{s} {s} 0 0 1 {} {b}H{}A{s} {s} 0 0 1 {x} {}V{}A{s} {s} 0 0 1 {} {y}z",
                x + s, r - s, y + s, b - s, r - s, x + s, b - s, y + s, x + s),
        }
    }

    /// The outline and the area inside the border, for the corner box described by `m`.
    fn corner_paths(&self, m: Mirror, s: f64, b: f64, cut: bool) -> (String, String) {
        let e = m.e;
        let style = if cut && s > 0.0 { self.style } else { Corner::Square };
        let sweep = u8::from(m.right == m.bottom);
        let path = |from: (f64, f64), to: (f64, f64), inset: f64, arc: Option<f64>| {
            let end = match arc {
                Some(r) => format!("A{r:.3} {r:.3} 0 0 {sweep} {}", m.at(from.0, from.1)),
                None => String::new(),
            };
            format!("M{}L{}L{}L{}L{}{end}z", m.at(from.0, from.1), m.at(e, inset), m.at(e, e), m.at(inset, e), m.at(to.0, to.1))
        };
        match style {
            Corner::Square => (path((0.0, 0.0), (0.0, 0.0), 0.0, None), path((b, b), (b, b), b, None)),
            Corner::Cut => {
                let k = s + b * (std::f64::consts::SQRT_2 - 1.0);
                (path((s, 0.0), (0.0, s), 0.0, None), path((k, b), (b, k), b, None))
            }
            Corner::Round => {
                let r = s - b;
                let inner = if r > 0.0 { path((s, b), (b, s), b, Some(r)) } else { path((b, b), (b, b), b, None) };
                (path((s, 0.0), (0.0, s), 0.0, Some(s)), inner)
            }
        }
    }

    fn gradient(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, radius: Option<f64>, dark: f64) -> String {
        self.n += 1;
        let id = format!("s{}", self.n);
        // Falls off quickly at first and then slowly, like a soft light from above.
        let stops: String = [(0.0, 1.0), (0.25, 0.58), (0.5, 0.27), (0.75, 0.08), (1.0, 0.0)].iter()
            .map(|(at, a)| format!("<stop offset=\"{at}\" stop-color=\"#000\" stop-opacity=\"{:.3}\"/>", a * dark)).collect();
        let _ = match radius {
            Some(r) => write!(self.defs, "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{x1}\" cy=\"{y1}\" r=\"{r}\">{stops}</radialGradient>"),
            None => write!(self.defs, "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\">{stops}</linearGradient>"),
        };
        id
    }

    /// The nine parts of a frame plus its margins. `prefix` is empty or a name.
    pub fn frame(&mut self, prefix: &str, f: &Frame) {
        const LONG: f64 = 16.0;
        let id = |part: &str| if prefix.is_empty() { part.to_string() } else { format!("{prefix}-{part}") };
        let b = if f.line.is_some() { f.width } else { 0.0 };
        let s = if self.style == Corner::Square { 0.0 } else { f.size };
        let bar = f.bar.map_or(0.0, |(_, n, _)| n);
        let e = (s + b).max(bar).max(1.0).ceil();
        let (reach, dark) = f.shadow.unwrap_or((0.0, 0.0));
        let fill = f.fill.unwrap_or(NOTHING);
        // Solid: the border colour first and the inside on top, which leaves no gaps. Clear: only a ring.
        let solid = fill.1 >= 1.0;
        let full = e + reach;

        for (i, (name, right, bottom)) in [("topleft", false, false), ("topright", true, false), ("bottomright", true, true), ("bottomleft", false, true)]
            .into_iter().enumerate()
        {
            let y = self.y + 2.0;
            let m = Mirror { x: 2.0 + if right { 0.0 } else { reach }, y: y + if bottom { 0.0 } else { reach }, e, right, bottom };
            let (outer, inner) = self.corner_paths(m, s, b, f.corners[i]);
            let mut draw = String::new();
            if reach > 0.0 {
                let c = Mirror { x: 2.0, y, e: full, right, bottom }.at(full, full);
                let (cx, cy) = c.split_once(' ').unwrap();
                let g = self.gradient(cx.parse().unwrap(), cy.parse().unwrap(), 0.0, 0.0, Some(full), dark);
                let _ = write!(draw, "<path fill=\"url(#{g})\" d=\"M2 {y}h{full}v{full}h-{full}z\"/>");
            }
            match f.line {
                Some(line) if solid => { let _ = write!(draw, "<path {} d=\"{outer}\"/><path {} d=\"{inner}\"/>", line.attr(), fill.attr()); }
                Some(line) => { let _ = write!(draw, "<path {} d=\"{inner}\"/><path {} fill-rule=\"evenodd\" d=\"{outer}{inner}\"/>", fill.attr(), line.attr()); }
                None => { let _ = write!(draw, "<path {} d=\"{outer}\"/>", fill.attr()); }
            }
            if let Some((side, n, p)) = f.bar {
                let start = if f.corners[i] { s } else { 0.0 };
                let bx = m.x + if right { 0.0 } else { start };
                let by = m.y + if bottom { 0.0 } else { start };
                draw += &match side {
                    Side::Top if !bottom => Self::rect(bx, m.y, e - start, n, p),
                    Side::Bottom if bottom => Self::rect(bx, m.y + e - n, e - start, n, p),
                    Side::Left if !right => Self::rect(m.x, by, n, e - start, p),
                    Side::Right if right => Self::rect(m.x + e - n, by, n, e - start, p),
                    _ => String::new(),
                };
            }
            self.part(&id(name), full, full);
            self.draw(&draw);
        }

        for side in SIDES {
            let wide = matches!(side, Side::Top | Side::Bottom);
            let (w, h) = if wide { (LONG, full) } else { (full, LONG) };
            let y = self.y + 2.0;
            let shadow = (reach > 0.0).then(|| match side {
                Side::Top => self.gradient(0.0, y + full, 0.0, y, None, dark),
                Side::Bottom => self.gradient(0.0, y, 0.0, y + full, None, dark),
                Side::Left => self.gradient(2.0 + full, 0.0, 2.0, 0.0, None, dark),
                Side::Right => self.gradient(2.0, 0.0, 2.0 + full, 0.0, None, dark),
            });
            let (x, y) = self.part(&id(side.name()), w, h);
            let mut d = String::new();
            if let Some(g) = shadow { let _ = write!(d, "<path fill=\"url(#{g})\" d=\"M{x} {y}h{w}v{h}h-{w}z\"/>"); }
            // (distance from the outside, thickness, paint)
            let mut strip = |from: f64, thick: f64, p: Paint| d += &match side {
                Side::Top => Self::rect(x, y + reach + from, LONG, thick, p),
                Side::Bottom => Self::rect(x, y + e - from - thick, LONG, thick, p),
                Side::Left => Self::rect(x + reach + from, y, thick, LONG, p),
                Side::Right => Self::rect(x + e - from - thick, y, thick, LONG, p),
            };
            strip(0.0, b, f.line.unwrap_or(NOTHING));
            strip(b, e - b, fill);
            if let Some((at, n, p)) = f.bar && at == side { strip(0.0, n, p); }
            self.draw(&d);
        }
        let (x, y) = self.part(&id("center"), LONG, LONG);
        self.draw(&Self::rect(x, y, LONG, LONG, fill));
        if let Some(m) = f.margin {
            for (side, n) in SIDES.into_iter().zip(m) {
                self.hint(&id(&format!("hint-{}-margin", side.name())), n, n);
            }
        }
    }

    /// Shadow pieces that go around a popup or panel. They reach under it, so cut corners aren't left bare.
    pub fn shadow(&mut self, size: f64, reach: f64, dark: f64) {
        let under = size.ceil() + 2.0;
        self.frame("shadow", &Frame { size: 0.0, shadow: Some((reach + under - 1.0, dark)), corners: [false; 4], ..Frame::default() });
        for side in SIDES { self.hint(&format!("shadow-hint-{}-margin", side.name()), reach, reach); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::WHITE;

    #[test]
    fn a_frame_has_all_its_parts_and_mirrored_corners() {
        let mut s = Svg::new(Corner::Cut);
        s.frame("normal", &Frame { fill: Some(WHITE.into()), line: Some(WHITE.into()), width: 1.0, size: 4.0, margin: Some([1.0; 4]), ..Frame::default() });
        let out = s.finish();
        for part in ["topleft", "top", "topright", "left", "center", "right", "bottomleft", "bottom", "bottomright", "hint-left-margin"] {
            assert_eq!(out.matches(&format!("id=\"normal-{part}\"")).count(), 1, "{part}");
        }
        // Top left at (2,2): the outline starts 4 to the right, the inside 1 down and a bit further right.
        assert!(out.contains("M6.000 2.000L7.000 2.000"), "{out}");
        assert!(out.contains("M6.414 3.000"), "{out}");
    }
}
