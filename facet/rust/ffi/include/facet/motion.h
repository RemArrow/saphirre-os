/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The time of animations, springs, slides, notifications, a shaken pointer and the magnifier, as rust/ffi/src/motion.rs offers it. Both
    files must say the same. Times are in milliseconds, except those of frames (nanoseconds) and of the pointer (microseconds).
*/
#pragma once

#include "core/rect.h"

#include <QPoint>
#include <QSize>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
struct Clock
{
    int64_t last = 0;
    bool running = false;
};
struct Timeline
{
    Clock clock;
    int64_t duration;
    int64_t elapsed = 0;
    bool backward;
    bool done = false;
    bool strictSource = false;
    bool strictTarget = true;
};
struct Shake;
struct Neighbours
{
    bool left;
    bool top;
    bool right;
    bool bottom;
};
struct Push
{
    double zoom;
    QPoint fixed;
    QPoint movement;
};
struct Spring
{
    double step;
    double anchor;
    double strength;
    double damping;
};
struct SpringState
{
    double position;
    double velocity;
};
struct SlidePath
{
    QPointF start;
    QPointF end;
};
struct Obstacle
{
    RectF area;
    // Another notification otherwise
    bool panel;
};

extern "C" {
int64_t facet_clock_tick(Clock &clock, int64_t now, uint32_t refreshRate);
double facet_timeline_position(const Timeline &timeline);
void facet_timeline_advance(Timeline &timeline, int64_t now, uint32_t refreshRate);
void facet_timeline_reset(Timeline &timeline);
void facet_timeline_set_elapsed(Timeline &timeline, int64_t elapsed);
void facet_timeline_set_duration(Timeline &timeline, int64_t duration);
void facet_timeline_set_direction(Timeline &timeline, bool backward);

Shake *facet_shake_new();
void facet_shake_free(Shake *shake);
void facet_shake_reset(Shake *shake);
bool facet_shake_update(Shake *shake, const QPointF &to, int64_t now, int64_t interval, double sensitivity);

double facet_zoom_step(double zoom, double target, double source, int time, int64_t total);
// Not for MouseTrackingPush, which has the two below.
QPoint facet_zoom_translation(int tracking, double zoom, const QPoint &point, const QSize &size);
QPoint facet_zoom_aim(Push &push, double zoom, const QPoint &pointer, const QSize &size);
QPoint facet_zoom_push(Push &push, const QPoint &at, const Rect &screen, const Neighbours &neighbours);

// last points to two.
void facet_spring_advance(const Spring &spring, SpringState *last, double &part, int64_t milliseconds);
// The grid says how many desktops there are in both directions.
SlidePath facet_slide_shortest(const SlidePath &path, const QPoint &grid);
QPointF facet_slide_within(const QPointF &place, const QPoint &grid, bool around);

QPointF facet_notice_way_out(const RectF &notice, const RectF &screen, const Obstacle *obstacles, size_t count);
}
}
