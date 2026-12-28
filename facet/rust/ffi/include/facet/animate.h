/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What animated windows look like in between, as rust/ffi/src/animate.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "effect/animationeffect.h"
#include "facet/gpu.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct Change
{
    // One of AnimationEffect::Attribute, and no other number
    uint32_t attribute;
    uint32_t meta;
    FPx2 from;
    FPx2 to;
};
struct Motion
{
    QPointF by;
    QPointF scale;
};
struct Turn
{
    double angle;
    QPointF around;
};
struct Running
{
    Change change;
    // How far its curve goes. Some go beyond 0 or 1 for a moment.
    double lowest;
    double highest;
};
enum class Extent {
    Nothing,
    Window,
    AllScreens,
    Scene,
};

extern "C" {
// Either from or to may be missing.
void facet_animation_complete(uint32_t attribute, uint32_t &meta, FPx2 *from, FPx2 *to, const RectF &screen, const RectF &window);
// The kind is one of AnimationEffect::MetaType.
uint32_t facet_animation_meta(uint32_t meta, uint32_t kind);
void facet_animation_set_meta(uint32_t &meta, uint32_t kind, uint32_t value);
Motion facet_animation_motion(const Change &change, double value, float progress, const RectF &window);
Turn facet_animation_turn(const Change &change, float progress, const RectF &window);
// What to call an AnimationEffect::Attribute when somebody looks for a mistake
Text facet_animation_name(uint32_t attribute);
Rect facet_animation_clip(const Change &change, const Rect &window, float progress);
// Sets area for Extent::Window.
Extent facet_animation_extent(const Running *running, size_t count, const RectF &frame, const RectF &expanded, RectF &area);
}
}
