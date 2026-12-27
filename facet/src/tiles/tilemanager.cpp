/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Marco Martin <mart@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "tilemanager.h"
#include "core/backendoutput.h"
#include "facet/savedtiles.h"
#include "quicktile.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"

#include <KConfigGroup>
#include <KLocalizedString>
#include <KSharedConfig>

#include <QJSEngine>
#include <QTimer>

#include <span>

namespace KWin
{

QDebug operator<<(QDebug debug, const TileManager *tileManager)
{
    if (tileManager) {
        QList<Tile *> tiles({tileManager->rootTile(VirtualDesktopManager::self()->currentDesktop(tileManager->output()))});
        QList<Tile *> tilePath;
        QString indent(QStringLiteral("|-"));
        debug << tileManager->metaObject()->className() << '(' << static_cast<const void *>(tileManager) << ')' << '\n';
        while (!tiles.isEmpty()) {
            auto *tile = tiles.last();
            tiles.pop_back();
            debug << indent << qobject_cast<CustomTile *>(tile) << '\n';
            if (tile->childCount() > 0) {
                tiles.append(tile->childTiles());
                tilePath.append(tile->childTiles().first());
                indent.prepend(QStringLiteral("| "));
            }
            if (!tilePath.isEmpty() && tile == tilePath.last()) {
                tilePath.pop_back();
                indent.remove(0, 2);
            }
        }

    } else {
        debug << "Tile(0x0)";
    }
    return debug;
}

TileManager::TileManager(LogicalOutput *parent)
    : QObject(parent)
    , m_output(parent)
{
    QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);

    m_saveTimer = std::make_unique<QTimer>(this);
    m_saveTimer->setSingleShot(true);
    m_saveTimer->setInterval(2000);
    connect(m_saveTimer.get(), &QTimer::timeout, this, &TileManager::saveSettings);

    auto addDesktop = [this](VirtualDesktop *desk) {
        RootTile *rootTile = new RootTile(this, desk);
        m_rootTiles[desk] = rootTile;
        m_quickRootTiles[desk] = new QuickRootTile(this, desk);

        rootTile->setRelativeGeometry(RectF(0, 0, 1, 1));
        connect(rootTile, &CustomTile::paddingChanged, m_saveTimer.get(), static_cast<void (QTimer::*)()>(&QTimer::start));
        connect(rootTile, &CustomTile::layoutModified, m_saveTimer.get(), static_cast<void (QTimer::*)()>(&QTimer::start));

        readSettings(rootTile);
    };

    for (VirtualDesktop *desk : VirtualDesktopManager::self()->desktops()) {
        addDesktop(desk);
    }

    connect(VirtualDesktopManager::self(), &VirtualDesktopManager::desktopAdded, this, addDesktop);
    connect(VirtualDesktopManager::self(), &VirtualDesktopManager::desktopRemoved,
            this, [this](VirtualDesktop *desk) {
        delete m_rootTiles.take(desk);
        delete m_quickRootTiles.take(desk);
    });
    connect(VirtualDesktopManager::self(), &VirtualDesktopManager::currentChanged,
            this, [this](VirtualDesktop *oldDesk, VirtualDesktop *newDesk, LogicalOutput *output) {
        if (output != m_output) {
            return;
        }
        Q_EMIT rootTileChanged(rootTile());
        Q_EMIT modelChanged(model());
    });
}

TileManager::~TileManager()
{
    m_tearingDown = true;
}

bool TileManager::tearingDown() const
{
    return m_tearingDown;
}

LogicalOutput *TileManager::output() const
{
    return m_output;
}

Tile *TileManager::bestTileForPosition(qreal x, qreal y)
{
    return rootTile()->pick(QPointF(x, y));
}

RootTile *TileManager::rootTile(VirtualDesktop *desktop) const
{
    return m_rootTiles.value(desktop);
}

RootTile *TileManager::rootTile() const
{
    return m_rootTiles.value(VirtualDesktopManager::self()->currentDesktop(m_output));
}

