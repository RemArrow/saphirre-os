//! The Plasma style: every frame and control on the panel, in popups and on the desktop.
use crate::color::Color;
use crate::model::{Colors, Corner, Rice};
use crate::svg::{BOTTOM, Frame, Paint, SIDES, Side, Svg, TOP};
use crate::out::Out;
use anyhow::Result;
use serde_json::json;

struct Look<'a> { c: &'a Colors, corner: Corner, size: f64, small: f64, border: f64 }

impl Look<'_> {
    fn svg(&self) -> Svg {
        let mut s = Svg::new(self.corner);
        s.hint("hint-stretch-borders", 1.0, 1.0);
        s
    }
    /// A filled frame with the rice's border.
    fn boxed(&self, fill: Color, line: Color, size: f64, margin: [f64; 4]) -> Frame {
        Frame { fill: Some(fill.into()), line: Some(line.into()), width: self.border, size, margin: Some(margin), ..Frame::default() }
    }
    fn clear(&self, size: f64, margin: [f64; 4]) -> Frame {
        Frame { size, margin: Some(margin), ..Frame::default() }
    }
    /// Only an outline, for keyboard focus. Always visible, even in rices without borders.
    fn ring(&self, size: f64, margin: [f64; 4]) -> Frame {
        Frame { line: Some(self.c.focus.into()), width: self.border.max(1.0) + 0.5, size, margin: Some(margin), ..Frame::default() }
    }
    fn hover(&self) -> Color { self.c.raised.mix(self.c.text, 0.07) }

    fn popup(&self, margin: f64, reach: f64) -> String {
        let mut s = self.svg();
        s.frame("", &self.boxed(self.c.surface, self.c.line, self.size, [margin; 4]));
        for side in SIDES { s.hint(&format!("hint-{}-inset", side.name()), 0.0, 0.0); }
        s.shadow(self.size, reach, 0.55);
        s.finish()
    }

    fn panel(&self) -> String {
        let mut s = self.svg();
        s.frame("", &self.boxed(self.c.surface, self.c.line, self.size, [3.0; 4]));
        s.frame("thick", &self.clear(0.0, [6.0; 4]));
        for side in SIDES { s.hint(&format!("floating-hint-{}-margin", side.name()), 8.0, 8.0); }
        s.shadow(self.size, 12.0, 0.45);
        s.finish()
    }

    fn button(&self) -> String {
        let (c, m) = (self.c, [6.0, 6.0, 6.0, 6.0]);
        let mut s = self.svg();
        s.frame("normal", &self.boxed(c.raised, c.line, self.small, m));
        s.frame("hover", &self.boxed(self.hover(), c.focus, self.small, m));
        s.frame("pressed", &self.boxed(c.selected, c.focus, self.small, m));
        s.frame("focus", &self.ring(self.small, m));
        s.frame("toolbutton-hover", &self.boxed(self.hover(), c.line, self.small, m));
        s.frame("toolbutton-pressed", &self.boxed(c.selected, c.focus, self.small, m));
        s.frame("toolbutton-focus", &self.ring(self.small, m));
        s.finish()
    }

    fn line_edit(&self) -> String {
        let (c, m) = (self.c, [6.0; 4]);
        let mut s = self.svg();
        s.hint("hint-focus-over-base", 1.0, 1.0);
        s.frame("base", &self.boxed(c.base, c.line, self.small, m));
        s.frame("hover", &Frame { line: Some(c.focus.into()), width: self.border.max(1.0), ..self.clear(self.small, m) });
        // Plasma puts these outside the field by the size of their margins.
        s.frame("focus", &self.ring(self.small, [0.0; 4]));
        s.frame("focusframe", &self.ring(self.small, [0.0; 4]));
        s.finish()
    }

    /// Rows and tiles that can be pointed at and chosen.
    fn item(&self, states: &[&str], m: [f64; 4]) -> String {
        let c = self.c;
        let mut s = self.svg();
        for state in states {
            let f = match *state {
                "hover" => Frame { fill: Some(self.hover().into()), ..self.clear(self.small, m) },
                "selected" | "pressed" => self.boxed(c.selected, c.focus.mix(c.selected, 0.35), self.small, m),
                "selected+hover" => self.boxed(c.selected.mix(c.text, 0.07), c.focus, self.small, m),
                "section" => Frame { fill: Some(c.raised.into()), ..self.clear(self.small, m) },
                _ => self.clear(self.small, m),
            };
            s.frame(state, &f);
        }
        s.finish()
    }

    fn plain_frames(&self) -> String {
        let (c, m) = (self.c, [6.0; 4]);
        let mut s = self.svg();
        s.frame("plain", &self.boxed(c.surface, c.line, self.small, m));
        s.frame("raised", &self.boxed(c.raised, c.line, self.small, m));
        s.frame("sunken", &self.boxed(c.base, c.line, self.small, m));
        s.finish()
    }

    /// The strip at the top or bottom of a popup. It sits inside the popup's own border.
    fn heading(&self) -> String {
        let c = self.c;
        let inner = (self.size - self.border).max(0.0);
        let mut s = self.svg();
        for (name, corners, side) in [("header", TOP, Side::Bottom), ("footer", BOTTOM, Side::Top)] {
            let line = self.border.max(1.0);
            s.frame(name, &Frame { fill: Some(c.raised.into()), size: inner, corners, bar: Some((side, line, c.line.into())), ..Frame::default() });
        }
        for side in SIDES { s.hint(&format!("hint-{}-margin", side.name()), 4.0, 4.0); }
        s.finish()
    }

    fn tabs(&self) -> String {
        let mut s = self.svg();
        let sides = [("north", Side::Bottom), ("south", Side::Top), ("west", Side::Right), ("east", Side::Left)];
        for (name, bar) in sides {
            let m = if matches!(bar, Side::Top | Side::Bottom) { [6.0, 8.0, 6.0, 8.0] } else { [8.0, 6.0, 8.0, 6.0] };
            s.frame(&format!("{name}-active-tab"), &Frame {
                fill: Some(self.c.selected.into()), bar: Some((bar, 2.0, self.c.focus.into())), ..self.clear(self.small, m)
            });
        }
        s.frame("active-tab", &Frame { fill: Some(self.c.selected.into()), ..self.clear(self.small, [6.0; 4]) });
        s.finish()
    }

    /// Task buttons. The marker is a thick line on the side of the screen's edge.
    fn tasks(&self) -> String {
        let c = self.c;
        let m = [4.0; 4];
        let mut s = self.svg();
        for (place, side) in [("", Side::Bottom), ("south-", Side::Bottom), ("north-", Side::Top), ("west-", Side::Left), ("east-", Side::Right)] {
            let mut add = |state: &str, fill: Option<Color>, bar: Option<Color>| {
                s.frame(&format!("{place}{state}"), &Frame {
                    fill: fill.map(Paint::from), bar: bar.map(|b| (side, 2.0, b.into())), ..self.clear(self.small, m)
                });
            };
            add("normal", Some(c.surface.mix(c.raised, 0.6)), Some(c.muted.mix(c.surface, 0.35)));
            add("hover", Some(self.hover()), Some(c.muted));
            add("focus", Some(c.selected), Some(c.focus));
            add("minimized", None, Some(c.line));
            add("attention", Some(c.surface.mix(c.warning, 0.25)), Some(c.warning));
            add("progress", Some(c.surface.mix(c.ok, 0.3)), None);
        }
        s.finish()
    }

    fn pager(&self) -> String {
        let c = self.c;
        let mut s = self.svg();
        s.frame("normal", &self.boxed(c.base, c.line, self.small / 2.0, [1.0; 4]));
        s.frame("hover", &self.boxed(self.hover(), c.focus, self.small / 2.0, [1.0; 4]));
        s.frame("active", &self.boxed(c.selected, c.focus, self.small / 2.0, [1.0; 4]));
        s.finish()
    }

    /// A bar with shaped ends that only ever stretches sideways.
    fn bar(&self, s: &mut Svg, prefix: &str, height: f64, size: f64, fill: Color, line: Color) {
        let (w, b) = ((height / 2.0).ceil(), self.border);
        for (part, flip) in [("left", false), ("right", true)] {
            let (x, y) = s.part(&format!("{prefix}-{part}"), w, height);
            let outer = s.end_path(x, y, w, height, size, flip);
            let inner = s.end_path(if flip { x } else { x + b }, y + b, w - b, height - 2.0 * b, size - b * 0.59, flip);
            s.draw(&format!("<path fill=\"{line}\" d=\"{outer}\"/><path fill=\"{fill}\" d=\"{inner}\"/>"));
        }
        let (x, y) = s.part(&format!("{prefix}-center"), 16.0, height);
        s.draw(&(Svg::rect(x, y, 16.0, height, line.into()) + &Svg::rect(x, y + b, 16.0, height - 2.0 * b, fill.into())));
    }

    /// The part you drag, or a mark: a small filled shape with an outline.
    fn knob(&self, s: &mut Svg, id: &str, side: f64, fill: Color, line: Color) {
        let size = if self.corner == Corner::Round { side } else { self.small.max(3.0) };
        let b = self.border.max(1.0);
        let (x, y) = s.part(id, side, side);
        s.draw(&(s.shape(x, y, side, side, size, line.into())
            + &s.shape(x + b, y + b, side - 2.0 * b, side - 2.0 * b, size - b * 0.59, fill.into())));
    }

    fn knob_ring(&self, s: &mut Svg, id: &str, side: f64) {
        let size = if self.corner == Corner::Round { side } else { self.small.max(3.0) };
        let (x, y) = s.part(id, side, side);
        let outer = s.shape_path(x, y, side, side, size);
        let inner = s.shape_path(x + 1.5, y + 1.5, side - 3.0, side - 3.0, size - 0.9);
        s.draw(&format!("<path fill=\"{}\" fill-rule=\"evenodd\" d=\"{outer}{inner}\"/>", self.c.focus));
    }

    fn switch(&self) -> String {
        let c = self.c;
        let mut s = self.svg();
        let end = if self.corner == Corner::Round { 9.0 } else { self.small };
        s.hint("hint-bar-size", 36.0, 18.0);
        self.bar(&mut s, "inactive", 18.0, end, c.base, c.line);
        self.bar(&mut s, "active", 18.0, end, c.accent, c.accent);
        self.knob(&mut s, "handle", 18.0, c.muted, c.base);
        self.knob(&mut s, "handle-hover", 18.0, c.text, c.focus);
        self.knob(&mut s, "handle-pressed", 18.0, c.text, c.focus);
        self.knob_ring(&mut s, "handle-focus", 18.0);
        s.hint("handle-shadow", 18.0, 18.0);
        s.finish()
    }

    fn slider(&self) -> String {
        let c = self.c;
        let mut s = self.svg();
        s.hint("hint-handle-size", 18.0, 18.0);
        let thin = |fill: Color| Frame { fill: Some(fill.into()), size: if self.corner == Corner::Square { 0.0 } else { 2.0 }, ..Frame::default() };
        s.frame("groove", &thin(c.line));
        s.frame("groove-highlight", &thin(c.accent.mix(c.focus, 0.4)));
        for way in ["horizontal", "vertical"] {
            self.knob(&mut s, &format!("{way}-slider-handle"), 18.0, c.raised, c.focus);
            self.knob(&mut s, &format!("{way}-slider-hover"), 18.0, self.hover(), c.text);
            self.knob_ring(&mut s, &format!("{way}-slider-focus"), 18.0);
            s.hint(&format!("{way}-slider-shadow"), 18.0, 18.0);
        }
        s.finish()
    }

    fn scrollbar(&self) -> String {
        let c = self.c;
        let mut s = self.svg();
        s.hint("hint-scrollbar-size", 8.0, 8.0);
        let bar = |fill: Color| Frame { fill: Some(fill.into()), size: if self.corner == Corner::Square { 0.0 } else { 3.0 }, ..Frame::default() };
        s.frame("slider", &bar(c.line));
        s.frame("mouseover-slider", &bar(c.focus));
        s.frame("background-vertical", &bar(c.surface));
        s.frame("background-horizontal", &bar(c.surface));
        s.finish()
    }

    /// Marks for tick boxes and single choices. Single choices are round, or an octagon in cut and square rices.
    fn check(&self) -> (String, String) {
        let c = self.c;
        let round = self.corner == Corner::Round;
        let l = Look { small: if round { 9.0 } else { 6.0 }, corner: if round { Corner::Round } else { Corner::Cut }, ..*self };
        let mut radio = l.svg();
        radio.hint("hint-size", 18.0, 18.0);
        l.knob(&mut radio, "normal", 18.0, c.base, c.line);
        l.knob(&mut radio, "checked", 18.0, c.selected, c.focus);
        l.knob_ring(&mut radio, "hover", 18.0);
        l.knob_ring(&mut radio, "focus", 18.0);
        radio.hint("shadow", 18.0, 18.0);
        let dot = Look { small: 2.5, ..l };
        dot.knob(&mut radio, "symbol", 8.0, c.focus, c.focus);
        let mut marks = l.svg();
        let (x, y) = marks.part("checkbox", 18.0, 18.0);
        marks.draw(&format!("<path fill=\"{}\" d=\"M{} {}l1.8-1.8 2.7 2.7 6-6 1.8 1.8-7.8 7.8z\"/>", c.focus, x + 3.0, y + 9.0));
        dot.knob(&mut marks, "radiobutton", 8.0, c.focus, c.focus);
        (radio.finish(), marks.finish())
    }

    fn meter(&self) -> String {
        let c = self.c;
        let mut s = self.svg();
        s.hint("hint-bar-size", 6.0, 6.0);
        let bar = |fill: Color| Frame { fill: Some(fill.into()), size: if self.corner == Corner::Square { 0.0 } else { 3.0 }, ..Frame::default() };
        s.frame("bar-inactive", &bar(c.line));
        s.frame("bar-active", &bar(c.accent.mix(c.focus, 0.4)));
        s.finish()
    }
}

