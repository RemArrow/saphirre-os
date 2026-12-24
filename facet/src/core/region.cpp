/*
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// The regions themselves are in Rust, in rust/geometry. What is left here keeps the rectangles in a QList,
// so that copies of a region share them, and knows the Qt types.

#include "core/region.h"
#include "core/regionbridge.h"

#include <QDebug>

namespace KWin
{

Region::Region(const QRegion &region)
{
    const QSpan<const QRect> rects = region.rects();
    if (rects.size() > 1) {
        m_rects.reserve(rects.size());
        for (const QRect &rect : rects) {
            m_rects.append(Rect(rect));
        }
    }

    m_bounds = region.boundingRect();
}

Rect Region::boundingRect() const
{
    return m_bounds;
}

bool Region::isEmpty() const
{
    return m_bounds.isEmpty();
}

QSpan<const Rect> Region::rects() const
{
    if (isEmpty()) {
        return QSpan<const Rect>();
    }

    if (m_rects.isEmpty()) {
        return QSpan(&m_bounds, 1);
    } else {
        return QSpan(m_rects);
    }
}

bool Region::contains(const Rect &rect) const
{
    return Facet::facet_region_contains(RegionBridge::view(*this), rect);
}

bool Region::contains(const QPoint &point) const
{
    return Facet::facet_region_contains_point(RegionBridge::view(*this), point.x(), point.y());
}

bool Region::intersects(const Rect &rect) const
{
    return Facet::facet_region_intersects_rect(RegionBridge::view(*this), rect);
}

bool Region::intersects(const Region &other) const
{
    return Facet::facet_region_intersects(RegionBridge::view(*this), RegionBridge::view(other));
}

Region Region::grownBy(const QMargins &margins) const
{
    const Facet::Margins<int> by{margins.left(), margins.top(), margins.right(), margins.bottom()};
    return RegionBridge::take(Facet::facet_region_grown(RegionBridge::view(*this), by), *this, *this);
}

Region Region::united(const Region &other) const
{
    return RegionBridge::take(Facet::facet_region_united(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

Region Region::subtracted(const Region &other) const
{
    return RegionBridge::take(Facet::facet_region_subtracted(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

Region Region::xored(const Region &other) const
{
    return RegionBridge::take(Facet::facet_region_xored(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

Region Region::intersected(const Region &other) const
{
    return RegionBridge::take(Facet::facet_region_intersected(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

void Region::translate(const QPoint &offset)
{
    Facet::facet_region_translate(m_bounds, RegionBridge::rects(*this), m_rects.size(), offset.x(), offset.y());
}

Region Region::translated(const QPoint &offset) const
{
    Region result = *this;
    result.translate(offset);
    return result;
}

Region Region::fromSortedRects(const QList<Rect> &rects)
{
    Region result;
    result.m_bounds = Facet::facet_region_bounds_of(rects.constData(), rects.size());
    if (rects.size() > 1) {
        result.m_rects = rects;
    }
    return result;
}

Region Region::fromUnsortedRects(const QList<Rect> &rects)
{
    return RegionBridge::take<Region>(Facet::facet_region_from_unsorted_rects(rects.constData(), rects.size()));
}

Region Region::fromRectsSortedByY(const QList<Rect> &rects)
{
    return RegionBridge::take<Region>(Facet::facet_region_from_rects_sorted_by_y(rects.constData(), rects.size()));
}

RegionF Region::scaled(qreal xScale, qreal yScale) const
{
    return RegionBridge::take<RegionF>(Facet::facet_region_scaled(RegionBridge::view(*this), xScale, yScale));
}

Region Region::scaledAndRoundedOut(qreal xScale, qreal yScale) const
{
    return RegionBridge::take(Facet::facet_region_scaled_and_rounded_out(RegionBridge::view(*this), xScale, yScale), *this, *this);
}

Region::operator QRegion() const
{
    if (isEmpty()) {
        return QRegion();
    }

    if (m_rects.isEmpty()) {
        return QRegion(m_bounds);
    }

    QList<QRect> rects;
    rects.reserve(m_rects.size());
    for (const Rect &rect : m_rects) {
        rects.append(rect);
    }

    QRegion region;
    region.setRects(rects);
    return region;
}

RegionF::RegionF(const QRegion &region)
{
    const QSpan<const QRect> rects = region.rects();
    if (rects.size() > 1) {
        m_rects.reserve(rects.size());
        for (const QRect &rect : rects) {
            m_rects.append(RectF(rect));
        }
    }

    m_bounds = region.boundingRect();
}

RegionF::RegionF(const Region &region)
    : m_bounds(region.boundingRect())
{
    const QSpan<const Rect> rects = region.rects();
    if (rects.size() > 1) {
        m_rects = QList<RectF>(rects.begin(), rects.end());
    }
}

RectF RegionF::boundingRect() const
{
    return m_bounds;
}

bool RegionF::isEmpty() const
{
    return m_bounds.isEmpty();
}

QSpan<const RectF> RegionF::rects() const
{
    if (isEmpty()) {
        return QSpan<const RectF>();
    }

    if (m_rects.isEmpty()) {
        return QSpan(&m_bounds, 1);
    } else {
        return QSpan(m_rects);
    }
}

bool RegionF::contains(const RectF &rect) const
{
    return Facet::facet_regionf_contains(RegionBridge::view(*this), rect);
}

bool RegionF::contains(const QPointF &point) const
{
    return Facet::facet_regionf_contains_point(RegionBridge::view(*this), point.x(), point.y());
}

bool RegionF::intersects(const RectF &rect) const
{
    return Facet::facet_regionf_intersects_rect(RegionBridge::view(*this), rect);
}

bool RegionF::intersects(const RegionF &other) const
{
    return Facet::facet_regionf_intersects(RegionBridge::view(*this), RegionBridge::view(other));
}

RegionF RegionF::grownBy(const QMarginsF &margins) const
{
    const Facet::Margins<qreal> by{margins.left(), margins.top(), margins.right(), margins.bottom()};
    return RegionBridge::take(Facet::facet_regionf_grown(RegionBridge::view(*this), by), *this, *this);
}

RegionF RegionF::united(const RegionF &other) const
{
    return RegionBridge::take(Facet::facet_regionf_united(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

RegionF RegionF::subtracted(const RegionF &other) const
{
    return RegionBridge::take(Facet::facet_regionf_subtracted(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

RegionF RegionF::xored(const RegionF &other) const
{
    return RegionBridge::take(Facet::facet_regionf_xored(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

RegionF RegionF::intersected(const RegionF &other) const
{
    return RegionBridge::take(Facet::facet_regionf_intersected(RegionBridge::view(*this), RegionBridge::view(other)), *this, other);
}

void RegionF::translate(const QPointF &offset)
{
    Facet::facet_regionf_translate(m_bounds, RegionBridge::rects(*this), m_rects.size(), offset.x(), offset.y());
}

RegionF RegionF::translated(const QPointF &offset) const
{
    RegionF result = *this;
    result.translate(offset);
    return result;
}

RegionF RegionF::fromSortedRects(const QList<RectF> &rects)
{
    RegionF result;
    result.m_bounds = Facet::facet_regionf_bounds_of(rects.constData(), rects.size());
    if (rects.size() > 1) {
        result.m_rects = rects;
    }
    return result;
}

RegionF RegionF::fromUnsortedRects(const QList<RectF> &rects)
{
    return RegionBridge::take<RegionF>(Facet::facet_regionf_from_unsorted_rects(rects.constData(), rects.size()));
}

RegionF RegionF::fromRectsSortedByY(const QList<RectF> &rects)
{
    return RegionBridge::take<RegionF>(Facet::facet_regionf_from_rects_sorted_by_y(rects.constData(), rects.size()));
}

void RegionF::scale(qreal xScale, qreal yScale)
{
    Facet::facet_regionf_scale(m_bounds, RegionBridge::rects(*this), m_rects.size(), xScale, yScale);
}

RegionF RegionF::scaled(qreal xScale, qreal yScale) const
{
    RegionF result = *this;
    result.scale(xScale, yScale);
    return result;
}

Region RegionF::rounded() const
{
    return RegionBridge::take<Region>(Facet::facet_regionf_rounded(RegionBridge::view(*this), Facet::Rounding::Nearest));
}

Region RegionF::roundedIn() const
{
    return RegionBridge::take<Region>(Facet::facet_regionf_rounded(RegionBridge::view(*this), Facet::Rounding::In));
}

Region RegionF::roundedOut() const
{
    return RegionBridge::take<Region>(Facet::facet_regionf_rounded(RegionBridge::view(*this), Facet::Rounding::Out));
}

QDebug operator<<(QDebug debug, const Region &region)
{
    QDebugStateSaver saver(debug);
    debug.nospace();

    debug << "KWin::Region(";
    if (region.isEmpty()) {
        debug << "empty";
    } else {
        const QSpan<const Rect> rects = region.rects();
        debug << "size=" << rects.size();
        debug << ", bounds=" << region.boundingRect();
        if (rects.size() > 1) {
            debug << " - [";
            for (qsizetype i = 0; i < rects.size(); ++i) {
                if (i != 0) {
                    debug << ", ";
                }
                debug << rects[i];
            }
            debug << "]";
        }
    }
    debug << ")";

    return debug;
}

QDebug operator<<(QDebug debug, const RegionF &region)
{
    QDebugStateSaver saver(debug);
    debug.nospace();

    debug << "KWin::RegionF(";
    if (region.isEmpty()) {
        debug << "empty";
    } else {
        const QSpan<const RectF> rects = region.rects();
        debug << "size=" << rects.size();
        debug << ", bounds=" << region.boundingRect();
        if (rects.size() > 1) {
            debug << " - [";
            for (qsizetype i = 0; i < rects.size(); ++i) {
                if (i != 0) {
                    debug << ", ";
                }
                debug << rects[i];
            }
            debug << "]";
        }
    }
    debug << ")";

    return debug;
}

QDataStream &operator>>(QDataStream &stream, Region &region)
{
    int boxCount = 0;
    stream >> boxCount;

    QList<Rect> rects;
    rects.reserve(boxCount);
    for (int i = 0; i < boxCount; ++i) {
        Rect box;
        stream >> box;
        rects.append(box);
    }

    region = Region::fromSortedRects(rects);
    return stream;
}

QDataStream &operator<<(QDataStream &stream, const Region &region)
{
    const QSpan<const Rect> rects = region.rects();

    stream << int(rects.size());
    for (const Rect &rect : rects) {
        stream << rect;
    }

    return stream;
}

QDataStream &operator>>(QDataStream &stream, RegionF &region)
{
    int boxCount = 0;
    stream >> boxCount;

    QList<RectF> rects;
    rects.reserve(boxCount);
    for (int i = 0; i < boxCount; ++i) {
        RectF box;
        stream >> box;
        rects.append(box);
    }

    region = RegionF::fromSortedRects(rects);
    return stream;
}

QDataStream &operator<<(QDataStream &stream, const RegionF &region)
{
    const QSpan<const RectF> rects = region.rects();

    stream << int(rects.size());
    for (const RectF &rect : rects) {
        stream << rect;
    }

    return stream;
}

} // namespace KWin
