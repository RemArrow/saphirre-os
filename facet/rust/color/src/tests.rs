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
        // A rounding error below black is still black.
        close(curve.encode(-1e-9), curve.encode(0.0), 1e-6);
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

mod hardware {
    use crate::hardware::{Block, Kind::*, assign};
    use crate::pipeline::{Bounds, Operation, Space, Step};
    use crate::{Kind as Curve, TransferFunction};

    const ALL: u32 = 63;
    const FULL: Bounds = Bounds { min: 0.0, max: 1.0 };

    fn block(kind: crate::hardware::Kind, size: u32, many: bool) -> Block { Block { kind, size, can_skip: true, many } }

    /// Steps that lead from the bounds of one to those of the next.
    fn steps(ops: &[(Operation, Bounds, Space)]) -> Vec<Step> {
        let (mut input, mut input_space) = (FULL, Space::Encoded);
        ops.iter().map(|&(op, output, output_space)| {
            let step = Step { input, input_space, op, output, output_space };
            (input, input_space) = (output, output_space);
            step
        }).collect()
    }

    /// Which step each block does. None for what only makes colors fit.
    fn plan(blocks: &[Block], steps: &[Step]) -> Option<Vec<(usize, Option<usize>)>> {
        assign(blocks, steps).map(|tasks| tasks.iter().map(|task| (task.block, task.step)).collect())
    }

    fn curve(kind: Curve, max: f64) -> TransferFunction { TransferFunction { kind, min: 0.0, max } }

    fn saturation() -> Operation {
        let mut m = [0.0; 16];
        (m[0], m[5], m[10], m[15]) = (0.9, 0.8, 0.7, 1.0);
        (m[4], m[1], m[2]) = (0.1, 0.2, 0.3);
        Operation::Matrix(m)
    }

    #[test]
    fn every_step_gets_the_best_block() {
        let film = steps(&[
            (Operation::Decode(curve(Curve::Srgb, 1.0)), FULL, Space::Linear),
            (saturation(), FULL, Space::Linear),
            (Operation::Encode(curve(Curve::Gamma22, 1.0)), FULL, Space::Encoded),
        ]);
        let (table, matrix) = (block(Table, 4096, true), block(Matrix, 0, true));
        assert_eq!(plan(&[table, matrix, table], &film), Some(vec![(0, Some(0)), (1, Some(1)), (2, Some(2))]));
        // A curve that the hardware knows is better than a table.
        assert_eq!(plan(&[table, block(Curve, ALL, false), matrix, table], &film), Some(vec![(1, Some(0)), (2, Some(1)), (3, Some(2))]));
        assert_eq!(plan(&[table, block(Curve, 0, false), matrix, table], &film), Some(vec![(0, Some(0)), (2, Some(1)), (3, Some(2))]));
        // One big table can do it all.
        assert_eq!(plan(&[block(Cube, 0, true)], &film), Some(vec![(0, Some(0)), (0, Some(1)), (0, Some(2))]));
        // In the wrong order, or with something in between that can't be left out, it's no use.
        assert_eq!(plan(&[table, table, matrix], &film), None);
        assert_eq!(plan(&[table, Block { can_skip: false, ..block(Unknown, 0, false) }, matrix, table], &film), None);
        assert_eq!(plan(&[block(Table, 64, true), matrix, table], &film), None, "too few entries");
    }

    #[test]
    fn neighbors_make_colors_fit() {
        // Light goes up to 200, but a table gives at most 1. The matrix makes up for it.
        let light = steps(&[
            (Operation::Decode(curve(Curve::Srgb, 200.0)), Bounds { min: 0.0, max: 200.0 }, Space::Linear),
            (saturation(), Bounds { min: 0.0, max: 200.0 }, Space::Linear),
        ]);
        let tasks = assign(&[block(Table, 1024, true), block(Matrix, 0, true)], &light).unwrap();
        assert_eq!(tasks.iter().map(|task| (task.block, task.step)).collect::<Vec<_>>(), [(0, Some(0)), (0, None), (1, None), (1, Some(1))]);
        assert!(matches!(tasks[1].op, Operation::Scale([factor, ..]) if factor == 1.0 / 200.0));
        assert!(matches!(tasks[2].op, Operation::Scale([200.0, ..])));
        // A curve in the hardware does one thing only. With nobody next to it that could help, this doesn't work.
        assert_eq!(plan(&[block(Curve, ALL, false)], &light[..1]), None);
        assert_eq!(plan(&[block(Curve, ALL, false), block(Matrix, 0, true)], &light[..1]), Some(vec![(0, Some(0)), (0, None), (1, None)]));
    }

    #[test]
    fn a_factor_leaves_the_rest_to_a_matrix() {
        let steps = steps(&[(saturation(), FULL, Space::Linear)]);
        let tasks = assign(&[block(Factor, 0, false), block(Matrix, 0, true)], &steps).unwrap();
        let Operation::Matrix(rest) = tasks[1].op else { panic!("{tasks:?}") };
        assert_eq!((tasks[0].block, tasks[0].step, tasks[1].block, tasks[1].step), (0, Some(0), 1, None));
        assert!((rest[0] - 0.9 / 0.7).abs() < 1e-6 && (rest[10] - 1.0).abs() < 1e-6 && rest[15] == 1.0);
    }
}

#[test]
fn what_programs_get_to_know() {
    let curve = |kind| TransferFunction { min: 0.5, max: 100.5, ..TransferFunction::new(kind) };
    assert_eq!(curve(Kind::Gamma22).parameters(), [0.5, 100.0]);
    // These two aren't a curve between black and white, so they have numbers of their own.
    let (scale, offset) = curve(Kind::Bt1886).bt1886();
    assert_eq!(curve(Kind::Bt1886).parameters(), [offset, scale]);
    assert_eq!(curve(Kind::Hlg).parameters(), [curve(Kind::Hlg).hlg_beta(), 100.5]);
}

#[test]
fn next_to_nothing_is_not_mapped() {
    let limits = [500.0, 100.05, 90.0].map(|brightest| crate::pipeline::limit(brightest, 100.0, true));
    assert_eq!(limits, [100.0, 100.05, 90.0]);
    assert_eq!(crate::pipeline::limit(500.0, 100.0, false), 500.0);
}
