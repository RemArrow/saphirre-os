// SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Build and simplify the sequence of operations between two color descriptions.
use crate::{Affine, Colorimetry, Description, Intent, Kind, Matrix, Range, TransferFunction, Xyz, YuvCoefficients, conversion};
use std::array::from_fn;

pub type Channels = [f32; 3];
pub type Columns = [f32; 16];
const EPS: f32 = crate::RESOLUTION as f32;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    Linear,
    Encoded,
    ICtCp,
    Other,
}

fn rgb(curve: TransferFunction) -> Space {
    if curve.kind == Kind::Linear { Space::Linear } else { Space::Encoded }
}

// Keep the first value on ties and unordered comparisons, including negative zero and NaN.
fn min<T: PartialOrd>(a: T, b: T) -> T { if b < a { b } else { a } }
fn max<T: PartialOrd>(a: T, b: T) -> T { if a < b { b } else { a } }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: f64,
    pub max: f64,
}

impl Bounds {
    pub fn map(self, f: impl Fn(f64) -> f64) -> Self { Self { min: f(self.min), max: f(self.max) } }

    fn clipped(self, limit: Self) -> Self { self.map(|v| min(max(v, limit.min), limit.max)) }

    pub fn clamp(self, color: Channels) -> Channels { color.map(|v| min(max(v, self.min as f32), self.max as f32)) }

    pub fn lut([r, g, b]: Channels, [x, y, z]: Channels) -> Self {
        Self { min: min(min(r, g), b) as f64, max: max(max(x, y), z) as f64 }
    }

    fn extremes(points: &[Channels; 5]) -> Self {
        let first = points[0][0];
        let mut bounds = Self { min: first.into(), max: first.into() };
        for &v in points.iter().flatten().skip(1) {
            bounds.min = min(bounds.min, v.into());
            bounds.max = max(bounds.max, v.into());
        }
        bounds
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub reference: f64,
    pub input: f64,
    pub output: f64,
    pub v: f64,
}

impl Tone {
    pub fn new(reference: f64, source: f64, destination: f64) -> Self {
        let input = source / reference;
        let output = destination / reference;
        // Choose v so the modified Reinhard curve maps input to output.
        let v = (output * (1.0 + input) - input) / (input * input);
        Self { reference, input, output, v }
    }

    pub fn map(self, encoded: f64) -> f64 {
        let pq = TransferFunction::new(Kind::PerceptualQuantizer);
        let x = max(pq.decode(encoded) / self.reference, 0.0);
        pq.encode(x * (1.0 + x * self.v) / (1.0 + x) * self.reference)
    }
}

/// The brightest light that a display gets when it can show `target` nits. If colours may not be mapped, it cuts them off
/// itself, and that is also better if there is next to nothing to map.
pub fn limit(brightest: f64, target: f64, may_map: bool) -> f64 { if may_map && brightest > target * 1.001 { target } else { brightest } }

// These matrices are column-major and must round after each multiply and add.
pub fn apply(m: &Columns, [r, g, b]: Channels) -> Channels {
    let row = |i: usize| r * m[i] + g * m[4 + i] + b * m[8 + i] + m[12 + i];
    let w = row(3);
    let result = from_fn(row);
    if w == 1.0 { result } else { result.map(|c| c / w) }
}

pub fn multiply(a: &Columns, b: &Columns) -> Columns {
    from_fn(|i| {
        let (r, c) = (i % 4, i / 4 * 4);
        a[r] * b[c] + a[4+r] * b[c+1] + a[8+r] * b[c+2] + a[12+r] * b[c+3]
    })
}

pub fn identity(m: &Columns) -> bool {
    !m.iter().enumerate().any(|(i, v)| (v - if i % 5 == 0 { 1.0 } else { 0.0 }).abs() > EPS)
}

/// First translation component of the inverse. Take just the two determinants needed.
fn inverse_offset(m: &Columns) -> Option<f64> {
    let m = m.map(f64::from);
    let minor = |a: usize, b: usize, c: usize| {
        m[a] * (m[b+1] * m[c+2] - m[c+1] * m[b+2])
        - m[b] * (m[a+1] * m[c+2] - m[c+1] * m[a+2])
        + m[c] * (m[a+1] * m[b+2] - m[b+1] * m[a+2])
    };
    let numerator = -minor(4,8,12);
    let det = m[3]*numerator + m[7]*minor(0,8,12) - m[11]*minor(0,4,12) + m[15]*minor(0,4,8);
    (det != 0.0).then(|| (numerator / det) as f32 as f64)
}

#[repr(C, u32)]
#[derive(Clone, Copy, Debug)]
pub enum Operation {
    Decode(TransferFunction),
    Encode(TransferFunction),
    Matrix(Columns),
    Scale(Channels),
    Tone(Tone),
    Clamp(Bounds),
    Yuv(YuvCoefficients, Range),
    // A lookup table owned by the caller. Clamping can still change its output range.
    External,
    // The same, but one table for all channels together. Only the hardware needs to know the difference.
    Cube,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub input: Bounds,
    pub output: Bounds,
    pub input_space: Space,
    pub output_space: Space,
    pub op: Operation,
}

pub struct Pipeline {
    pub input: Bounds,
    pub space: Space,
    pub steps: Vec<Step>,
}

impl Pipeline {
    pub fn new(input: Bounds, space: Space) -> Self { Self { input, space, steps: Vec::new() } }

