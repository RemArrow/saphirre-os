// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Out;
use facet_color::hardware::{self, Block};
use facet_color::pipeline::{self, Bounds, Channels, Columns, Conversion, Operation, Pipeline, Space, Step, Tone};
use facet_color::Colorimetry;
use std::ffi::c_void;

// The C++ vector and any lookup tables it references stay with the caller.
// Neither callback retains pointers beyond the call.
#[repr(C)]
struct View {
    context: *mut c_void,
    input: Bounds,
    space: Space,
    len: usize,
    read: extern "C" fn(*const c_void, usize) -> Step,
    write: extern "C" fn(*mut c_void, Bounds, Space, *const Step, usize),
}

impl View {
    fn load(&self) -> Pipeline {
        let mut p = Pipeline::new(self.input, self.space);
        p.steps.reserve(self.len + 1);
        p.steps.extend((0..self.len).map(|i| (self.read)(self.context, i)));
        p
    }

    fn store(&self, p: Pipeline) { (self.write)(self.context, p.input, p.space, p.steps.as_ptr(), p.steps.len()); }
}

#[unsafe(no_mangle)]
extern "C" fn facet_pipeline_create(view: &View, conversion: &Conversion) { view.store(conversion.pipeline()); }

#[unsafe(no_mangle)]
extern "C" fn facet_pipeline_add(view: &View, op: &Operation, output: Bounds, space: Space) {
    let mut p = view.load();
    p.add(*op, output, space);
    view.store(p);
}

#[unsafe(no_mangle)]
extern "C" fn facet_pipeline_tonemap(view: &View, colors: &Colorimetry, reference: f64, source: f64, destination: f64) {
    let mut p = view.load();
    p.tonemap(colors, reference, source, destination);
    view.store(p);
}

#[unsafe(no_mangle)]
extern "C" fn facet_matrix_identity(m: &Columns) -> bool { pipeline::identity(m) }

#[unsafe(no_mangle)]
extern "C" fn facet_clamp_apply(bounds: Bounds, color: &mut Channels) { *color = bounds.clamp(*color); }

#[unsafe(no_mangle)]
extern "C" fn facet_range_scale(range: Bounds, factor: f64) -> Bounds { range.map(|x| x * factor) }

#[unsafe(no_mangle)]
extern "C" fn facet_lut_range(low: &Channels, high: &Channels) -> Bounds { Bounds::lut(*low, *high) }

#[unsafe(no_mangle)]
extern "C" fn facet_tone_new(reference: f64, source: f64, destination: f64, out: &mut Out<Tone>) {
    out.write(Tone::new(reference, source, destination));
}

#[unsafe(no_mangle)]
extern "C" fn facet_tone_map(tone: &Tone, encoded: f64) -> f64 { tone.map(encoded) }

/// Hands over what each block has to do, in order. A step of usize::MAX means that there is none.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_blocks_assign(blocks: *const Block, block_count: usize, steps: *const Step, step_count: usize, context: *mut c_void,
                                         add: unsafe extern "C" fn(*mut c_void, usize, usize, &Operation)) -> bool {
    // SAFETY: the caller has that many of both, and keeps them while this runs.
    let (blocks, steps) = unsafe { (crate::slice(blocks, block_count), crate::slice(steps, step_count)) };
    let Some(tasks) = hardware::assign(blocks, steps) else { return false };
    for task in tasks {
        // SAFETY: the context belongs to this function.
        unsafe { add(context, task.block, task.step.unwrap_or(usize::MAX), &task.op) };
    }
    true
}