/// `name` is the folder name of the style, `version` changes with every change to the rice, because KDE caches the pictures.
pub fn write(rice: &Rice, name: &str, version: &str, out: &mut Out) -> Result<()> {
    let m = &rice.m;
    let size = if m.shape.corner == Corner::Square { 0.0 } else { f64::from(m.shape.size) };
    let l = Look { c: &m.colors, corner: m.shape.corner, size, small: (size / 2.0).round(), border: f64::from(m.shape.border) };
    let dir = format!("plasma/desktoptheme/{name}");
    let mut put = |file: &str, text: String| out.put(&format!("{dir}/{file}.svg"), text.as_bytes());

    let (dialog, card, tip, panel) = (l.popup(6.0, 24.0), l.popup(12.0, 14.0), l.popup(6.0, 12.0), l.panel());
    // Plasma asks for see-through, solid and blurred variants. A cut gem is solid, so they are all the same.
    for variant in ["", "solid/", "opaque/", "translucent/"] {
        put(&format!("{variant}dialogs/background"), dialog.clone())?;
        put(&format!("{variant}widgets/background"), card.clone())?;
        put(&format!("{variant}widgets/tooltip"), tip.clone())?;
        put(&format!("{variant}widgets/panel-background"), panel.clone())?;
    }
    put("widgets/translucentbackground", card)?;
    put("widgets/button", l.button())?;
    put("widgets/lineedit", l.line_edit())?;
    put("widgets/viewitem", l.item(&["normal", "hover", "selected", "selected+hover"], [4.0; 4]))?;
    put("widgets/listitem", l.item(&["normal", "hover", "pressed", "section"], [6.0; 4]))?;
    put("widgets/frame", l.plain_frames())?;
    put("widgets/plasmoidheading", l.heading())?;
    put("widgets/tabbar", l.tabs())?;
    put("widgets/tasks", l.tasks())?;
    put("widgets/pager", l.pager())?;
    put("widgets/switch", l.switch())?;
    put("widgets/slider", l.slider())?;
    put("widgets/scrollbar", l.scrollbar())?;
    let (radio, marks) = l.check();
    put("widgets/radiobutton", radio)?;
    put("widgets/checkmarks", marks)?;
    put("widgets/bar_meter_horizontal", l.meter())?;
    put("widgets/bar_meter_vertical", l.meter())?;

    let c = &m.colors;
    // Values for our own QML, as sizes of invisible parts. Plasma gives QML no other way to read a style, and this
    // one follows a change of rice at once. Rice.qml reads it.
    let mut v = Svg::new(m.shape.corner);
    v.hint(match m.shape.corner { Corner::Cut => "corner-cut", Corner::Round => "corner-round", Corner::Square => "corner-square" }, 1.0, 1.0);
    for (name, n) in [("size", l.size), ("sizeSmall", l.small), ("border", l.border)] { v.hint(name, n + 1.0, 1.0); }
    for (name, Color([r, g, b])) in [("base", c.base), ("surface", c.surface), ("raised", c.raised), ("line", c.line), ("text", c.text), ("muted", c.muted),
        ("accent", c.accent), ("accentText", c.accent_text), ("focus", c.focus), ("selected", c.selected), ("danger", c.danger), ("warning", c.warning), ("ok", c.ok)]
    {
        v.hint(&format!("{name}-rg"), f64::from(r) + 1.0, f64::from(g) + 1.0);
        v.hint(&format!("{name}-b"), f64::from(b) + 1.0, 1.0);
    }
    out.put(&format!("{dir}/saphirre/rice.svg"), v.finish().as_bytes())?;
    out.put(&format!("{dir}/plasmarc"), b"[AdaptiveTransparency]\nenabled=false\n\n[ContrastEffect]\nenabled=false\n\n[BlurBehindEffect]\nenabled=false\n")?;
    out.json(&format!("{dir}/metadata.json"), &json!({
        "KPlugin": {
            "Id": name, "Name": m.name, "Description": m.description, "License": m.license, "Version": version,
            "Authors": [{ "Name": m.author }], "Category": "Plasma Theme", "EnabledByDefault": true,
        },
        "X-Plasma-API": "5.0",
    }))
}
