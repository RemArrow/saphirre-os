/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "quicktile.h"
#include "facet/tiles.h"
#include "tilemanager.h"
#include "virtualdesktops.h"

namespace KWin
{

QuickRootTile::QuickRootTile(TileManager *tiling, VirtualDesktop *desktop)
    : Tile(tiling, nullptr)
{
    m_desktop = desktop;
    setParent(tiling);
    setPadding(0.0);
    setRelativeGeometry(RectF(0, 0, 1, 1));
    setQuickTileMode(QuickTileFlag::None);

    for (int i = 0; i < int(m_tiles.size()); ++i) {
        RectF geometry;
        const int mode = Facet::facet_quick_initial(i, geometry);
        Tile *tile = createChildAt<Tile>(geometry, childCount());
        tile->setPadding(0.0);
        tile->setQuickTileMode(QuickTileMode(mode));
        m_tiles[i] = tile;

        connect(tile, &Tile::relativeGeometryChanged, this, [this, i]() {
            relayoutToFit(i);
        });
        connect(tile, &Tile::windowRemoved, this, &QuickRootTile::tryReset);
    }
}

QuickRootTile::~QuickRootTile()
{
}

void QuickRootTile::relayoutToFit(int index)
{
    if (m_relayouting) {
        return;
    }
    m_relayouting = true;
    applySplits(Facet::facet_quick_relayout(index, m_tiles[index]->relativeGeometry()));
    m_relayouting = false;
}

void QuickRootTile::applySplits(const Facet::QuickSplits &splits)
{
    if (splits.horizontal) {
        setHorizontalSplit(splits.x);
    }
    if (splits.vertical) {
        setVerticalSplit(splits.y);
    }
}

Tile *QuickRootTile::tileForMode(QuickTileMode mode)
{
    const int index = Facet::facet_quick_for_mode(mode.toInt());
    return index < 0 ? nullptr : m_tiles[index];
}

Tile *QuickRootTile::tileForBorder(ElectricBorder border)
{
    const int index = Facet::facet_quick_for_border(border);
    return index < 0 ? nullptr : m_tiles[index];
}

qreal QuickRootTile::horizontalSplit() const
{
    return m_tiles[0]->relativeGeometry().right(); // the left one
}

void QuickRootTile::setHorizontalSplit(qreal split)
{
    setSplit(true, split);
}

void QuickRootTile::setSplit(bool horizontal, qreal split)
{
    const qreal effectiveSplit = Facet::facet_quick_limit(split, minimumSize(), horizontal); // minimum size is the same for all tiles
    for (int i = 0; i < int(m_tiles.size()); ++i) {
        RectF geom = m_tiles[i]->relativeGeometry();
        if (Facet::facet_quick_adjust(i, geom, horizontal, effectiveSplit)) {
            m_tiles[i]->setRelativeGeometry(geom);
        }
    }
}

qreal QuickRootTile::verticalSplit() const
{
    return m_tiles[2]->relativeGeometry().bottom(); // the top one
}

void QuickRootTile::setVerticalSplit(qreal split)
{
    setSplit(false, split);
}

void QuickRootTile::tryReset()
{
    uint32_t occupied = 0;
    for (size_t i = 0; i < m_tiles.size(); ++i) {
        occupied |= uint32_t(!m_tiles[i]->windows().isEmpty()) << i;
    }
    applySplits(Facet::facet_quick_reset(occupied));
}

Tile *QuickRootTile::tileForWindow(Window *window) const
{
    for (Tile *tile : m_tiles) {
        if (tile->windows().contains(window)) {
            return tile;
        }
    }
    return nullptr;
}

} // namespace KWin

#include "moc_quicktile.cpp"