    fn output(&self) -> Bounds { self.steps.last().map_or(self.input, |s| s.output) }
    fn output_space(&self) -> Space { self.steps.last().map_or(self.space, |s| s.output_space) }

    fn push(&mut self, op: Operation, output: Bounds, output_space: Space) {
        self.steps.push(Step { input: self.output(), input_space: self.output_space(), op, output, output_space });
    }

    pub fn add(&mut self, op: Operation, output: Bounds, space: Space) {
        match op {
            Operation::Decode(tf) => self.curve(tf, false, space),
            Operation::Encode(tf) => self.curve(tf, true, space),
            Operation::Matrix(m) => self.matrix(m, output, space),
            Operation::Scale(factors) => self.scale(factors),
            Operation::Clamp(range) => self.clamp(range),
            _ => self.push(op, output, space),
        }
    }

    fn curve(&mut self, tf: TransferFunction, inverse: bool, space: Space) {
        if let Some(previous) = self.steps.last() {
            match (previous.op, inverse) {
                (Operation::Decode(other), true) | (Operation::Encode(other), false) if other == tf => {
                    self.steps.pop();
                    return;
                }
                _ => {}
            }
        }
        if tf.kind == Kind::Linear {
            let span = tf.max - tf.min;
            let factor = if inverse { (1.0 / span) as f32 } else { span as f32 };
            let offset = if inverse { -tf.min as f32 * factor } else { tf.min as f32 };
            let mut m = Affine::from(Matrix::IDENTITY).to_columns();
            for i in 0..3 {
                m[5*i] = factor;
                m[12+i] = offset;
            }
            self.matrix(m, self.output().map(|x| (x as f32 * factor + offset) as f64), space);
        } else if inverse {
            self.push(Operation::Encode(tf), self.output().map(|x| tf.encode(x)), space);
        } else {
            self.push(Operation::Decode(tf), self.output().map(|x| tf.decode(x)), space);
        }
    }

    fn scale(&mut self, factors: Channels) {
        if factors == [1.0; 3] { return; }
        let [r,g,b] = factors;
        let output = Bounds {
            min: self.output().min * min(r, min(g,b)) as f64,
            max: self.output().max * max(r, max(g,b)) as f64,
        };
        if let Some(last) = self.steps.last_mut() {
            let uniform = (r-g).abs() < EPS && (r-b).abs() < EPS;
            match &mut last.op {
                Operation::Matrix(m) => {
                    let mut scaled = *m;
                    for column in scaled.as_chunks_mut::<4>().0 {
                        for (c, factor) in column.iter_mut().zip(factors) { *c *= factor; }
                    }
                    self.steps.pop();
                    return self.matrix(scaled, output, self.output_space());
                }
                Operation::Scale(previous) => {
                    for (c, factor) in previous.iter_mut().zip(factors) { *c *= factor; }
                    let [x,y,z] = previous.map(|v| v - 1.0);
                    if x*x + y*y + z*z < EPS * EPS {
                        self.steps.pop();
                        return;
                    }
                }
                Operation::Decode(tf) if uniform && tf.has_linear_min() => {
                    tf.min *= r as f64;
                    tf.max *= r as f64;
                }
                Operation::Encode(tf) if uniform && tf.has_linear_min() => {
                    tf.min /= r as f64;
                    tf.max /= r as f64;
                }
                _ => return self.push(Operation::Scale(factors), output, self.output_space()),
            }
            last.output = output;
        } else {
            self.push(Operation::Scale(factors), output, self.space);
        }
    }

    fn matrix(&mut self, mut m: Columns, output: Bounds, space: Space) {
        while !identity(&m) {
            if let Some(last) = self.steps.last_mut() {
                match last.op {
                    Operation::Matrix(previous) => {
                        m = multiply(&m, &previous);
                        self.steps.pop();
                        continue;
                    }
                    Operation::Scale(factors) => {
                        for (column, factor) in m.as_chunks_mut::<4>().0.iter_mut().zip(factors) {
                            for c in column { *c *= factor; }
                        }
                        self.steps.pop();
                        continue;
                    }
                    _ => {}
                }
                // A neutral translation can be moved into the adjacent curve.
                if m[12].abs() >= EPS && (m[12]-m[13]).abs() < EPS && (m[13]-m[14]).abs() < EPS
                    && let Some(offset) = inverse_offset(&m)
                {
                    let folded = match &mut last.op {
                        Operation::Decode(tf) if tf.has_linear_min() => {
                            tf.min -= offset;
                            tf.max -= offset;
                            last.output = last.output.map(|x| x-offset);
                            true
                        }
                        Operation::Encode(tf) if tf.has_linear_min() => {
                            tf.min += offset;
                            tf.max += offset;
                            last.input = last.input.map(|x| x+offset);
                            true
                        }
                        _ => false,
                    };
                    if folded {
                        m[12..15].fill(0.0);
                        continue;
                    }
                }
            }
            if m.iter().enumerate().any(|(i, v)| i%5 != 0 && v.abs() > EPS) {
                self.push(Operation::Matrix(m), output, space);
            } else {
                self.scale([m[0],m[5],m[10]]);
            }
            break;
        }
    }

