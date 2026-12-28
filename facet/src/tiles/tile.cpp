/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "tile.h"
#include "core/output.h"
#include "effect/globals.h"
#include "facet/tiles.h"
#include "tilemanager.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"

#include <QJSEngine>

namespace KWin
{

Tile::Tile(TileManager *tiling, Tile *parent)
    : QObject(parent)
    , m_parentTile(parent)
    , m_tiling(tiling)
{
    QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);

    if (m_parentTile) {
        m_padding = m_parentTile->padding();
        m_minimumSize = m_parentTile->m_minimumSize;
        m_desktop = m_parentTile->desktop();
    }
    connect(Workspace::self(), &Workspace::configChanged, this, &Tile::windowGeometryChanged);
    connect(Workspace::self(), &Workspace::windowRemoved, this, &Tile::unmanage);
}

Tile::~Tile()
{
    for (auto *t : std::as_const(m_children)) {
        // Prevents access upon child tiles destruction
        t->m_parentTile = nullptr;
    }
    if (m_parentTile) {
        m_parentTile->removeChild(this);
    }

    if (m_tiling->tearingDown()) {
        return;
    }

    // TODO: Look for alternative designs to evacuate windows from removed tiles.
    handWindowsOn();
}

void Tile::handWindowsOn()
{
    const auto windows = m_windows;
    for (Window *window : windows) {
        const RootTile *root = m_quickTileMode == QuickTileFlag::Custom ? m_tiling->rootTile(m_desktop) : nullptr;
        Tile *tile = root ? root->pick(window->moveResizeGeometry().center()) : nullptr;
        unmanage(window);
        if (tile) {
            tile->manage(window);
        }
    }
}

void Tile::resizeWindows()
{
    // Only if we are the currently managing tile for these windows
    if (!isActive()) {
        return;
    }
    // A copy, because a script that hears of it can take windows away.
    const auto windows = m_windows;
    for (Window *window : windows) {
        if (m_windows.contains(window)) {
            window->moveResize(windowGeometry());
        }
    }
}

VirtualDesktop *Tile::desktop() const
{
    return m_desktop;
}

bool Tile::isActive() const
{
    return m_desktop == VirtualDesktopManager::self()->currentDesktop(m_tiling->output());
}

bool Tile::supportsResizeGravity(Gravity gravity)
{
    return Facet::facet_tile_supports(m_relativeGeometry, gravity, !m_parentTile, -1);
}

void Tile::setGeometryFromWindow(const RectF &geom)
{
    setRelativeGeometry(Facet::facet_tile_relative(geom, m_tiling->output()->geometryF(), m_padding));
}

void Tile::setGeometryFromAbsolute(const RectF &geom)
{
    setRelativeGeometry(Facet::facet_tile_relative(geom, m_tiling->output()->geometryF(), 0));
}

void Tile::setRelativeGeometry(const RectF &geom)
{
    const RectF constrainedGeom = Facet::facet_tile_constrain(geom, m_minimumSize);

    if (m_relativeGeometry == constrainedGeom) {
        return;
    }

    m_relativeGeometry = constrainedGeom;

    Q_EMIT relativeGeometryChanged();
    Q_EMIT absoluteGeometryChanged();
    Q_EMIT windowGeometryChanged();

    resizeWindows();
}

RectF Tile::relativeGeometry() const
{
    return m_relativeGeometry;
}

RectF Tile::absoluteGeometry() const
{
    return Facet::facet_tile_absolute(m_relativeGeometry, workspace()->clientArea(MaximizeArea, m_tiling->output()), false);
}

RectF Tile::absoluteGeometryInScreen() const
{
    return Facet::facet_tile_absolute(m_relativeGeometry, workspace()->clientArea(MaximizeArea, m_tiling->output()), true);
}

RectF Tile::windowGeometry() const
{
    // Half the padding between tiles, all of it at the edges of the screen
    LogicalOutput *output = m_tiling->output();
    return Facet::facet_tile_window(m_relativeGeometry, workspace()->clientArea(MaximizeArea, output), output->geometryF(), m_padding);
}

RectF Tile::maximizedWindowGeometry() const
{
    const auto geom = absoluteGeometry();
    return geom.intersected(m_tiling->output()->geometryF());
}

Qt::Edges Tile::anchors() const
{
    return Qt::Edges(Facet::facet_tile_anchors(m_relativeGeometry, m_padding));
}

bool Tile::isRoot() const
{
    return !m_parentTile;
}

bool Tile::isLayout() const
{
    // Items with a single child are not allowed, unless the root which is *always* layout
    return m_children.count() > 0 || !m_parentTile;
}

bool Tile::canBeRemoved() const
{
    // The root tile can *never* be removed
    return m_parentTile;
}

qreal Tile::padding() const
{
    // Assume padding is all the same
    return m_padding;
}

void Tile::setPadding(qreal padding)
{
    if (m_padding == padding) {
        return;
    }

    m_padding = padding;

    const auto children = m_children;
    for (Tile *child : children) {
        child->setPadding(padding);
    }
    resizeWindows();

    Q_EMIT paddingChanged(padding);
    Q_EMIT windowGeometryChanged();
}

QSizeF Tile::minimumSize() const
{
    return m_minimumSize;
}

void Tile::setMinimumSize(const QSizeF &size)
{
    const QSizeF clampedSize(std::clamp(size.width(), 0.0, 1.0), std::clamp(size.height(), 0.0, 1.0));
    if (m_minimumSize == clampedSize) {
        return;
    }

    m_minimumSize = clampedSize;

    setRelativeGeometry(m_relativeGeometry);
    Q_EMIT minimumSizeChanged(clampedSize);
}

