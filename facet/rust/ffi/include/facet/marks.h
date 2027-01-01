/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Drawing on the screen, as rust/ffi/src/marks.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <QVector2D>

namespace KWin::Facet
{
struct Marks;
enum class MarkPen { None, Free, Arrow };
enum class MarkNew { Nothing, Area, All };
struct MarkDrawn
{
    MarkNew what; // has to be drawn again
    Rect area;
    bool isTaken; // the finger belongs to this
    bool wasThere; // it came down for the second time
};

extern "C" {
Marks *facet_marks_new();
void facet_marks_free(Marks *marks);
// Which one the keys that are held choose
MarkPen facet_marks_pen(uint32_t held, uint32_t free, uint32_t arrow);
MarkDrawn facet_marks_mouse(Marks *marks, MarkPen pen, const QPointF &at, int width);
MarkDrawn facet_marks_down(Marks *marks, int finger, const QPointF &at, int width);
MarkDrawn facet_marks_motion(Marks *marks, int finger, const QPointF &at, int width);
MarkDrawn facet_marks_up(Marks *marks, int finger);
// No finger will be heard of again.
MarkDrawn facet_marks_cancel(Marks *marks);
void facet_marks_clear(Marks *marks);
// What is being drawn, or else the last one. Returns whether there was any.
bool facet_marks_clear_last(Marks *marks);
bool facet_marks_empty(const Marks *marks);
// More than a point where something has just begun
bool facet_marks_visible(const Marks *marks);
// Every line, in pixels
void facet_marks_lines(const Marks *marks, double scale, void *context, void (*take)(void *context, const QVector2D *line, size_t len));
}
}
