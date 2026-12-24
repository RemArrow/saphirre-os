use super::*;

const KINDS: [Kind; 6] = [Kind::Srgb, Kind::Linear, Kind::PerceptualQuantizer, Kind::Gamma22, Kind::Bt1886, Kind::Hlg];

fn close(a: f64, b: f64, tolerance: f64) { assert!((a - b).abs() <= tolerance, "{a} is not {b}") }

#[test]
fn curves_go_there_and_back() {
    for kind in KINDS {
        let curve = TransferFunction::new(kind);
        for step in 0..=100 {
            let encoded = f64::from(step) / 100.0;
            let nits = curve.decode(encoded);
            assert!(nits >= curve.min - 1e-6 && nits <= curve.max * 1.001, "{kind:?} makes {encoded} {nits} nits");
            close(curve.encode(nits), encoded, 2e-3);
        }
        close(curve.decode(1.0), curve.max, curve.max * 1e-3);
        close(curve.decode(0.0), curve.min, 1e-4);
    }
}

#[test]
fn known_brightness() {
    // From the tables in ITU-R BT.2408: HDR reference white.
    let pq = TransferFunction { min: 0.0, ..TransferFunction::new(Kind::PerceptualQuantizer) };
    close(pq.decode(0.58), 203.0, 1.5);
    let hlg = TransferFunction { min: 0.0, ..TransferFunction::new(Kind::Hlg) };
    close(hlg.decode(0.75), 203.0, 1.0);
    let srgb = TransferFunction { kind: Kind::Srgb, min: 0.0, max: 1.0 };
    close(srgb.decode(0.5), 0.21404, 1e-5);
}

#[test]
fn known_color_spaces() {
    // The matrix from the sRGB standard.
    let expected = [[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]];
    let actual = Colorimetry::bt709().to_xyz().0;
    for (row, expected) in actual.iter().zip(expected) {
        for (a, b) in row.iter().zip(expected) {
            close(*a, b, 1e-4);
        }
    }
}

#[test]
fn converting_keeps_black_and_white() {
    let describe = |container, kind, reference| {
        let transfer_function = TransferFunction::new(kind);
        Description { container, sdr: Colorimetry::bt709(), transfer_function, reference_luminance: reference, min_luminance: transfer_function.min }
    };
    let wide = Colorimetry::from_chromaticities(Xy { x: 0.708, y: 0.292 }, Xy { x: 0.170, y: 0.797 }, Xy { x: 0.131, y: 0.046 }, Xy { x: 0.31, y: 0.33 });
    let (from, to) = (describe(Colorimetry::bt709(), Kind::Srgb, 80.0), describe(wide, Kind::PerceptualQuantizer, 203.0));
    for intent in [Intent::Perceptual, Intent::RelativeColorimetricWithBlackPoint] {
        let convert = conversion(&from, &to, intent);
        for (input, output) in [(0.2, 0.005), (80.0, 203.0)] {
            convert.apply([input; 3]).iter().for_each(|c| close(*c, output, 1e-9));
        }
    }
    conversion(&from, &to, Intent::RelativeColorimetric).apply([80.0; 3]).iter().for_each(|c| close(*c, 203.0, 1e-9));
    // Without adaptation, a different white stays different.
    let absolute = conversion(&from, &to, Intent::AbsoluteColorimetricNoAdaptation).apply([80.0; 3]);
    assert!((absolute[0] - absolute[2]).abs() > 1.0);
}

#[test]
fn video_black_and_white() {
    for coefficients in [YuvCoefficients::Bt601, YuvCoefficients::Bt709, YuvCoefficients::Bt2020] {
        for (range, black, white) in [(Range::Full, 0.0, 1.0), (Range::Limited, 16.0 / 255.0, 235.0 / 255.0)] {
            let convert = yuv_to_rgb(coefficients, range);
            convert.apply([black, 0.5, 0.5]).iter().for_each(|c| close(*c, 0.0, 1e-12));
            convert.apply([white, 0.5, 0.5]).iter().for_each(|c| close(*c, 1.0, 1e-12));
        }
    }
}

