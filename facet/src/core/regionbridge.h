/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include "core/region.h"
#include "facet/region.h"

namespace KWin
{

/**
 * Hands regions to Rust and takes them back. Regions stay in a QList, so that their copies share the rectangles.
 */
struct RegionBridge
{
    template<typename T>
    static auto view(const T &region)
    {
        return Facet::RawRegion{region.m_bounds, region.m_rects.constData(), size_t(region.m_rects.size())};
    }

    // For changing them in place. Asking an empty list for its data would allocate.
    template<typename T>
    static auto rects(T &region)
    {
        return region.m_rects.isEmpty() ? nullptr : region.m_rects.data();
    }

    template<typename T, typename R>
    static T take(const Facet::RawAnswer<R> &answer, const T &left = T(), const T &right = T())
    {
        switch (answer.kind) {
        case Facet::Kind::Empty:
            break;
        case Facet::Kind::Left:
            return left;
        case Facet::Kind::Right:
            return right;
        case Facet::Kind::One:
            return T(answer.bounds);
        case Facet::Kind::Many: {
            T result;
            result.m_rects = QList<R>(answer.rects, answer.rects + answer.len);
            result.m_bounds = answer.bounds;
            return result;
        }
        }
        return T();
    }
};

}
