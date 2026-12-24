/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Window and surface items, as rust/ffi/src/scene/surface.rs offers them. Both files must say the same.
*/
#pragma once
#include "core/rect.h"

namespace KWin
{
class WindowQuad;
namespace Facet
{
struct Surface
{
    RectF source;
    QSizeF buffer, destination;
    int turn;
};
struct Visibility
{
    bool ready, locked, lockScreen, inputMethod, lockOverlay, interactive;
    bool hidden, desktop, minimized, activity;
    int forced[4];
};

extern "C" {
Rect facet_surface_damage(const Surface &, const Rect &);
void facet_surface_padding(const Surface &, double scale, QPoint &out);
void facet_surface_quad(const Surface &, const RectF &, WindowQuad &out);
bool facet_window_visible(const Visibility &);
bool facet_window_suspend(bool visible, bool asleep, bool offscreen);
void facet_window_force(int *counts, int reasons, int change);
QSizeF facet_cursor_size(const QSizeF &size, double ratio);
QPointF facet_surface_position(const QPointF &buffer, const QPointF &frame);
bool facet_surface_sample(int64_t &total, int64_t elapsed, int64_t oldest, size_t count);
int64_t facet_surface_estimate(int64_t total, size_t count, int64_t idle);
}
}
}