QuickTileMode Tile::quickTileMode() const
{
    return m_quickTileMode;
}

void Tile::setQuickTileMode(QuickTileMode mode)
{
    m_quickTileMode = mode;
}

Tile *Tile::rootTile() const
{
    const Tile *tile = this;
    while (tile->m_parentTile) {
        tile = tile->m_parentTile;
    }
    return const_cast<Tile *>(tile);
}

void Tile::resizeFromGravity(Gravity gravity, int x_root, int y_root)
{
    if (!m_parentTile) {
        return;
    }
    setRelativeGeometry(Facet::facet_tile_drag(m_relativeGeometry, m_tiling->output()->geometryF(), m_padding, gravity, x_root, y_root));
}

void Tile::resizeByPixels(qreal delta, Qt::Edge edge)
{
    if (!m_parentTile) {
        return;
    }
    setRelativeGeometry(Facet::facet_tile_resize(m_relativeGeometry, m_tiling->output()->geometryF(), delta, edge));
}

bool Tile::manage(Window *window)
{
    // A script can still have a window that has gone. Nobody would tell the tile when that is freed.
    if (!window || window->isDeleted() || !window->isResizable() || window->isAppletPopup()) {
        return false;
    }

    if (m_windows.contains(window)) {
        return true;
    }

    // If the window is not on the same tile's desktop
    // it can't be added
    if (!window->isOnDesktop(m_desktop)) {
        return false;
    }

    // There can be only one window owner per root tile, so make it forget
    // if anybody else had the association
    bool evacuated = false;
    const auto evacuate = [&evacuated, window](Tile *tile) {
        if (tile->remove(window)) {
            evacuated = true;
        }
    };

    const auto outputs = workspace()->outputs();
    for (LogicalOutput *output : outputs) {
        if (TileManager *manager = workspace()->tileManager(output)) {
            for (Tile *root : {static_cast<Tile *>(manager->rootTile(m_desktop)), static_cast<Tile *>(manager->quickRootTile(m_desktop))}) {
                if (root) {
                    root->visitDescendants(evacuate);
                }
            }
        }
    }

    add(window);

    // We can actually manage the window geometry if our desktop is current
    // or if our desktop is the only desktop the window is in
    if (isActive()) {
        window->requestTile(this);
    } else if (evacuated) {
        window->requestTile(nullptr);
    }

    return true;
}

bool Tile::unmanage(Window *window)
{
    if (!remove(window)) {
        return false;
    }

    if (window->requestedTile() == this) {
        window->requestTile(nullptr);
    }
    return true;
}

void Tile::forget(Window *window)
{
    if (remove(window)) {
        window->forgetTile(this);
    }
}

void Tile::add(Window *window)
{
    Q_ASSERT(!m_windows.contains(window));
    m_windows.append(window);

    Q_EMIT windowAdded(window);
    Q_EMIT windowsChanged();
}

bool Tile::remove(Window *window)
{
    if (!m_windows.removeOne(window)) {
        return false;
    }

    Q_EMIT windowRemoved(window);
    Q_EMIT windowsChanged();
    return true;
}

QList<KWin::Window *> Tile::windows() const
{
    return m_windows;
}

void Tile::insertChild(int position, Tile *item)
{
    Q_ASSERT(position >= 0);
    const bool wasEmpty = m_children.isEmpty();
    item->setParent(this);

    m_children.insert(std::clamp<qsizetype>(position, 0, m_children.length()), item);

    if (wasEmpty) {
        Q_EMIT isLayoutChanged(true);
        handWindowsOn();
    }

    Q_EMIT childTilesChanged();
}

void Tile::destroyChild(Tile *tile)
{
    removeChild(tile);
    delete tile;
}

void Tile::removeChild(Tile *child)
{
    const bool wasEmpty = m_children.isEmpty();
    const int idx = m_children.indexOf(child);
    m_children.removeAll(child);
    if (m_children.isEmpty() && !wasEmpty) {
        Q_EMIT isLayoutChanged(false);
    }
    if (idx > -1) {
        for (int i = idx; i < m_children.count(); ++i) {
            Q_EMIT m_children[i]->rowChanged(i);
        }
    }
    Q_EMIT childTilesChanged();
}

QList<Tile *> Tile::childTiles() const
{
    return m_children;
}

Tile *Tile::childTile(int row)
{
    return m_children.value(row);
}

int Tile::childCount() const
{
    return m_children.count();
}

QList<Tile *> Tile::descendants() const
{
    QList<Tile *> tiles;
    for (auto *t : std::as_const(m_children)) {
        tiles << t << t->descendants();
    }
    return tiles;
}

Tile *Tile::parentTile() const
{
    return m_parentTile;
}

void Tile::visitDescendants(std::function<void(Tile *child)> callback)
{
    callback(this);
    // A copy, because a script that hears of it can split or remove tiles.
    const auto children = m_children;
    for (Tile *child : children) {
        child->visitDescendants(callback);
    }
}

TileManager *Tile::manager() const
{
    return m_tiling;
}

int Tile::row() const
{
    return m_parentTile ? m_parentTile->m_children.indexOf(this) : -1;
}

Tile *Tile::nextSibling() const
{
    return m_parentTile ? m_parentTile->childTile(row() + 1) : nullptr;
}

Tile *Tile::previousSibling() const
{
    return m_parentTile ? m_parentTile->childTile(row() - 1) : nullptr;
}

} // namespace KWin

#include "moc_tile.cpp"
