/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Popups, panels and the on-screen keyboard, as rust/ffi/src/shell.rs offers it. Both files must say the same.
    Edges are those of Qt::Edge, directions those of Qt::Orientation.
*/
#pragma once

#include "core/rect.h"

#include <QMarginsF>
#include <QPointF>
#include <QSizeF>

#include <cstdint>

namespace KWin::Facet
{

struct Positioner
{
    // The rectangle and the offset are in the parent's scale, the size is in the popup's own.
    Rect rect;
    QPointF offset;
    QSizeF size;
    double parentScale;
    double popupScale;
    uint32_t anchor;
    uint32_t gravity;
    uint32_t flip;
    uint32_t slide;
    uint32_t resize;
};
struct LayerPanel
{
    QSizeF size;
    QMarginsF margins;
    uint32_t anchor;
    double zone;
    uint32_t edge;
    RectF keyboard;
};

extern "C" {
RectF facet_popup_place(const Positioner &positioner, const RectF &bounds);
// Takes the panel's space from the work area. An empty result means that there is no room for it.
RectF facet_panel_place(const LayerPanel &panel, const Rect &output, Rect &workArea);
RectF facet_keyboard_place(const RectF &input, const RectF &area, const RectF &output);
RectF facet_suggestions_place(const QSizeF &size, const RectF &cursor, const RectF &screen);
}

}
