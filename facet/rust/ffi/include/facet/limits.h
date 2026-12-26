/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How big a window may be, as rust/ffi/src/limits.rs offers it. Both files must say the same.
    Gravities and what a wish is about have the numbers of xcb.
*/
#pragma once

#include "core/rect.h"

#include <QMargins>
#include <QPointF>
#include <QSizeF>
#include <cstdint>

namespace KWin::Facet
{

// What an X11 program would like to change about its window, and to what. All of it is about the inside of the window.
struct X11Wish
{
    uint32_t about;
    QPointF place;
    QSizeF size;
};

// Why an X11 program may not decide about its window by itself.
struct X11Reasons
{
    bool frameless;
    bool tiled;
    uint8_t maximized; // as MaximizeMode
    bool rulesFree; // the window rules say no although nothing else does
    bool rulesHeld; // they say no when something else does, too
};

struct X11Permission
{
    uint32_t about; // what is left of the wish, 0 for nothing
    bool untile;
};

extern "C" {
QSizeF facet_limits_allowed(const QSizeF &wish, const QSizeF &least, const QSizeF &most);
// No borders for a window without a frame.
QSizeF facet_limits_allowed_x11(const QSizeF &wish, const QSizeF &least, const QSizeF &most, const QSizeF *borders);
QSizeF facet_limits_fitting(const QSizeF &wish, const RectF &area);
RectF facet_limits_resized(const RectF &window, const QSizeF &to, uint32_t gravity);
// How far the inside of an X11 window moves for its frame, which is in pixels of the X server.
QPointF facet_limits_shift(const QMargins &frame, uint32_t gravity, double scale);
X11Permission facet_wish_permit(const X11Reasons &reasons, uint32_t about);
QPointF facet_wish_place(const X11Wish &wish, const QPointF &now, const QPointF &shift);
QSizeF facet_wish_size(const X11Wish &wish, const QSizeF &now);
}

}
