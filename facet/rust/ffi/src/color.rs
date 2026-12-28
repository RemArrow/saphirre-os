//! Pointers from C++ have to be valid, that is all there is to be careful about here.
use crate::Out;
use facet_color::recipe::{Colors, Light, Outcome, Recipe};
use facet_color::{self as color, Colorimetry, Description, Intent, Kind, Matrix, Range, TransferFunction, Xy, XyY, Xyz, YuvCoefficients};

type Columns = [f32; 16];

/// The same as a QVector2D.
#[repr(C)]
struct Pair([f32; 2]);

#[unsafe(no_mangle)]
extern "C" fn facet_curve_default_min(kind: Kind) -> f64 { kind.default_min() }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_default_max(kind: Kind) -> f64 { kind.default_max() }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_default_reference(kind: Kind) -> f64 { kind.default_reference() }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_same(a: &TransferFunction, b: &TransferFunction) -> bool { a == b }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_has_linear_min(curve: &TransferFunction) -> bool { curve.has_linear_min() }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_decode(curve: &TransferFunction, encoded: f64) -> f64 { curve.decode(encoded) }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_encode(curve: &TransferFunction, nits: f64) -> f64 { curve.encode(nits) }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_decode_color(curve: &TransferFunction, color: &mut [f32; 3]) { *color = curve.decode_color(color.map(f64::from)).map(|c| c as f32); }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_encode_color(curve: &TransferFunction, color: &mut [f32; 3]) { *color = curve.encode_color(color.map(f64::from)).map(|c| c as f32); }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_bt1886(curve: &TransferFunction, scale: &mut Out<f64>, offset: &mut Out<f64>) {
    let (a, b) = curve.bt1886();
    scale.write(a);
    offset.write(b);
}

#[unsafe(no_mangle)]
extern "C" fn facet_curve_hlg_beta(curve: &TransferFunction) -> f64 { curve.hlg_beta() }

#[unsafe(no_mangle)]
extern "C" fn facet_curve_parameters(curve: &TransferFunction) -> Pair { Pair(curve.parameters().map(|value| value as f32)) }

#[unsafe(no_mangle)]
extern "C" fn facet_tone_limit(brightest: f64, target: f64, may_map: bool) -> f64 { color::pipeline::limit(brightest, target, may_map) }

#[unsafe(no_mangle)]
extern "C" fn facet_xyy_to_xyz(color: XyY) -> Xyz { color.to_xyz() }

#[unsafe(no_mangle)]
extern "C" fn facet_xyz_to_xyy(color: Xyz) -> XyY { color.to_xy_y() }

#[unsafe(no_mangle)]
extern "C" fn facet_chromatic_adaptation(from: Xyz, to: Xyz, out: &mut Out<Columns>) { write(color::chromatic_adaptation(from, to), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_is_valid(red: Xy, green: Xy, blue: Xy, white: Xy) -> bool { color::is_valid(red, green, blue, white) }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_is_real(red: Xy, green: Xy, blue: Xy, white: Xy) -> bool { color::is_real(red, green, blue, white) }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_from_chromaticities(red: Xy, green: Xy, blue: Xy, white: Xy) -> Colorimetry {
    Colorimetry::from_chromaticities(red, green, blue, white)
}

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_adapted_to(colorimetry: &Colorimetry, white: XyY) -> Colorimetry { colorimetry.adapted_to(white) }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_with_white(colorimetry: &Colorimetry, white: XyY) -> Colorimetry { colorimetry.with_white(white) }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_towards(colorimetry: &Colorimetry, other: &Colorimetry, factor: f64) -> Colorimetry { colorimetry.towards(other, factor) }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_to_xyz(colorimetry: &Colorimetry, out: &mut Out<Columns>) { write(colorimetry.to_xyz(), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_from_xyz(colorimetry: &Colorimetry, out: &mut Out<Columns>) { write(colorimetry.from_xyz(), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_to_lms(colorimetry: &Colorimetry, out: &mut Out<Columns>) { write(colorimetry.to_lms(), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_from_lms(colorimetry: &Colorimetry, out: &mut Out<Columns>) { write(colorimetry.from_lms(), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_relative_to(from: &Colorimetry, to: &Colorimetry, out: &mut Out<Columns>) { write(from.relative_to(to), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_colorimetry_absolute_to(from: &Colorimetry, to: &Colorimetry, out: &mut Out<Columns>) { write(from.absolute_to(to), out); }

#[unsafe(no_mangle)]
extern "C" fn facet_color_conversion(from: &Description, to: &Description, intent: Intent, out: &mut Out<Columns>) {
    out.write(color::conversion(from, to, intent).to_columns());
}

#[unsafe(no_mangle)]
extern "C" fn facet_yuv_to_rgb(coefficients: YuvCoefficients, range: Range, out: &mut Out<Columns>) { out.write(color::yuv_to_rgb(coefficients, range).to_columns()); }

fn write(matrix: Matrix, out: &mut Out<Columns>) { out.write(color::Affine::from(matrix).to_columns()); }

#[unsafe(no_mangle)]
extern "C" fn facet_night_light(temperature: i32, factors: &mut [f32; 3]) { *factors = color::night_light(temperature).map(|c| c as f32); }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_new() -> Box<Recipe> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_free(_: Option<Box<Recipe>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_curve(recipe: &mut Recipe, curve: Kind) -> bool { recipe.set_curve(curve) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_colors(recipe: &mut Recipe, colors: &Colorimetry) -> bool { recipe.set_colors(*colors) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_corners(recipe: &mut Recipe, places: &[i32; 8]) -> bool { recipe.set_corners(places) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_light(recipe: &mut Recipe, min: u32, max: u32, reference: u32) -> Light { recipe.set_light(min, max, reference) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_screen_corners(recipe: &mut Recipe, places: &[i32; 8]) -> bool { recipe.set_screen_corners(places) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_screen_light(recipe: &mut Recipe, min: u32, max: u32) -> Light { recipe.set_screen_light(min, max) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_brightest(recipe: &mut Recipe, nits: u32) -> bool { recipe.set_brightest(nits) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_average(recipe: &mut Recipe, nits: u32) -> bool { recipe.set_average(nits) }

#[unsafe(no_mangle)]
extern "C" fn facet_recipe_finish(recipe: &Recipe, colors: &mut Out<Colors>) -> Outcome {
    match recipe.finish() {
        Ok(found) => {
            colors.write(found);
            Outcome::Ready
        }
        Err(why) => why,
    }
}
