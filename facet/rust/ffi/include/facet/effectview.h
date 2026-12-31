/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Effects that are switched on and off, and the pictures they draw, as rust/ffi/src/effectview.rs offers them. Both files
    must say the same.
*/
#pragma once

#include "core/rect.h"
#include "effect/effecttogglablestate.h"

namespace KWin::Facet
{
enum class Toggled { Stays, On, Off };
enum class Wake { Sleeps, Soon, NextFrame };
struct Clicks
{
    uint64_t time = 0;
    uint32_t button = 0;
};
struct EffectFit
{
    float xScale;
    float yScale;
    QPointF by;
    Rect area;
};
// The ways into the overview, from it to the grid of desktops, and straight into the grid
enum class OverviewWay { Overview, Between, Grid };
enum class OverviewDeed {
    Begin, // Show everything, with an empty search field.
    Leave, // Everything goes back, and then it's over.
    Stop, Open, Close, // one of the ways
};
struct OverviewStep
{
    OverviewDeed deed;
    OverviewWay way;
};
struct OverviewSteps
{
    const OverviewStep *data;
    size_t len;
    const OverviewStep *begin() const { return data; }
    const OverviewStep *end() const { return data + len; }
};

extern "C" {
// What fingers that opened or closed an effect decide when they are gone
Toggled facet_toggle_let_go(EffectTogglableState::Status status, bool opened, double part, double threshold);
bool facet_toggle_follows(EffectTogglableState::Status status, bool opens);
// The opposite of a SwipeDirection and a PinchDirection
uint32_t facet_swipe_back(uint32_t way);
uint32_t facet_pinch_back(uint32_t way);

Wake facet_effect_wake(bool isVisible, bool drawsItself, bool asks, bool isNewPicture);
// Whether this is the second click of two, in milliseconds
bool facet_clicks_press(Clicks &clicks, uint64_t time, uint32_t button, uint64_t interval);
// Where a frame begins that is at a place, with a Qt::Alignment
QPoint facet_effect_beside(const QPoint &at, const QSize &size, uint32_t alignment);
// Where the picture goes that a window had with its old frame, as seen from the window
RectF facet_effect_old_picture(const RectF &expanded, const RectF &frame, const RectF &old);
// How a window gets into a place, with a Qt::AspectRatioMode
EffectFit facet_effect_fit(const RectF &window, const Rect &place, uint32_t aspect);

// What to do, in this order, when one of the ways is somewhere else
OverviewSteps facet_overview_follow(OverviewWay way, EffectTogglableState::Status status);
// The shortcut that goes from the desktop to the overview, to the grid and to the desktop, or the other way around
OverviewSteps facet_overview_cycle(EffectTogglableState::Status overview, EffectTogglableState::Status between, EffectTogglableState::Status grid, bool back);
}
}
