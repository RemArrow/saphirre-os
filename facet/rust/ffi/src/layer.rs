// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
use facet_wayland::layer::{self, Layer, Shape, Step};

#[repr(C)]
pub struct Outcome {
    step: Step,
    changed: u32,
}

/// What is asked for all the time.
#[repr(C)]
pub struct Look {
    shape: Shape,
    exclusive_edge: u32,
    committed: bool,
    closed: bool,
}

/// `u32::MAX` for a number with other edges in it.
#[unsafe(no_mangle)]
extern "C" fn facet_layer_edges(anchor: u32) -> u32 { layer::edges(anchor).unwrap_or(u32::MAX) }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_single_edge(number: u32) -> u32 { layer::single_edge(number).unwrap_or(u32::MAX) }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_exists(layer: u32) -> bool { layer::layer_exists(layer) }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_new(layer: u32) -> Box<Layer> { Box::new(Layer::new(layer)) }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_free(_layer: Option<Box<Layer>>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_layer_look(layer: &Layer) -> Look {
    Look { shape: layer.shape, exclusive_edge: layer.shape.exclusive_edge(), committed: layer.committed, closed: layer.closed }
}

#[unsafe(no_mangle)]
extern "C" fn facet_layer_configure(layer: &mut Layer, serial: u32) {
    layer.serials.push_back(serial);
    layer.configured = true;
}

#[unsafe(no_mangle)]
extern "C" fn facet_layer_acknowledge(layer: &mut Layer, serial: u32) -> bool { layer.acknowledge(serial) }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_close(layer: &mut Layer) { layer.closed = true; }

#[unsafe(no_mangle)]
extern "C" fn facet_layer_apply(layer: &mut Layer, given: u32, wish: &Shape, picture: bool) -> Outcome {
    let (step, changed) = layer.apply(given, wish, picture);
    Outcome { step, changed }
}
