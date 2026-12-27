/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Where the pointer goes, as rust/ffi/src/aim.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/area.h"
#include "facet/region.h"

#include <QPointF>

namespace KWin::Facet
{

// The window that someone pulls around with the pointer.
enum class Pulled : uint32_t {
    Nothing,
    Window,
    Border,
};

struct Motion
{
    QPointF from;
    QPointF to;
    bool relative; // from a device that only says how far it moved
    double seconds; // since the last motion
    double resistance; // of the edges between screens, in pixels
    bool corners; // hold it much harder
    Pulled pulled;
};

// Where a program wants to keep the pointer, seen from the top left corner of its window.
struct Cage
{
    RawRegion<RectF> region;
    QPointF origin;
};

// Writes the pointer's new place to end, or returns false if it stays. There doesn't have to be a cage, and hidden says
// whether something appears when the pointer touches the edge of the screen there.
extern "C" bool facet_aim(const Motion &motion, Barrier &barrier, const RectF *screens, size_t len, const Cage *cage, bool (*hidden)(const QPointF &), QPointF &end);

}
