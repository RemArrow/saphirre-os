/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Surfaces that stick to the edges of a screen, as rust/ffi/src/layer.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>
#include <memory>

namespace KWin::Facet
{

struct Layer;

// Parts of a shape: what a commit says something about, and what is different after it.
enum LayerPart : uint32_t {
    LayerFocus = 1,
    LayerLayer = 1 << 1,
    LayerAnchor = 1 << 2,
    LayerSize = 1 << 3,
    LayerZone = 1 << 4,
    LayerMargins = 1 << 5,
    LayerEdge = 1 << 6,
};

struct LayerShape
{
    bool focus = false;
    uint32_t layer = 0; // LayerSurfaceV1Interface::Layer
    uint32_t anchor = 0; // Qt::Edges
    uint32_t edge = 0; // Qt::Edge that windows keep away from, or 0 to let the anchor decide
    double size[2] = {};
    double zone = 0;
    double margins[4] = {}; // left, top, right, bottom
};

// What becomes of a commit.
enum class LayerStep : uint32_t {
    Apply,
    Reset, // it took its picture away, and starts again from nothing
    TooEarly, // there is a picture before anybody said how big it should be
    Width, // as wide as the screen lets it, but not held on both sides
    Height,
    Edge, // windows should keep away from an edge that it isn't at
};

struct LayerOutcome
{
    LayerStep step;
    uint32_t changed;
};

struct LayerLook
{
    LayerShape shape;
    uint32_t exclusiveEdge; // the edge that windows really keep away from
    bool committed;
    bool closed;
};

// For a number that isn't in the protocol.
constexpr uint32_t NoEdge = UINT32_MAX;

extern "C" {
// Qt::Edges for an anchor, and Qt::Edge for a single edge or 0.
uint32_t facet_layer_edges(uint32_t anchor);
uint32_t facet_layer_single_edge(uint32_t number);
bool facet_layer_exists(uint32_t layer);
Layer *facet_layer_new(uint32_t layer);
void facet_layer_free(Layer *layer);
LayerLook facet_layer_look(const Layer *layer);
// We tell a size with this serial.
void facet_layer_configure(Layer *layer, uint32_t serial);
// False if we never sent that serial, or if the answer for it was there already.
bool facet_layer_acknowledge(Layer *layer, uint32_t serial);
void facet_layer_close(Layer *layer);
// `given`: the parts that the commit says something about. `picture`: whether the surface has one now.
LayerOutcome facet_layer_apply(Layer *layer, uint32_t given, const LayerShape *wish, bool picture);
}

struct FreeLayer
{
    void operator()(Layer *layer) const { facet_layer_free(layer); }
};

}
