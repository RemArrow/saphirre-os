/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Screen edges, as rust/ffi/src/edges.rs offers it. Both files must say the same. Borders are those of ElectricBorder.
*/
#pragma once

#include "core/rect.h"

#include <QPoint>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct EdgePart
{
    int border;
    Rect geometry;
};
struct EdgeParts
{
    EdgePart parts[3];
    size_t len;
};
// The visible part of a screen, the area of all screens together, how much corners take from the edges between them, and how
// wide edges are. With all corners, every screen has its own ones.
struct EdgeScreen
{
    Rect area;
    Rect full;
    int offset;
    int width;
    bool allCorners;
};
// All times are in microseconds.
struct EdgePatience
{
    int64_t delay;
    int64_t cooldown;
};
enum class EdgeContact {
    Nothing,
    Push,
    Trigger,
};
struct EdgeAttempt
{
    int64_t triggered = 0;
    int64_t started = 0;
    QPoint last;
    bool hasTriggered = false;
    bool hasStarted = false;
};

extern "C" {
// One of the four sides, with the corners that belong to it. Nothing if another screen follows there.
EdgeParts facet_edges_side(const EdgeScreen &screen, int border, const Rect *outputs, size_t len);
// The part of an area that is close to its edge or corner.
Rect facet_edge_strip(int border, const Rect &area, int width);
bool facet_edge_panel(int border, const Rect &screen, const RectF &frame, Rect &out);
// From 0 to 256, or -1 if the pointer is not in the area.
int facet_edge_progress(int border, const Rect &area, double x, double y, int width);
bool facet_edge_hit(int border, const Rect &area, QPoint pos);
QPoint facet_edge_push(int border, QPoint pos, QPoint distance);
QPoint facet_edge_warp(int border, QPoint pos, QPoint size, bool beside, bool above);
// Possible: the edge is there for the pointer now. Direct: without pushing first.
EdgeContact facet_edge_check(EdgeAttempt &attempt, int border, const Rect &area, QPoint pos, int64_t now, bool possible, bool direct, EdgePatience patience);
}

}
