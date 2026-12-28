// SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a program says about the colors of its pictures, one request after the other, and what they are in the end.
use crate::{Colorimetry, Kind, TransferFunction, Xy, Xyz, is_valid};

/// Nothing is as bright as that. Some programs say 10 million nits.
const NONSENSE: f64 = 10_000.0;
/// Programs count what is dark in ten-thousandths of a nit, and where a color is in millionths.
const DARK: f64 = 1.0 / 10_000.0;
const PLACE: f64 = 1.0 / 1_000_000.0;

/// How bright something is from its darkest to its brightest point.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    Fine,
    AlreadySet,
    /// The brightest is no brighter than the darkest.
    None,
    /// The white of normal windows is no brighter than the darkest.
    NoWhite,
}

#[derive(Default)]
pub struct Recipe {
    curve: Option<Kind>,
    colors: Option<Colorimetry>,
    /// The darkest, the brightest and the white of normal windows
    light: Option<[f64; 3]>,
    /// What it was made with: the colors, the darkest and the brightest of that screen
    screen: Option<Colorimetry>,
    screen_min: Option<f64>,
    screen_max: Option<f64>,
    /// The brightest single point, and the brightest picture on average
    brightest: Option<f64>,
    average: Option<f64>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub colors: Colorimetry,
    pub screen: Colorimetry,
    pub curve: TransferFunction,
    pub reference: f64,
    pub min: f64,
    pub max: f64,
    /// Only if `has_average`
    pub average: f64,
    pub has_average: bool,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Ready,
    /// The colors or the curve were never said.
    Incomplete,
    /// Nothing can be shown with these colors.
    Useless,
}

fn set<T>(place: &mut Option<T>, value: T) -> bool {
    let free = place.is_none();
    if free {
        *place = Some(value);
    }
    free
}

/// Red, green, blue and white, each with x and y
fn corners(places: &[i32; 8]) -> [Xy; 4] { std::array::from_fn(|i| Xy { x: f64::from(places[2 * i]) * PLACE, y: f64::from(places[2 * i + 1]) * PLACE }) }

fn place(color: Xyz) -> Xy {
    let color = color.to_xy_y();
    Xy { x: color.x, y: color.y }
}

/// Those that can only be said once return whether it was the first time.
impl Recipe {
    pub fn set_curve(&mut self, curve: Kind) -> bool { set(&mut self.curve, curve) }
    pub fn set_colors(&mut self, colors: Colorimetry) -> bool { set(&mut self.colors, colors) }
    pub fn set_corners(&mut self, places: &[i32; 8]) -> bool {
        let [red, green, blue, white] = corners(places);
        self.set_colors(Colorimetry::from_chromaticities(red, green, blue, white))
    }

    /// KWin's original also takes a range without any light in it, although the protocol forbids it. How bright something is within
    /// that range is no number then, and what the screen is told about its brightness is undefined.
    pub fn set_light(&mut self, min: u32, max: u32, reference: u32) -> Light {
        let (min, max, reference) = (f64::from(min) * DARK, f64::from(max), f64::from(reference));
        if max <= min {
            Light::None
        } else if reference <= min {
            Light::NoWhite
        } else {
            self.light = Some([min, max, reference]);
            Light::Fine
        }
    }

    /// Some programs only fill in zeros. There is no error for that, so such colors are ignored, and may be set again.
    pub fn set_screen_corners(&mut self, places: &[i32; 8]) -> bool {
        let [red, green, blue, white] = corners(places);
        self.screen.is_none() && (!is_valid(red, green, blue, white) || set(&mut self.screen, Colorimetry::from_chromaticities(red, green, blue, white)))
    }

    pub fn set_screen_light(&mut self, min: u32, max: u32) -> Light {
        let (min, max) = (f64::from(min) * DARK, f64::from(max));
        if self.screen_min.is_some() {
            return Light::AlreadySet;
        }
        if min >= max {
            return Light::None;
        }
        (self.screen_min, self.screen_max) = (Some(min), Some(max));
        Light::Fine
    }

    /// 0 means that it isn't known, for both of these.
    pub fn set_brightest(&mut self, nits: u32) -> bool { self.brightest.is_none() && (nits == 0 || set(&mut self.brightest, nits.into())) }
    pub fn set_average(&mut self, nits: u32) -> bool { self.average.is_none() && (nits == 0 || set(&mut self.average, nits.into())) }

