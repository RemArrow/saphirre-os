// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{Out, gpu::Text, slice};
use facet_gpu::shader::{self, Language, Step};
use std::ffi::c_void;

type Take = extern "C" fn(*mut c_void, Text);

#[repr(C)]
pub struct Found {
    text: Text,
    /// An empty file is there too.
    is_there: bool,
}

#[repr(C)]
pub struct Files {
    context: *mut c_void,
    /// What it returns has to stay until everything is put together.
    find: extern "C" fn(*mut c_void, Text, Text) -> Found,
    take: Take,
}

#[unsafe(no_mangle)]
extern "C" fn facet_shader_defines(traits: u32, context: *mut c_void, take: Take) { take(context, shader::defines(traits).as_bytes().into()); }

/// Returns 0, or what the trouble is.
///
/// # Safety
/// The source must be there, and what `find` returns too.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_shader_prepare(source: Text, is_new: bool, is_for_vertices: bool, depth: u32, files: &Files) -> u8 {
    let mut find = |line: &[u8], name: &[u8]| {
        let found = (files.find)(files.context, line.into(), name.into());
        found.is_there.then(|| unsafe { found.text.bytes() }.to_vec())
    };
    match shader::prepare(unsafe { source.bytes() }, Language { is_new, is_for_vertices }, depth, &mut find) {
        Ok(text) => {
            (files.take)(files.context, text.as_slice().into());
            0
        }
        Err(trouble) => trouble as u8,
    }
}

/// Writes the numbers of the steps, or -1, and returns how many steps have a place. A step is 1 for curves, 2 for a matrix and
/// 3 for a table.
///
/// # Safety
/// There must be `len` steps.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_shader_profile(steps: *const u8, len: usize, places: &mut Out<[i32; 5]>) -> usize {
    let steps = unsafe { slice(steps, len) }.iter().map(|step| match step {
        1 => Step::Curves,
        2 => Step::Matrix,
        3 => Step::Table,
        _ => Step::Other,
    });
    let (found, count) = shader::profile_places(steps);
    places.write(found.map(|place| place.map_or(-1, |index| index as i32)));
    count
}
