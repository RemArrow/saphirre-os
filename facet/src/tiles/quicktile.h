/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include "tile.h"
#include "utils/common.h"
#include <kwin_export.h>

#include <array>

namespace KWin
{

class VirtualDesktop;
namespace Facet
{
struct QuickSplits;
}

class KWIN_EXPORT QuickRootTile : public Tile
{
    Q_OBJECT

public:
    QuickRootTile(TileManager *tiling, VirtualDesktop *desktop);
    ~QuickRootTile();

    Tile *tileForMode(QuickTileMode mode);
    Tile *tileForBorder(ElectricBorder border);

    qreal horizontalSplit() const;
    void setHorizontalSplit(qreal split);

    qreal verticalSplit() const;
    void setVerticalSplit(qreal split);

    Tile *tileForWindow(Window *window) const;

private:
    void relayoutToFit(int index);
    void applySplits(const Facet::QuickSplits &splits);
    void setSplit(bool horizontal, qreal split);
    void tryReset();

    bool m_relayouting = false;
    // Left, right, top, bottom, top left, top right, bottom left, bottom right
    std::array<Tile *, 8> m_tiles = {};
};

} // namespace KWin