QuickRootTile *TileManager::quickRootTile() const
{
    return m_quickRootTiles.value(VirtualDesktopManager::self()->currentDesktop(m_output));
}

QuickRootTile *TileManager::quickRootTile(VirtualDesktop *desktop) const
{
    return m_quickRootTiles.value(desktop);
}

Tile *TileManager::quickTile(QuickTileMode mode) const
{
    return quickRootTile()->tileForMode(mode);
}

TileModel *TileManager::model() const
{
    return rootTile()->model();
}

Tile *TileManager::tileForWindow(Window *window, VirtualDesktop *desktop)
{
    if (!window || !desktop) {
        return nullptr;
    }
    Q_ASSERT(m_rootTiles.contains(desktop));
    Q_ASSERT(m_quickRootTiles.contains(desktop));

    Tile *owner = m_quickRootTiles[desktop]->tileForWindow(window);
    if (owner) {
        return owner;
    }
    return m_rootTiles[desktop]->tileForWindow(window);
}

void TileManager::forgetWindow(Window *window, VirtualDesktop *desktop)
{
    if (!window) {
        return;
    }

    if (desktop) {
        Tile *owner = tileForWindow(window, desktop);
        if (owner) {
            owner->forget(window);
        }
        return;
    }

    const QList<VirtualDesktop *> desktops = VirtualDesktopManager::self()->desktops();
    for (VirtualDesktop *desk : desktops) {
        Tile *owner = tileForWindow(window, desk);
        if (owner) {
            owner->forget(window);
        }
    }
}

// Fills a layout with the tiles that the settings have for it.
static void restoreTiles(CustomTile *layout, std::span<const Facet::SavedTile> tiles)
{
    const int direction = int(layout->layoutDirection());
    RectF free = layout->relativeGeometry();
    for (; !tiles.empty(); tiles = tiles.subspan(1 + tiles.front().inside)) {
        const Facet::SavedTile &saved = tiles.front();
        RectF place;
        if (!Facet::facet_saved_place(saved, direction, free, place)) {
            continue;
        }
        CustomTile *tile = layout->createChildAt(place, layout->layoutDirection(), layout->childCount());
        if (saved.direction >= 0) {
            tile->setLayoutDirection(Tile::LayoutDirection(saved.direction));
            restoreTiles(tile, tiles.subspan(1, saved.inside));
        }
        free = Facet::facet_saved_left_over(free, direction, tile->relativeGeometry());
    }
    // The last one gets what is left
    if (layout->layoutDirection() != Tile::LayoutDirection::Floating && layout->childCount() > 0) {
        Tile *last = layout->childTile(layout->childCount() - 1);
        RectF geometry = last->relativeGeometry();
        if (layout->layoutDirection() == Tile::LayoutDirection::Vertical) {
            geometry.setBottom(layout->relativeGeometry().bottom());
        } else {
            geometry.setRight(layout->relativeGeometry().right());
        }
        last->setRelativeGeometry(geometry);
    }
}

static void describeTiles(CustomTile *tile, QList<Facet::SavedTile> &list)
{
    const auto at = list.size();
    const RectF geometry = tile->relativeGeometry();
    list.append({geometry.x(), geometry.y(), geometry.width(), geometry.height(), tile->isLayout() ? int(tile->layoutDirection()) : -1, 0});
    for (Tile *child : tile->childTiles()) {
        describeTiles(static_cast<CustomTile *>(child), list);
    }
    list[at].inside = list.size() - at - 1;
}

// this is the old output UUID format from Plasma 6.3
// to not reset the config on updates, attempt to load the settings with this uuid too!
static QString generateOutputId(LogicalOutput *output)
{
    static const QUuid urlNs = QUuid("6ba7b811-9dad-11d1-80b4-00c04fd430c8"); // NameSpace_URL
    static const QUuid kwinNs = QUuid::createUuidV5(urlNs, QStringLiteral("https://kwin.kde.org/o/"));

    const QString payload = QStringList{output->name(), output->backendOutput()->eisaId(), output->model(), output->serialNumber()}.join(':');
    return QUuid::createUuidV5(kwinNs, payload).toString(QUuid::StringFormat::WithoutBraces);
}

