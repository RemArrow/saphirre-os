/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Windows that step back, as rust/ffi/src/aside.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

namespace KWin::Facet
{
struct DimKind
{
    bool isActive;
    bool isRelated; // to the active one
    bool isPanel;
    bool isDesktop;
    bool isAbove;
    bool isFullScreen;
    bool isExtra; // menus, tooltips and keyboards
    bool isUnmanaged; // by X11 programs themselves
    bool isUsual; // normal windows, dialogs and toolboxes
};
struct Dimmed
{
    bool panels, desktop, above, fullScreen, byGroup;
};
enum class Highlight { Shown, Faint, Back };
struct HighlightFade
{
    double from, to;
};

// Screens on the way to being off, and back
enum class ScreenLight { On, TurnsOff, Off, TurnsOn };
struct ScreenLook
{
    double opacity, brightness;
};
// The glow at an edge of the screen: where its ends go, and what is between them
struct Glow
{
    QPoint first;
    Rect between;
    QPoint last;
};

extern "C" {
bool facet_dim(const DimKind &window, const Dimmed &dimmed);
// How dark it stays while it disappears, or less than 0. How far it was turning dark is also less than 0 if it wasn't.
double facet_dim_last(const DimKind &window, const Dimmed &dimmed, double turning, double strength);
// How bright and colorful it is. How far an effect is in getting the whole screen is less than 0 if it isn't on its way.
double facet_dim_brightness(double strength, double turning, bool hasWholeScreen);

Highlight facet_highlight(bool isWanted, bool isVisible);
HighlightFade facet_highlight_fade(Highlight highlight, bool isWanted, bool isHidden, double faint);

// After the change is over
ScreenLight facet_screen_light_next(ScreenLight light);
ScreenLook facet_screen_light_look(ScreenLight light, double progress, double opacity);
// An upright edge is at the left or the right, a far one at the right or below.
Glow facet_glow(const QSize &size, bool isUpright, bool isFar, const QSize &first, const QSize &last, const QSize &between);

// Where small pictures of windows go, one above the other
void facet_thumbnails(const QSizeF *windows, size_t len, const RectF &area, int maxWidth, int spacing, Rect *places);
}
}
