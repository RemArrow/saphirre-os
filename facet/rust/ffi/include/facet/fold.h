/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    As rust/ffi/src/fold.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/quads.h"

namespace KWin::Facet
{
struct Glide
{
    int edge;
    double angle[2], distance[2], opacity[2];
};
struct Popup
{
    double x, y, opacity;
};

extern "C" {
double facet_glide(WindowQuad *quads, size_t len, const RectF &rect, const QPointF &size, const Glide &glide, double t);
void facet_sheet(WindowQuad *quads, size_t len, const RectF &rect, const RectF &window, int parent, double t);
double facet_fall(WindowQuad *quads, size_t len, const QPointF &size, double progress);
int facet_popup_offset(int edge, const RectF &screen, const RectF &window, int offset);
RectF facet_popup_area(int edge, const RectF &screen, const RectF &window, int offset);
Popup facet_popup_slide(int edge, const RectF &window, int length, int defaultLength, double t);
}
}
