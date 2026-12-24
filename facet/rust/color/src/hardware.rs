// SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Graphics cards can change colors on their own, with a row of blocks that each do one kind of thing. This finds out which
//! block does which step of a pipeline. The idea is explained in "drm color operations.md" next to the DRM backend.
use crate::pipeline::{Bounds, Columns, Operation, Space, Step, apply, identity};
use crate::{Kind as Curve, RESOLUTION, Range, TransferFunction, YuvCoefficients};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It does something we don't know.
    Unknown,
    /// A table for each channel.
    Table,
    /// A matrix without an offset.
    SmallMatrix,
    Matrix,
    /// One table for all channels together.
    Cube,
    Factor,
    Curve,
    Yuv,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub kind: Kind,
    /// How many entries a table has. For curves and YUV, a bit for each that the block knows.
    pub size: u32,
    pub can_skip: bool,
    /// It can do several steps at once.
    pub many: bool,
}

/// How good a block is for a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Low,
    Normal,
    High,
}

/// Blocks take and give numbers from 0 to 1. What goes further is made to fit, and the neighbor makes up for it.
#[derive(Clone, Copy)]
struct Scaling {
    /// What the block itself has to do. Nothing if the block does it by nature.
    own: Option<Operation>,
    neighbor: Step,
}

const FULL: Bounds = Bounds { min: 0.0, max: 1.0 };

/// The same factor and offset for all channels.
fn uniform(factor: f32, offset: f32) -> Columns {
    let mut m = [0.0; 16];
    for i in 0..3 {
        m[5 * i] = factor;
        m[12 + i] = offset;
    }
    m[15] = 1.0;
    m
}

/// The other way around, in the same steps as Qt.
fn uniform_inverted(factor: f32, offset: f32) -> Columns {
    if factor == 0.0 {
        return uniform(1.0, 0.0);
    }
    let inverse = 1.0 / factor;
    uniform(inverse, -offset * inverse)
}

/// The least that a matrix scales any channel.
fn common_factor(m: &Columns) -> f32 {
    let least = |a: f32, b: f32| if b < a { b } else { a };
    least(least(m[0], m[5]), m[10])
}

fn curve_bit(op: &Operation) -> Option<u32> {
    let (curve, inverse) = match op {
        Operation::Decode(curve) => (curve, 0),
        Operation::Encode(curve) => (curve, 1),
        _ => return None,
    };
    let first = match curve.kind {
        Curve::Srgb => 0,
        Curve::PerceptualQuantizer => 2,
        Curve::Gamma22 => 4,
        _ => return None,
    };
    Some(1 << (first + inverse))
}

fn yuv_bit(coefficients: YuvCoefficients, range: Range) -> u32 {
    let first = match coefficients {
        YuvCoefficients::Identity => return 0,
        YuvCoefficients::Bt601 => 0,
        YuvCoefficients::Bt709 => 2,
        YuvCoefficients::Bt2020 => 4,
    };
    1 << (first + u32::from(range == Range::Limited))
}

/// The hardware's PQ curve ends at 125 instead of 1.
fn curve_end(curve: &TransferFunction) -> f64 { if curve.kind == Curve::PerceptualQuantizer { 125.0 } else { 1.0 } }

/// Whether the curve in the hardware does exactly this, for light in these bounds.
fn curve_is_exact(curve: &TransferFunction, light: Bounds) -> bool {
    let end = curve_end(curve);
    light.min >= -0.001
        && light.max <= end + 0.001
        && curve.min.abs() <= 1e-12
        && (end - curve.max).abs() * 1e12 <= end.abs().min(curve.max.abs())
}