    pub fn finish(&self) -> Result<Colors, Outcome> {
        let (Some(colors), Some(kind)) = (self.colors, self.curve) else { return Err(Outcome::Incomplete) };
        let mut curve = TransferFunction::new(kind);
        let mut reference = kind.default_reference();
        if let Some([min, max, white]) = self.light {
            // This curve always covers the same range.
            curve = TransferFunction { kind, min, max: if kind == Kind::PerceptualQuantizer { min + 10_000.0 } else { max } };
            reference = white;
        }
        if !is_valid(place(colors.red), place(colors.green), place(colors.blue), place(colors.white)) {
            return Err(Outcome::Useless);
        }
        let (mut min, mut max, mut average) = (self.screen_min, self.brightest.or(self.screen_max), self.average.or(self.screen_max));
        if [self.average, self.brightest, self.screen_max].into_iter().flatten().any(|nits| nits > NONSENSE) {
            // What is right for most games and videos
            (min, max, average) = (None, Some(1000.0), Some(600.0));
        }
        Ok(Colors {
            colors, screen: self.screen.unwrap_or(colors), curve, reference, min: min.unwrap_or(curve.min), max: max.unwrap_or(curve.max),
            average: average.unwrap_or(0.0), has_average: average.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REC709: [i32; 8] = [640_000, 330_000, 300_000, 600_000, 150_000, 60_000, 312_700, 329_000];

    fn plain(kind: Kind) -> Recipe {
        let mut recipe = Recipe::default();
        assert!(recipe.set_curve(kind) && recipe.set_corners(&REC709));
        recipe
    }

    #[test]
    fn needs_colors_and_a_curve() {
        let mut recipe = Recipe::default();
        assert_eq!(recipe.finish(), Err(Outcome::Incomplete));
        assert!(recipe.set_curve(Kind::Gamma22) && !recipe.set_curve(Kind::Gamma22));
        assert_eq!(recipe.finish(), Err(Outcome::Incomplete));
        assert!(recipe.set_colors(Colorimetry::bt709()) && !recipe.set_corners(&REC709));
        let colors = recipe.finish().unwrap();
        assert_eq!((colors.min, colors.max, colors.reference, colors.has_average), (0.2, 80.0, 80.0, false));
        assert_eq!(colors.screen, colors.colors);
    }

    #[test]
    fn colors_without_an_area() {
        let mut recipe = Recipe::default();
        assert!(recipe.set_curve(Kind::Srgb) && recipe.set_corners(&[0; 8]));
        assert_eq!(recipe.finish(), Err(Outcome::Useless));
    }

    #[test]
    fn light() {
        let mut recipe = plain(Kind::Srgb);
        assert_eq!([recipe.set_light(0, 0, 80), recipe.set_light(20_000, 2, 80), recipe.set_light(20_000, 3, 2), recipe.set_light(0, 1, 0)], [Light::None, Light::None, Light::NoWhite, Light::NoWhite]);
        assert_eq!(recipe.finish().unwrap().curve.max, 80.0);
        assert_eq!([recipe.set_light(10_000, 300, 200), recipe.set_light(10_000, 400, 200)], [Light::Fine; 2]);
        let colors = recipe.finish().unwrap();
        assert_eq!((colors.curve.min, colors.curve.max, colors.reference, colors.min, colors.max), (1.0, 400.0, 200.0, 1.0, 400.0));
        let mut recipe = plain(Kind::PerceptualQuantizer);
        assert_eq!(recipe.set_light(10_000, 300, 200), Light::Fine);
        assert_eq!(recipe.finish().unwrap().curve.max, 10_001.0);
    }

    #[test]
    fn the_screen_it_was_made_with() {
        let mut recipe = plain(Kind::PerceptualQuantizer);
        assert!(recipe.set_screen_corners(&[0; 8]) && recipe.set_screen_corners(&REC709) && !recipe.set_screen_corners(&[0; 8]));
        assert_eq!([recipe.set_screen_light(10_000, 1), recipe.set_screen_light(0, 0), recipe.set_screen_light(5, 600), recipe.set_screen_light(9, 1)], [Light::None, Light::None, Light::Fine, Light::AlreadySet]);
        let colors = recipe.finish().unwrap();
        assert_eq!((colors.min, colors.max, colors.average), (0.0005, 600.0, 600.0));
        assert!(recipe.set_brightest(0) && recipe.set_brightest(900) && !recipe.set_brightest(0));
        assert!(recipe.set_average(0) && recipe.set_average(300) && !recipe.set_average(5));
        let colors = recipe.finish().unwrap();
        assert_eq!((colors.min, colors.max, colors.average), (0.0005, 900.0, 300.0));
    }

    #[test]
    fn nonsense() {
        for case in 0..3 {
            let mut recipe = plain(Kind::PerceptualQuantizer);
            assert_eq!(recipe.set_screen_light(5, if case == 0 { 10_001 } else { 10_000 }), Light::Fine);
            assert!(recipe.set_brightest(if case == 1 { u32::MAX } else { 10_000 }) && recipe.set_average(if case == 2 { 10_000_000 } else { 10_000 }));
            let colors = recipe.finish().unwrap();
            assert_eq!((colors.min, colors.max, colors.average), (0.005, 1000.0, 600.0));
        }
    }
}
