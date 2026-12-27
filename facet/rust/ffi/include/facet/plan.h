/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    How a new window gets its place, as rust/ffi/src/plan.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <QPointF>
#include <QSizeF>
#include <cstddef>

namespace KWin::Facet
{

// What each of these means is in rust/placement/src/plan.rs.
struct Newcomer
{
    int rule; // as PlacementPolicy
    int usual;
    int type; // as WindowType
    bool child;
    bool picture;
    bool maximizable;
};

struct NewcomerParent
{
    bool special;
    bool currentDesktop;
    bool wallpaper;
};

enum class Way : int {
    Nowhere,
    Maximize,
    Smart,
    Random,
    Pointer,
    Parent,
    Center,
    Corner,
    Display,
    Picture,
};

struct PlacementPlan
{
    Way way;
    size_t parent;
    bool whole; // only whole pixels of the area count
};

extern "C" {
PlacementPlan facet_plan(const Newcomer &window, const NewcomerParent *parents, size_t len);
// Where the ways lead that need nothing but the size of the window. The corner is a Qt::Corner, or any other number for
// the usual one.
QPointF facet_plan_spot(Way way, const QSizeF &size, const RectF &area, int corner, int margin);
}

}
