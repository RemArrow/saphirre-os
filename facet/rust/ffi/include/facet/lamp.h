/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The magic lamp, as rust/ffi/src/lamp.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/quads.h"

#include <QPoint>

namespace KWin::Facet
{
struct LampSurroundings
{
    QPoint pointer;
    // The one with the icon, or empty
    RectF panel;
    bool panelHidden = false;
    RectF panelScreen;
    RectF windowScreen;
    // Only needed without a panel
    RectF iconScreen;
};
struct LampGoal
{
    Rect icon;
    // Top, bottom, left or right
    int side;
};

extern "C" {
LampGoal facet_lamp_aim(const Rect &window, const Rect &icon, const LampSurroundings &around);
void facet_lamp_bend(WindowQuad *quads, size_t len, const Rect &window, const LampGoal &goal, double progress);
}
}