impl Block {
    fn fit(&self, op: &Operation) -> Option<Fit> {
        match (self.kind, op) {
            // How many entries it takes depends a lot on the curve and the numbers, but this is good enough.
            (Kind::Table, Operation::Decode(_) | Operation::Encode(_) | Operation::Tone(_) | Operation::External) => match self.size {
                1024.. => Some(Fit::Normal),
                128.. => Some(Fit::Low),
                _ => None,
            },
            (Kind::Table, Operation::Clamp(_)) => Some(Fit::High),
            (Kind::Table | Kind::SmallMatrix | Kind::Matrix, Operation::Scale(_)) => Some(Fit::Low),
            (Kind::SmallMatrix, Operation::Matrix(m)) => {
                let near = |i: usize, to: f32| (m[i] - to).abs() < RESOLUTION as f32;
                ([3, 7, 11, 12, 13, 14].iter().all(|&i| near(i, 0.0)) && near(15, 1.0)).then_some(Fit::Normal)
            }
            (Kind::Matrix, Operation::Matrix(m)) => ([m[3], m[7], m[11], m[15]] == [0.0, 0.0, 0.0, 1.0]).then_some(Fit::Normal),
            // It can do everything, but not finely.
            (Kind::Cube, _) => Some(Fit::Low),
            (Kind::Factor, Operation::Scale([r, g, b])) => {
                ([r - g, g - b, b - r].iter().all(|difference| f64::from(difference.abs()) < RESOLUTION)).then_some(Fit::High)
            }
            // It takes one factor out of the matrix, because it is much finer than the matrices in the hardware.
            (Kind::Factor, Operation::Matrix(m)) => {
                let factor = common_factor(m);
                let is_one = (factor - 1.0).abs() * 100_000.0 <= factor.abs().min(1.0);
                (factor.abs() > 0.00001 && !is_one).then_some(Fit::High)
            }
            (Kind::Curve, _) => curve_bit(op).filter(|bit| self.size & bit != 0).map(|_| Fit::High),
            (Kind::Yuv, &Operation::Yuv(coefficients, range)) => (self.size & yuv_bit(coefficients, range) != 0).then_some(Fit::High),
            _ => None,
        }
    }

    /// Whether it makes sense to start or end this block with such colors. A cube is so coarse that they have to be encoded.
    /// Linear ones are fine too, because they get encoded for it.
    fn takes(&self, space: Space) -> bool { self.kind != Kind::Cube || matches!(space, Space::Encoded | Space::Linear) }

    /// What is needed for this step to be the first one of the block.
    fn before(&self, step: &Step) -> Option<Scaling> {
        let (input, space) = (step.input, step.input_space);
        let scaling = |own, op, output, output_space| Some(Scaling { own: Some(own), neighbor: Step { input, input_space: space, op, output, output_space } });
        match (self.kind, step.op) {
            (Kind::Table, _) if input.min < -0.001 => {
                let (factor, offset) = ((input.max - input.min) as f32, input.min as f32);
                scaling(Operation::Matrix(uniform(factor, offset)), Operation::Matrix(uniform_inverted(factor, offset)), FULL, space)
            }
            (Kind::Table, _) if input.max > 1.001 => {
                scaling(Operation::Scale([input.max as f32; 3]), Operation::Scale([(1.0 / input.max) as f32; 3]), Bounds { min: input.min / input.max, max: 1.0 }, space)
            }
            // Encoded colors are fine as they are. A second curve on top would make them worse.
            (Kind::Cube, _) if space != Space::Encoded => {
                let curve = TransferFunction { kind: Curve::PerceptualQuantizer, min: input.min, max: input.max };
                scaling(Operation::Decode(curve), Operation::Encode(curve), FULL, Space::Encoded)
            }
            (Kind::Curve, Operation::Encode(curve)) if !curve_is_exact(&curve, input) => {
                let factor = curve_end(&curve) as f32 * (1.0 / (curve.max - curve.min)) as f32;
                let offset = factor * -curve.min as f32;
                let m = uniform(factor, offset);
                scaling(Operation::Matrix(uniform_inverted(factor, offset)), Operation::Matrix(m), through(&m, input), Space::Other)
            }
            _ => None,
        }
    }

    /// What is needed for this step to be the last one of the block.
    fn after(&self, step: &Step) -> Option<Scaling> {
        let (output, space) = (step.output, step.output_space);
        let scaling = |own, input, input_space, op| Some(Scaling { own, neighbor: Step { input, input_space, op, output, output_space: space } });
        match (self.kind, step.op) {
            (Kind::Table, _) if output.min < -0.001 => {
                let factor = (1.0 / (output.max - output.min)) as f32;
                let offset = factor * -output.min as f32;
                scaling(Some(Operation::Matrix(uniform(factor, offset))), FULL, space, Operation::Matrix(uniform_inverted(factor, offset)))
            }
            (Kind::Table, _) if output.max > 1.001 => {
                scaling(Some(Operation::Scale([(1.0 / output.max) as f32; 3])), Bounds { min: output.min / output.max, max: 1.0 }, space, Operation::Scale([output.max as f32; 3]))
            }
            (Kind::Cube, _) if space != Space::Encoded => {
                let curve = TransferFunction { kind: Curve::PerceptualQuantizer, min: output.min, max: output.max };
                scaling(Some(Operation::Encode(curve)), FULL, Space::Encoded, Operation::Decode(curve))
            }
            (Kind::Factor, Operation::Matrix(mut m)) => {
                let rest = 1.0 / f64::from(common_factor(&m));
                m[..12].iter_mut().for_each(|c| *c *= rest as f32);
                if identity(&m) { None } else { scaling(None, output.map(|v| v * rest), step.input_space, Operation::Matrix(m)) }
            }
            (Kind::Curve, Operation::Decode(curve)) if !curve_is_exact(&curve, output) => {
                let factor = (curve.max - curve.min) as f32 * (1.0 / curve_end(&curve)) as f32;
                let m = uniform(factor, curve.min as f32);
                scaling(Some(Operation::Matrix(uniform_inverted(factor, curve.min as f32))), through(&m, output), Space::Other, Operation::Matrix(m))
            }
            _ => None,
        }
    }
}

