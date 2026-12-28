/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "customtile.h"
#include "core/output.h"
#include "effect/globals.h"
#include "facet/tiles.h"
#include "tilemanager.h"
#include "window.h"

#include <QScopedValueRollback>

namespace KWin
{

static Facet::TileLayout layoutOf(const CustomTile *tile)
{
    return tile ? Facet::TileLayout{tile->relativeGeometry(), int(tile->layoutDirection()), tile->childCount()} : Facet::TileLayout{};
}

// None for a tile that has been removed. A script can still have it, but there is no root above it.
static TileModel *modelOf(const CustomTile *tile)
{
    const auto *root = qobject_cast<RootTile *>(tile->rootTile());
    return root ? root->model() : nullptr;
}

QDebug operator<<(QDebug debug, const CustomTile *tile)
{
    QDebugStateSaver saver(debug);
    debug.nospace();
    if (tile) {
        debug << tile->metaObject()->className() << '(' << static_cast<const void *>(tile);
        debug << tile->relativeGeometry() << tile->layoutDirection();
        debug << ')';
    } else {
        debug << "Tile(0x0)";
    }
    return debug;
}

CustomTile::CustomTile(TileManager *tiling, CustomTile *parentItem)
    : Tile(tiling, parentItem)
{
    setQuickTileMode(QuickTileFlag::Custom);
    m_geometryLock = true;
}

CustomTile *CustomTile::createChildAt(const RectF &relativeGeometry, LayoutDirection layoutDirection, int position)
{
    CustomTile *tile = new CustomTile(manager(), this);
    connect(tile, &CustomTile::layoutModified, this, &CustomTile::layoutModified);
    tile->setRelativeGeometry(relativeGeometry);
    tile->setLayoutDirection(layoutDirection);
    TileModel *model = modelOf(this);
    model->beginInsertTile(tile, position);
    insertChild(position, tile);
    model->endInsertTile();
    return tile;
}

void CustomTile::setRelativeGeometry(const RectF &geom)
{
    auto *parentT = static_cast<CustomTile *>(parentTile());
    auto resize = Facet::facet_tile_begin(relativeGeometry(), geom, minimumSize(), layoutOf(parentT), m_geometryLock);
    if (!resize.allowed) {
        return;
    }

    if (resize.neighbours) {
        QScopedValueRollback<bool> geometryLock(m_geometryLock, true);
        for (int edge = 0; (edge = Facet::facet_tile_next(resize, relativeGeometry(), edge));) {
            Tile *tile = nextTileAt(Qt::Edge(edge));
            if (!tile) {
                Facet::facet_tile_accept(resize, edge, nullptr);
                continue;
            }
            RectF tileGeom = tile->relativeGeometry();
            if (!Facet::facet_tile_offer(resize, edge, tileGeom, tile->minimumSize())) {
                return;
            }
            tile->setRelativeGeometry(tileGeom);
            // Its geometry may not be what we asked for, because of its own limits
            tileGeom = tile->relativeGeometry();
            Facet::facet_tile_accept(resize, edge, &tileGeom);
        }
    }

    // Resize all the children to fit in the new size, and make sure that the first and the last fill it
    const RectF finalGeom = resize.rect;
    const int direction = int(layoutDirection());
    const auto childrenT = childTiles();
    for (auto t : childrenT) {
        t->setRelativeGeometry(Facet::facet_tile_fit(t->relativeGeometry(), finalGeom, direction));
    }
    if (!childrenT.isEmpty()) {
        for (bool first : {true, false}) {
            Tile *child = first ? childrenT.first() : childrenT.last();
            RectF childGeom = child->relativeGeometry();
            if (Facet::facet_tile_stretch(childGeom, finalGeom, direction, first, m_geometryLock)) {
                child->setRelativeGeometry(childGeom);
            }
        }
    }

    Tile::setRelativeGeometry(finalGeom);
    if (parentT) {
        Q_EMIT parentT->layoutModified();
    }
    m_geometryLock = false;
}

bool CustomTile::supportsResizeGravity(KWin::Gravity gravity)
{
    return Facet::facet_tile_supports(relativeGeometry(), gravity, isRoot(), int(layoutDirection()));
}

QList<CustomTile *> CustomTile::split(KWin::Tile::LayoutDirection newDirection)
{
    if (!modelOf(this)) {
        return {};
    }
    auto *parentT = static_cast<CustomTile *>(parentTile());
    const RectF last = childTiles().isEmpty() ? relativeGeometry() : childTiles().last()->relativeGeometry();
    const auto plan = Facet::facet_tile_split(relativeGeometry(), layoutOf(parentT), last, int(newDirection));

    setLayoutDirection(newDirection);
    if (plan.sibling) {
        // Add a new cell to the current layout
        parentT->setLayoutDirection(newDirection);
        if (plan.pair) {
            Tile::setRelativeGeometry(plan.first);
        }
        return {this, parentT->createChildAt(plan.second, layoutDirection(), row() + 1)};
    }
    // Do a new layout and put one floating tile or two cells inside
    QList<CustomTile *> splitTiles;
    if (plan.pair) {
        splitTiles << createChildAt(plan.first, newDirection, childCount());
    }
    splitTiles << createChildAt(plan.second, newDirection, childCount());
    return splitTiles;
}

void CustomTile::moveByPixels(const QPointF &delta)
{
    RectF geom = relativeGeometry();
    const int direction = layoutOf(static_cast<CustomTile *>(parentTile())).direction;
    if (Facet::facet_tile_move(geom, direction, QSizeF(manager()->output()->geometry().size()), delta.x(), delta.y())) {
        setRelativeGeometry(geom);
    }
}

void CustomTile::remove()
{
    auto *parentT = static_cast<CustomTile *>(parentTile());
    TileModel *model = modelOf(this);
    if (!parentT || !model) {
        return;
    }

    auto *prev = previousSibling();
    auto *next = nextSibling();

    model->beginRemoveTile(this);
    parentT->removeChild(this);
    m_parentTile = nullptr;
    model->endRemoveTile();
    manager()->tileRemoved(this);

    // The neighbours fill the hole, each half of it if there are two
    const auto grow = [&](Tile *tile, bool before) {
        if (!tile) {
            return;
        }
        RectF geom = tile->relativeGeometry();
        if (Facet::facet_tile_fill(relativeGeometry(), int(parentT->layoutDirection()), before, prev && next, geom)) {
            tile->setRelativeGeometry(geom);
        }
    };
    grow(prev, true);
    grow(next, false);

    // On linear layouts remove the last one and promote the layout as leaf
    if (!parentT->isRoot() && parentT->childCount() == 1 && parentT->layoutDirection() != Tile::LayoutDirection::Floating) {
        auto *lastTile = static_cast<CustomTile *>(parentT->childTile(0));
        if (lastTile->childCount() == 0) {
            lastTile->remove();
        }
    }

    const auto windows = std::exchange(m_windows, {});
    for (Window *window : windows) {
        Tile *tile = m_tiling->rootTile(m_desktop)->pick(window->moveResizeGeometry().center());
        if (tile) {
            tile->manage(window);
        }
    }

    deleteLater(); // not using "delete this" because QQmlEngine will crash
}

CustomTile *CustomTile::nextTileAt(Qt::Edge edge) const
{
    // TODO: implement geometry base searching for floating?
    auto *parentT = static_cast<CustomTile *>(parentTile());
    if (!parentT) {
        return nullptr;
    }
    const int index = Facet::facet_tile_neighbour(row(), parentT->childCount(), int(parentT->layoutDirection()), edge);
    return index < 0 ? parentT->nextTileAt(edge) : static_cast<CustomTile *>(parentT->childTile(index));
}

CustomTile *CustomTile::nextNonLayoutTileAt(Qt::Edge edge) const
{
    auto tile = nextTileAt(edge);
    // Loop through the tiles until we find a child tile that is not a layout
    while (tile && tile->isLayout()) {
        tile = qobject_cast<CustomTile *>(tile->childTiles().first());
    }
    return tile;
}

void CustomTile::setLayoutDirection(Tile::LayoutDirection dir)
{
    if (m_layoutDirection == dir) {
        return;
    }

    m_layoutDirection = dir;
    Q_EMIT layoutDirectionChanged(dir);
}

Tile::LayoutDirection CustomTile::layoutDirection() const
{
    return m_layoutDirection;
}

RootTile::RootTile(TileManager *tiling, VirtualDesktop *desktop)
    : CustomTile(tiling, nullptr)
    , m_tileModel(new TileModel(this))
{
    m_desktop = desktop;
    setParent(tiling);
    setRelativeGeometry({0, 0, 1, 1});
}

Tile *RootTile::tileForWindow(Window *window)
{
    for (Tile *tile : QList<Tile *>{this} + descendants()) {
        if (tile->windows().contains(window)) {
            return tile;
        }
    }
    return nullptr;
}

TileModel *RootTile::model() const
{
    return m_tileModel.get();
}

Tile *RootTile::pick(const QPointF &point) const
{
    const auto tiles = descendants();
    QList<Facet::TileCandidate> candidates;
    candidates.reserve(tiles.size());
    for (const Tile *tile : tiles) {
        candidates.append({tile->absoluteGeometry(), tile->isLayout()});
    }
    const auto index = Facet::facet_tile_pick(candidates.constData(), candidates.size(), point.x(), point.y(), m_tiling->output()->geometryF().width());
    return index < 0 ? nullptr : tiles[index];
}

Tile *RootTile::pick(qreal x, qreal y) const
{
    return pick(QPointF(x, y));
}

} // namespace KWin

#include "moc_customtile.cpp"