void TileManager::readSettings(RootTile *rootTile)
{
    KConfigGroup cg = kwinApp()->config()->group(QStringLiteral("Tiling"));
    // Fall back to the "global" padding set previously. It stays there: every other desktop and screen needs it too.
    qreal padding = cg.readEntry("padding", 4);
    VirtualDesktop *desk = rootTile->desktop();
    KConfigGroup desktopCg = KConfigGroup(&cg, desk->id());
    cg = KConfigGroup(&desktopCg, m_output->uuid());
    padding = cg.readEntry("padding", padding);

    Q_ASSERT(m_rootTiles.contains(desk));

    auto createDefaultSetup = [&padding](RootTile *rootTile) {
        Q_ASSERT(rootTile->childCount() == 0);
        // If empty create an horizontal 3 columns layout
        rootTile->setLayoutDirection(Tile::LayoutDirection::Horizontal);
        rootTile->split(Tile::LayoutDirection::Horizontal);
        static_cast<CustomTile *>(rootTile->childTile(0))->split(Tile::LayoutDirection::Horizontal);
        Q_ASSERT(rootTile->childCount() == 3);
        // Resize middle column, the other two will be auto resized accordingly
        rootTile->childTile(1)->setRelativeGeometry({0.25, 0.0, 0.5, 1.0});
        rootTile->setPadding(padding);
    };

    auto tiles = cg.readEntry("tiles", QByteArray());
    if (tiles.isEmpty()) {
        cg = KConfigGroup(&desktopCg, generateOutputId(m_output));
        tiles = cg.readEntry("tiles", QByteArray());
        if (tiles.isEmpty()) {
            qCDebug(KWIN_CORE) << "Empty tiles configuration for monitor" << m_output->uuid() << ":"
                               << "Creating default setup";
            createDefaultSetup(rootTile);
            return;
        }
        padding = cg.readEntry("padding", padding);
    }
    QList<Facet::SavedTile> saved;
    if (!Facet::facet_saved_read(tiles.constData(), tiles.size(), &saved, [](void *saved, const Facet::SavedTile *list, size_t len) {
        static_cast<QList<Facet::SavedTile> *>(saved)->assign(list, list + len);
    })) {
        qCWarning(KWIN_CORE) << "Parse error in tiles configuration for monitor" << m_output->uuid() << ": Creating default setup";
        createDefaultSetup(rootTile);
        return;
    }
    if (!saved.isEmpty()) {
        rootTile->setLayoutDirection(Tile::LayoutDirection(saved.first().direction));
        restoreTiles(rootTile, std::span(saved).subspan(1));
    }

    rootTile->setPadding(padding);
}

void TileManager::saveSettings()
{
    KConfigGroup cg = kwinApp()->config()->group(QStringLiteral("Tiling"));

    for (auto it = m_rootTiles.constBegin(); it != m_rootTiles.constEnd(); it++) {
        VirtualDesktop *desk = it.key();
        RootTile *rootTile = it.value();
        QList<Facet::SavedTile> tiles;
        describeTiles(rootTile, tiles);
        QByteArray text;
        Facet::facet_saved_write(tiles.constData(), tiles.size(), &text, [](void *text, const char *data, size_t len) {
            static_cast<QByteArray *>(text)->assign(QByteArrayView(data, len));
        });
        KConfigGroup tileGroup(&cg, desk->id());
        tileGroup = KConfigGroup(&tileGroup, m_output->uuid());
        tileGroup.writeEntry("tiles", text);
        tileGroup.writeEntry("padding", rootTile->padding());
    }
    cg.sync(); // FIXME: less frequent?
}

} // namespace KWin

#include "moc_tilemanager.cpp"