fn through(m: &Columns, bounds: Bounds) -> Bounds { bounds.map(|v| f64::from(apply(m, [v as f32; 3])[0])) }

/// Something that a block has to do.
#[derive(Clone, Copy, Debug)]
pub struct Task {
    pub block: usize,
    /// The step this comes from, unless it only makes colors fit.
    pub step: Option<usize>,
    pub op: Operation,
}

/// What a part of the search found, for one block and all after it.
struct Found {
    /// Last things first.
    tasks: Vec<Task>,
    /// The first block that does something, or where it stopped.
    first: usize,
    /// This has to happen before all of that.
    before: Option<Step>,
}

struct Search<'a> {
    blocks: &'a [Block],
    steps: &'a [Step],
}

/// Gives every step to a block, in the order in which the hardware does them. None if it can't do the whole pipeline.
pub fn assign(blocks: &[Block], steps: &[Step]) -> Option<Vec<Task>> {
    let mut found = Search { blocks, steps }.from(0, false, 0, None)?;
    found.tasks.reverse();
    found.before.is_none().then_some(found.tasks)
}

impl Search<'_> {
    /// Assigns the steps from `next` on to the blocks from `at` on. `used` says that this block already does the step
    /// before. If not, `pending` is what the block before left for this one.
    fn from(&self, at: usize, used: bool, next: usize, pending: Option<Step>) -> Option<Found> {
        let (step, number, after) = match pending {
            Some(step) if !used => (step, None, next),
            _ if next == self.steps.len() => {
                return self.blocks[at..].iter().all(|block| block.can_skip).then_some(Found { tasks: Vec::new(), first: at, before: None });
            }
            _ => (self.steps[next], Some(next), next + 1),
        };
        let block = self.blocks.get(at)?;
        // Leaves the step to a later block.
        let leave = |to: usize| {
            let mut found = self.from(to, false, next, pending)?;
            self.make_fit(at, used, &mut found);
            Some(found)
        };
        let Some(fit) = block.fit(&step.op).filter(|_| used || block.takes(step.input_space)) else {
            return if block.can_skip { leave(at + 1) } else { None };
        };
        if block.can_skip && fit != Fit::High {
            for (i, later) in self.blocks.iter().enumerate().skip(at + 1) {
                if later.fit(&step.op).is_some_and(|other| other > fit) {
                    if let Some(found) = leave(i) {
                        return Some(found);
                    }
                    break;
                }
                if !later.can_skip {
                    break;
                }
            }
        }

        // This block is the best one, if the rest works out as well.
        let scaling = block.after(&step);
        let next_block = if block.many { at } else { at + 1 };
        let Some(mut found) = self.from(next_block, block.many, after, scaling.map(|s| s.neighbor)) else {
            return if used || block.can_skip { leave(at + 1) } else { None };
        };
        if !self.make_fit(at, true, &mut found) {
            return None;
        }
        let mut add = |step, op| found.tasks.push(Task { block: at, step, op });
        // The end of the pipeline stays as it is, what comes after it expects that.
        if found.first != at && let Some(op) = scaling.and_then(|s| s.own) {
            add(None, op);
        }
        add(number, step.op);
        if !used && let Some(scaling) = block.before(&step) {
            if let Some(op) = scaling.own {
                add(None, op);
            }
            found.before = Some(scaling.neighbor);
        }
        found.first = at;
        Some(found)
    }

    /// Lets this block do what the next one needs before it, at its end. Says whether nothing is left to do.
    fn make_fit(&self, at: usize, used: bool, found: &mut Found) -> bool {
        let Some(step) = found.before else { return true };
        let block = &self.blocks[at];
        let alone = if used { block.many } else { block.before(&step).is_none() };
        let fits = block.fit(&step.op).is_some() && alone && block.after(&step).is_none();
        if fits {
            found.tasks.push(Task { block: at, step: None, op: step.op });
            found.before = None;
        }
        fits
    }
}
