/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Notifications on their way, as rust/ffi/src/notice.rs offers them. Both files must say the same.
*/
#pragma once

#include "facet/slide.h"

namespace KWin::Facet
{
struct Notice
{
    bool isSliding; // in or out
    bool makesWay;
    // Only Rust looks at the rest.
    QPointF away;
    Pulled opacity, slide[2], way[2];
};
struct NoticeShown
{
    QPointF slide, way;
    double opacity;
};

extern "C" {
// How slowly everything moves, or 0 if nothing does
double facet_notice_pace(double factor);
// Whether one that moved from old to now slides there. If it moves already, it always does.
bool facet_notice_makes_way(const RectF &old, const RectF &now, bool moves);
Notice facet_notice_new();
void facet_notice_appear(Notice &notice, const QPointF &away, double pace);
void facet_notice_leave(Notice &notice, const QPointF &away, double pace);
void facet_notice_make_way(Notice &notice, const QPointF &from, const QPointF &to, double pace);
// By so many milliseconds
void facet_notice_advance(Notice &notice, int64_t slide, int64_t way);
bool facet_notice_finished(const Notice &notice);
NoticeShown facet_notice_shown(const Notice &notice, const QPointF &place);
// What has to be painted again of a window that covers area at its place
RectF facet_notice_damage(const Notice &notice, const RectF &area, const QPointF &place, const RectF &screen);
}
}
