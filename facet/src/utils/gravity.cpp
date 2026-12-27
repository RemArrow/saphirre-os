/*
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "utils/gravity.h"
#include "facet/toplevel.h"

namespace KWin
{

Gravity::Gravity()
    : m_kind(Center)
{
}

Gravity::Gravity(Kind kind)
    : m_kind(kind)
{
}

Gravity::operator Gravity::Kind() const
{
    return m_kind;
}

RectF Gravity::apply(const RectF &rect, const RectF &bounds) const
{
    return Facet::facet_gravity_apply(m_kind, rect, bounds);
}

} // namespace KWin