    fn clamp(&mut self, range: Bounds) {
        let output = self.output().clipped(range);
        if let Some((last, previous)) = self.steps.split_last_mut() {
            last.output = output;
            if let Operation::Clamp(limit) = &mut last.op {
                *limit = limit.clipped(range);
                let before = previous.last_mut().map_or(&mut self.input, |s| &mut s.output);
                *before = before.clipped(*limit);
                last.input = *before;
                return;
            }
        } else {
            self.input = output;
        }
        self.push(Operation::Clamp(range), output.clipped(range), self.output_space());
    }

    pub fn tonemap(&mut self, container: &Colorimetry, reference: f64, source: f64, destination: f64) {
        let ictcp = Matrix([[2048.,2048.,0.],[6610.,-13613.,7003.],[17933.,-17390.,-543.] ].map(|row| row.map(|v| v / 4096.0)));
        let pq = TransferFunction { kind: Kind::PerceptualQuantizer, min: 0.0, max: 10000.0 };
        self.matrix(Affine::from(container.to_lms()).to_columns(), self.output(), self.output_space());
        self.curve(pq, true, Space::Other);
        self.matrix(Affine::from(ictcp).to_columns(), self.output(), Space::ICtCp);
        // The intensity alone goes through the curve. KWin leaves both spaces unspecified here.
        let input = self.output();
        self.steps.push(Step {
            input, input_space: Space::Other, op: Operation::Tone(Tone::new(reference,source,destination)),
            output: Bounds { min: pq.encode(input.min), max: pq.encode(destination) }, output_space: Space::Other,
        });
        self.matrix(Affine::from(ictcp.inverted()).to_columns(), self.output(), Space::Other);
        self.curve(pq, false, Space::Other);
        self.matrix(Affine::from(container.from_lms()).to_columns(), self.output(), Space::Linear);
        self.clamp(self.output());
    }
}

#[repr(C)]
pub struct Conversion {
    pub from: Description,
    pub to: Description,
    pub mastering: Colorimetry,
    pub from_xyz: Columns,
    pub source_peak: f64,
    pub destination_peak: f64,
    pub coefficients: YuvCoefficients,
    pub range: Range,
    pub intent: Intent,
    pub floating_point: bool,
    pub disable_tonemapping: bool,
}

impl Conversion {
    fn extremes(&self) -> [Channels; 5] {
        let low = self.from.min_luminance;
        let high = self.source_peak;
        let colors = self.mastering;
        let white = colors.white.vector();
        let black = white.map(|c| c * low);
        let map = |p: [f64; 3]| apply(&self.from_xyz, p.map(|v| v as f32));
        let primary = |p: Xyz| map(from_fn(|i| p.vector()[i] * (high-low) + black[i]));
        [map(black), primary(colors.red), primary(colors.green), primary(colors.blue), map(white.map(|c| c*high))]
    }

    pub fn pipeline(&self) -> Pipeline {
        let points = self.extremes();
        let curve = self.from.transfer_function;
        let input = Bounds::extremes(&points).map(|x| curve.encode(x));
        let mut pipeline = if self.coefficients == YuvCoefficients::Identity {
            Pipeline::new(input, rgb(curve))
        } else {
            let mut p = Pipeline::new(Bounds { min: -0.5, max: 1.0 }, Space::Other);
            p.push(Operation::Yuv(self.coefficients, self.range), input, rgb(curve));
            p
        };
        pipeline.curve(curve, false, Space::Linear);
        let m = conversion(&self.from, &self.to, self.intent).to_columns();
        let converted = points.map(|p| apply(&m, p));
        let output = Bounds::extremes(&converted);
        pipeline.matrix(m, output, Space::Linear);

        // Tone mapping depends on white alone. Clipping also depends on the gamut.
        let [r,g,b] = converted[4];
        let white = max(max(r,g),b) as f64;
        let threshold = self.destination_peak * 1.001;
        if !self.disable_tonemapping && white > threshold && self.intent == Intent::Perceptual {
            pipeline.tonemap(&self.to.container, self.to.reference_luminance, white, self.destination_peak);
        } else if self.floating_point || self.range == Range::Limited || self.source_peak < curve.max || output.max > threshold {
            pipeline.clamp(Bounds { min: max(output.min,self.to.min_luminance), max: min(output.max,self.destination_peak) });
        }
        let target = self.to.transfer_function;
        pipeline.curve(target, true, rgb(target));
        pipeline
    }
}
