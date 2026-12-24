//! Window frames, as an Aurorae theme.
use crate::color::Color;
use crate::model::{Align, Button, Corner, Rice};
use crate::out::Out;
use crate::svg::{Frame, Svg, TOP};
use anyhow::Result;

const REACH: f64 = 28.0;

/// The letters KWin uses for the buttons.
pub fn letters(buttons: &[Button]) -> String {
    buttons.iter().map(|b| match b {
        Button::Menu => 'M', Button::Pin => 'S', Button::Above => 'F', Button::Below => 'B', Button::Shade => 'L',
        Button::Help => 'H', Button::Minimize => 'I', Button::Maximize => 'A', Button::Close => 'X',
    }).collect()
}

/// Line drawings in a 10 by 10 box.
const GLYPHS: &[(&str, &str)] = &[
    ("close", "M0.5 0.5L9.5 9.5M9.5 0.5L0.5 9.5"),
    ("maximize", "M1 1H9V9H1z"),
    ("restore", "M1 3.5H6.5V9H1zM3.5 3.5V1H9V6.5H6.5"),
    ("minimize", "M0.5 5H9.5"),
    ("alldesktops", "M5 1L9 5L5 9L1 5z"),
    ("keepabove", "M1 1H9M1.5 7.5L5 4L8.5 7.5"),
    ("keepbelow", "M1 9H9M1.5 2.5L5 6L8.5 2.5"),
    ("shade", "M1 1H9M1 5H9"),
    ("help", "M2.5 3V1H7.5V4.5L5 5.5V7M5 8.6V9.6"),
    ("appmenu", "M0.5 1.5H9.5M0.5 5H9.5M0.5 8.5H9.5"),
];

pub fn write(rice: &Rice, name: &str, out: &mut Out) -> Result<()> {
    let (m, c) = (&rice.m, &rice.m.colors);
    let size = if m.shape.corner == Corner::Square { 0.0 } else { f64::from(m.shape.size) };
    let (border, height) = (f64::from(m.shape.border), f64::from(m.window.title_height));
    let dir = format!("aurorae/themes/{name}");

    let mut s = Svg::new(m.shape.corner);
    s.hint("hint-stretch-borders", 1.0, 1.0);
    for (state, fill, line, dark) in [("decoration", c.raised, c.line, 0.6), ("decoration-inactive", c.surface, c.line.mix(c.surface, 0.4), 0.35)] {
        s.frame(state, &Frame {
            fill: Some(fill.into()), line: Some(line.into()), width: border, size, corners: TOP, shadow: Some((REACH, dark)), ..Frame::default()
        });
    }
    for (state, fill) in [("decoration-maximized", c.raised), ("decoration-maximized-inactive", c.surface)] {
        let (x, y) = s.part(&format!("{state}-center"), 16.0, 16.0);
        s.draw(&Svg::rect(x, y, 16.0, 16.0, fill.into()));
    }
    out.put(&format!("{dir}/decoration.svg"), s.finish().as_bytes())?;

    let side = (height - 8.0).max(16.0);
    for (glyph, path) in GLYPHS {
        let close = *glyph == "close";
        let mut s = Svg::new(m.shape.corner);
        let quiet = c.muted.mix(c.surface, 0.25);
        // (state, tile, drawing)
        let states: [(&str, Option<Color>, Color); 7] = [
            ("active", None, c.text), ("inactive", None, quiet), ("deactivated", None, c.line),
            ("hover", Some(if close { c.danger } else { c.raised.mix(c.text, 0.12) }), if close { c.surface } else { c.text }),
            ("hover-inactive", Some(if close { c.danger } else { c.raised.mix(c.text, 0.12) }), if close { c.surface } else { c.text }),
            ("pressed", Some(if close { c.danger.mix(c.surface, 0.25) } else { c.selected }), if close { c.surface } else { c.focus }),
            ("pressed-inactive", Some(c.selected), c.focus),
        ];
        for (state, tile, ink) in states {
            let (x, y) = s.part(&format!("{state}-center"), side, side);
            if let Some(t) = tile { s.draw(&s.shape(x, y, side, side, (size / 2.0).round(), t.into())); }
            let (gx, gy) = (x + (side - 10.0) / 2.0, y + (side - 10.0) / 2.0);
            s.draw(&format!("<path transform=\"translate({gx} {gy})\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.3\" d=\"{path}\"/>"));
        }
        out.put(&format!("{dir}/{glyph}.svg"), s.finish().as_bytes())?;
    }

    let align = match m.window.title_align { Align::Left => "Left", Align::Center => "Center", Align::Right => "Right" };
    let edge = 4.0 + border;
    out.put(&format!("{dir}/{name}rc"), format!("[General]\nActiveTextColor={}\nInactiveTextColor={}\nTitleAlignment={align}\n\
        TitleVerticalAlignment=Center\nAnimation={}\nDecorationPosition=0\n\n[Layout]\n\
        BorderLeft={border}\nBorderRight={border}\nBorderBottom={border}\nTitleEdgeTop=0\nTitleEdgeBottom=0\nTitleEdgeLeft={edge}\nTitleEdgeRight={edge}\n\
        TitleEdgeTopMaximized=0\nTitleEdgeBottomMaximized=0\nTitleEdgeLeftMaximized=4\nTitleEdgeRightMaximized=4\n\
        TitleBorderLeft=8\nTitleBorderRight=8\nTitleHeight={height}\n\
        ButtonWidth={side}\nButtonHeight={side}\nButtonSpacing=2\nButtonMarginTop={}\nButtonMarginTopMaximized={}\nExplicitButtonSpacer=8\n\
        PaddingTop={REACH}\nPaddingRight={REACH}\nPaddingBottom={REACH}\nPaddingLeft={REACH}\n",
        c.text.kde(), c.muted.kde(), if m.motion.speed == 0.0 { 0.0 } else { (100.0 / m.motion.speed).round() }, (height - side) / 2.0, (height - side) / 2.0).as_bytes())?;
    out.put(&format!("{dir}/metadata.desktop"), format!("[Desktop Entry]\nName={}\nComment={}\nX-KDE-PluginInfo-Name={name}\n", m.name, m.description).as_bytes())
}