#[test]
fn unusable_color_spaces() {
    let (red, green, blue, white) = (Xy { x: 0.64, y: 0.33 }, Xy { x: 0.30, y: 0.60 }, Xy { x: 0.15, y: 0.06 }, Xy { x: 0.3127, y: 0.3290 });
    assert!(is_real(red, green, blue, white));
    assert!(!is_valid(red, green, blue, Xy { x: 0.8, y: 0.8 }));
    assert!(!is_valid(red, red, blue, white));
    assert!(!is_real(Xy { x: 1.2, y: 0.33 }, green, blue, white));
    assert!(!is_real(Xy { x: f64::NAN, y: 0.33 }, green, blue, white));
}

#[test]
fn night_light_gets_warmer_step_by_step() {
    assert_eq!(night_light(6500), [1.0; 3]);
    let mut last = night_light(1000);
    assert_eq!((last[0], last[2]), (1.0, 0.0));
    for temperature in (1050..=6500).step_by(50) {
        let light = night_light(temperature);
        assert!(light.iter().zip(last).all(|(new, old)| *new >= old), "{temperature} K");
        last = light;
    }
    assert_eq!(night_light(-5), night_light(1000));
}

mod pipeline {
    use crate::pipeline::*;
    use crate::{Kind, TransferFunction};

    const FULL: Bounds = Bounds { min: 0.0, max: 1.0 };
    fn empty() -> Pipeline { Pipeline::new(FULL, Space::Encoded) }
    fn scaling(factor: f32) -> Columns { std::array::from_fn(|i| if i == 15 { 1.0 } else if i % 5 == 0 { factor } else { 0.0 }) }

    #[test]
    fn a_curve_and_its_opposite_leave_nothing() {
        let curve = TransferFunction::new(Kind::Gamma22);
        let mut p = empty();
        p.add(Operation::Decode(curve), FULL, Space::Linear);
        p.add(Operation::Encode(curve), FULL, Space::Encoded);
        assert!(p.steps.is_empty());
    }

    #[test]
    fn scaling_there_and_back_leaves_nothing() {
        let mut p = empty();
        p.add(Operation::Matrix(scaling(2.0)), FULL, Space::Linear);
        p.add(Operation::Scale([0.5; 3]), FULL, Space::Linear);
        assert!(p.steps.is_empty());
    }

    #[test]
    fn brightness_goes_into_the_curve_before_it() {
        let mut p = empty();
        p.add(Operation::Decode(TransferFunction { kind: Kind::Gamma22, min: 0.0, max: 100.0 }), FULL, Space::Linear);
        p.add(Operation::Scale([2.0; 3]), FULL, Space::Linear);
        assert_eq!(p.steps.len(), 1);
        assert!(matches!(p.steps[0].op, Operation::Decode(curve) if curve.max == 200.0));
    }

    #[test]
    fn a_table_of_the_caller_stays_where_it_is() {
        let mut p = empty();
        p.add(Operation::External, FULL, Space::Linear);
        p.add(Operation::Clamp(Bounds { min: 0.2, max: 0.8 }), FULL, Space::Linear);
        assert!(matches!(p.steps[0].op, Operation::External));
        assert_eq!(p.steps[0].output, Bounds { min: 0.2, max: 0.8 });
    }

    #[test]
    fn the_brightest_white_becomes_the_brightest_the_screen_has() {
        let pq = TransferFunction::new(Kind::PerceptualQuantizer);
        let tone = Tone::new(200.0, 1000.0, 400.0);
        assert!((pq.decode(tone.map(pq.encode(1000.0))) - 400.0).abs() < 1e-6);
        assert!(pq.decode(tone.map(pq.encode(20.0))) < 21.0);
    }
}
