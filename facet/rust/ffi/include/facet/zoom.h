/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The magnifier for the whole screen, as rust/ffi/src/zoom.rs offers it. Both files must say the same. Times are in
    milliseconds.
*/
#pragma once

#include "core/rect.h"

#include <QPoint>
#include <QSize>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
// What the settings say. Any number will do.
struct ZoomSettings
{
    double factor;
    double moving;
    uint32_t tracking;
    int32_t delay;
};

// Only Rust changes this. C++ reads what comes first.
struct Zoom
{
    double zoom;
    double target;
    double source;
    ZoomSettings settings;
    QPoint translation;
    QPoint pointer;
    struct
    {
        double zoom;
        QPoint fixed;
        QPoint movement;
    } push;
    QPoint focus;
    bool focused;
    int64_t pointerTime;
    int64_t focusTime;
    double pinch;
};

enum class ZoomWish : uint8_t {
    To, // this and the pinches come with a number
    In,
    Out,
    Off,
    Spread,
    Squeeze,
    LetGo,
};

enum class ZoomChange : uint8_t {
    Nothing,
    Other, // another zoom than before
    Begins,
    Ends,
};

extern "C" {
Zoom facet_zoom_new();
// follows: somebody tells us where the focus is.
void facet_zoom_configure(Zoom &zoom, const ZoomSettings &settings, bool follows);
int32_t facet_zoom_duration(const Zoom &zoom);
bool facet_zoom_active(const Zoom &zoom);
// Whether it matters where the screens are.
bool facet_zoom_pushes(const Zoom &zoom);
// What becomes of the target
ZoomChange facet_zoom_wish(Zoom &zoom, ZoomWish wish, double number, const QPoint &pointer);
// Both are true if it has to be drawn again. The time is that of a clock that nobody sets.
bool facet_zoom_pointer(Zoom &zoom, const QPoint &to, int64_t now);
bool facet_zoom_focus(Zoom &zoom, const QPoint &to, int64_t now);
// A shortcut moves the visible part. The size is always that of all screens together.
void facet_zoom_shove(Zoom &zoom, int32_t x, int32_t y, const QSize &size);
void facet_zoom_glide(Zoom &zoom, const QSize &size);
// time has gone by since the last frame, and a change takes total.
void facet_zoom_frame(Zoom &zoom, int32_t time, int64_t total, const QSize &size, const Rect *screens, size_t count);
}
}
