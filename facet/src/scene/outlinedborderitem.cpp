/*
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "scene/outlinedborderitem.h"
#include "facet/scene.h"

namespace KWin
{

OutlinedBorderItem::OutlinedBorderItem(const RectF &innerRect, const BorderOutline &outline, Item *parent)
    : Item(parent)
    , m_innerRect(innerRect)
    , m_outline(outline)
{
    setGeometry(m_outline.inflate(m_innerRect));
}

RectF OutlinedBorderItem::innerRect() const
{
    return m_innerRect;
}

void OutlinedBorderItem::setInnerRect(const RectF &rect)
{
    if (m_innerRect != rect) {
        m_innerRect = rect;
        setGeometry(m_outline.inflate(m_innerRect));
        discardQuads();
    }
}

BorderOutline OutlinedBorderItem::outline() const
{
    return m_outline;
}

void OutlinedBorderItem::setOutline(const BorderOutline &outline)
{
    if (m_outline != outline) {
        m_outline = outline;
        setGeometry(m_outline.inflate(m_innerRect));
        discardQuads();
        scheduleSceneRepaint(boundingRect());
    }
}

WindowQuadList OutlinedBorderItem::buildQuads(ItemRenderer *renderer) const
{
    if (m_innerRect.isEmpty()) {
        return WindowQuadList();
    }

    const BorderRadius radius = m_outline.radius();
    const double radii[] = {radius.topLeft(), radius.topRight(), radius.bottomRight(), radius.bottomLeft()};

    WindowQuadList quads;
    quads.resize(8);
    quads.resize(Facet::facet_scene_outline(size(), m_outline.thickness(), radii, quads.data()));
    return quads;
}

} // namespace KWin

#include "moc_outlinedborderitem.cpp"
