// Custom tile layouts and quick tiles, with KWin's original code and with ours. Both are cut out of tile.cpp,
// customtile.cpp, quicktile.cpp and tilemanager.cpp, and get the same layouts and the same things to do. See tests/facet/compare.sh.
//
// Left out on purpose: a smallest size of more than half the screen. KWin gives std::clamp bounds in the wrong order then,
// which ends the program in the way Arch builds it. Ours keeps going.
//
// Only asked of ours, because the original reads memory that isn't its own then: a script can keep a tile that has been
// removed, or a window that has gone, and still split, remove or manage it. Now nothing comes of it.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/tiles.h"
#include "tilewindow.h"

using namespace KWin;

struct Output
{
    RectF area = RectF(1920, 0, 2560, 1440);
    RectF work = RectF(1920, 0, 2560, 1396);
    RectF geometryF() const { return area; }
    Rect geometry() const { return area.toRect(); }
};
static Output screen;
static RectF workArea(const Output *output) { return output->work; }

Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::QuickTileMode) // as in utils/common.h

struct VirtualDesktop { };
static VirtualDesktop theDesktops[3];
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self() { return nullptr; }
    static QList<VirtualDesktop *> desktops() { return {&theDesktops[0], &theDesktops[1], &theDesktops[2]}; }
};
// The part of TileManager that knows the tiles of every desktop
#define DESKTOPS                                                          \
    struct Desktops                                                       \
    {                                                                     \
        QMap<VirtualDesktop *, RootTile *> m_rootTiles;                   \
        QMap<VirtualDesktop *, QuickRootTile *> m_quickRootTiles;         \
        Tile *tileForWindow(Window *window, VirtualDesktop *desktop);     \
        void forgetWindow(Window *window, VirtualDesktop *desktop);       \
    };

namespace Original
{
#include "tiles.inc"
class QuickRootTile : public Tile
{
public:
    QuickRootTile(TileManager *tiling);
    Tile *tileForMode(QuickTileMode mode);
    Tile *tileForBorder(ElectricBorder border);
    qreal horizontalSplit() const;
    void setHorizontalSplit(qreal split);
    qreal verticalSplit() const;
    void setVerticalSplit(qreal split);
    Tile *tileForWindow(Window *window) const;
    void relayoutToFit(Tile *tile);
    void tryReset();
    Tile *m_resizedTile = nullptr;
    Tile *m_leftVerticalTile, *m_rightVerticalTile, *m_topHorizontalTile, *m_bottomHorizontalTile;
    Tile *m_topLeftTile, *m_topRightTile, *m_bottomLeftTile, *m_bottomRightTile;
};
#include "tiles-old.inc"
DESKTOPS
#include "desktops-old.inc"
}
namespace Ours
{
#include "tiles.inc"
class QuickRootTile : public Tile
{
public:
    QuickRootTile(TileManager *tiling);
    Tile *tileForMode(QuickTileMode mode);
    Tile *tileForBorder(ElectricBorder border);
    qreal horizontalSplit() const;
    void setHorizontalSplit(qreal split);
    qreal verticalSplit() const;
    void setVerticalSplit(qreal split);
    Tile *tileForWindow(Window *window) const;
#include "quick-members.inc"
};
#include "tiles-new.inc"
DESKTOPS
#include "desktops-new.inc"
}

static void check(const char *what, bool same)
{
    if (!same && ++differences < 20) {
        printf("%s differs\n", what);
    }
}

static bool same(const RectF &a, const RectF &b)
{
    return memcmp(&a, &b, sizeof(a)) == 0 || a == b;
}

static QList<int> numbers(const QList<Window *> &windows)
{
    QList<int> all;
    for (const Window *window : windows) {
        all << window->number;
    }
    return all;
}

template<typename A, typename B>
static void compareTrees(const char *what, A *a, B *b)
{
    check(what, same(a->relativeGeometry(), b->relativeGeometry()) && a->changes == b->changes && a->layouts == b->layouts
              && a->m_quickTileMode == b->m_quickTileMode && numbers(a->windows()) == numbers(b->windows()) && a->childCount() == b->childCount());
    check("the place on the screen", same(a->absoluteGeometry(), b->absoluteGeometry()) && same(a->absoluteGeometryInScreen(), b->absoluteGeometryInScreen())
              && same(a->windowGeometry(), b->windowGeometry()));
    check("edges", a->anchors() == b->anchors());
    check("what tiles say", a->heard == b->heard);
    check("tiles beside each other", a->row() == b->row() && (a->nextSibling() != nullptr) == (b->nextSibling() != nullptr) && (a->previousSibling() != nullptr) == (b->previousSibling() != nullptr)
              && a->isLayout() == b->isLayout() && a->padding() == b->padding() && a->minimumSize() == b->minimumSize());
    for (int gravity = 0; gravity < 9; ++gravity) {
        check("directions to resize in", a->supportsResizeGravity(Gravity::Kind(gravity)) == b->supportsResizeGravity(Gravity::Kind(gravity)));
    }
    for (int i = 0; i < std::min(a->childCount(), b->childCount()); ++i) {
        compareTrees(what, a->childTile(i), b->childTile(i));
    }
}

static const Qt::Edge edges[] = {Qt::TopEdge, Qt::LeftEdge, Qt::RightEdge, Qt::BottomEdge};
static double fraction() { return roll(4) ? roll(0.0, 1.0) : roll(5) / 4.0; }
static RectF somewhere()
{
    if (roll(20) == 0) {
        return RectF(roll(-1.0, 1.0), roll(-1.0, 1.0), roll(-0.5, 1.5), roll(-0.5, 1.5));
    }
    return RectF(QPointF(fraction(), fraction()), QPointF(fraction(), fraction()));
}
static void someScreen()
{
    screen.area = RectF(roll(3) * 1920 - 1920, roll(2) * 1080, 800 + roll(4000), 600 + roll(2000)) * 1.0;
    if (roll(3) == 0) {
        screen.area = RectF(screen.area.x() / 1.25, screen.area.y() / 1.25, screen.area.width() / 1.25, screen.area.height() / 1.25);
    }
    screen.work = roll(2) ? screen.area : screen.area.adjusted(0, roll(40), 0, -roll(60));
}

// The same windows for both sides
struct Windows
{
    Window a[6], b[6];
    Windows()
    {
        for (int i = 0; i < 6; ++i) {
            a[i].number = i, a[i].resizable = roll(10), a[i].popup = roll(20) == 0, a[i].here = roll(10);
            b[i] = a[i];
        }
    }
    // Each window as it is now, and by number the tile that it wants
    template<typename A, typename B>
    void compare(const QList<A *> &tilesA, const QList<B *> &tilesB)
    {
        for (int i = 0; i < 6; ++i) {
            const auto wantsA = std::ranges::find(tilesA, a[i].wants, [](A *tile) -> const void * { return tile; }) - tilesA.begin();
            const auto wantsB = std::ranges::find(tilesB, b[i].wants, [](B *tile) -> const void * { return tile; }) - tilesB.begin();
            check("what windows are asked", wantsA == wantsB && (a[i].wants != nullptr) == (b[i].wants != nullptr) && a[i].asked == b[i].asked && a[i].forgotten == b[i].forgotten && a[i].moves == b[i].moves);
            a[i].moves.clear(), b[i].moves.clear();
        }
    }
};

static int moved = 0;
static void layouts()
{
    for (int round = 0; round < 4000; ++round) {
        someScreen();
        Windows windows;
        Original::TileManager managerA;
        Ours::TileManager managerB;
        Original::RootTile a(&managerA);
        Ours::RootTile b(&managerB);
        managerA.root = &a;
        managerB.root = &b;
        Original::QuickRootTile quickA(&managerA);
        Ours::QuickRootTile quickB(&managerB);
        managerA.quick = &quickA;
        managerB.quick = &quickB;
        managerA.active = managerB.active = roll(4);
        for (int step = 0; step < 40; ++step) {
            const auto allA = a.descendants();
            const auto allB = b.descendants();
            check("number of tiles", allA.size() == allB.size());
            if (allA.size() != allB.size()) {
                break;
            }
            const int which = roll(allA.size() + 1) - 1;
            auto tileA = static_cast<Original::CustomTile *>(which < 0 ? &a : allA[which]);
            auto tileB = static_cast<Ours::CustomTile *>(which < 0 ? &b : allB[which]);
            const char *what = "";
            switch (roll(15)) {
            case 0:
            case 1:
            case 2: {
                what = "split";
                const int direction = roll(3);
                const auto newA = tileA->split(Original::Tile::LayoutDirection(direction));
                const auto newB = tileB->split(Ours::Tile::LayoutDirection(direction));
                check(what, newA.size() == newB.size());
                break;
            }
            case 3:
                what = "remove";
                tileA->remove();
                tileB->remove();
                break;
            case 4:
            case 5: {
                what = "setRelativeGeometry";
                const RectF to = somewhere();
                tileA->setRelativeGeometry(to);
                tileB->setRelativeGeometry(to);
                break;
            }
            case 6: {
                what = "resizeByPixels";
                const double delta = roll(-400.0, 400.0);
                const Qt::Edge edge = edges[roll(4)];
                tileA->resizeByPixels(delta, edge);
                tileB->resizeByPixels(delta, edge);
                break;
            }
            case 7: {
                what = "resizeFromGravity";
                const auto gravity = Gravity::Kind(1 + roll(8));
                const int x = screen.area.x() + roll(int(screen.area.width())), y = screen.area.y() + roll(int(screen.area.height()));
                tileA->resizeFromGravity(gravity, x, y);
                tileB->resizeFromGravity(gravity, x, y);
                break;
            }
            case 8: {
                what = "moveByPixels";
                const QPointF delta(roll(-300.0, 300.0), roll(-300.0, 300.0));
                tileA->moveByPixels(delta);
                tileB->moveByPixels(delta);
                break;
            }
            case 9: {
                const double padding = roll(3) ? roll(20) : 0;
                a.setPadding(padding);
                b.setPadding(padding);
                const QSizeF smallest(roll(0.0, 0.4), roll(0.0, 0.4));
                what = "setMinimumSize";
                tileA->setMinimumSize(smallest);
                tileB->setMinimumSize(smallest);
                break;
            }
            case 10: {
                what = "setGeometryFromWindow";
                const RectF to = screen.area.adjusted(roll(500), roll(300), -roll(500), -roll(300));
                roll(2) ? (tileA->setGeometryFromWindow(to), tileB->setGeometryFromWindow(to)) : (tileA->setGeometryFromAbsolute(to), tileB->setGeometryFromAbsolute(to));
                break;
            }
            case 11: {
                what = "pick";
                const QPointF point(screen.area.x() + roll(-100.0, screen.area.width() + 100), screen.area.y() + roll(-100.0, screen.area.height() + 100));
                check(what, a.descendants().indexOf(a.pick(point)) == b.descendants().indexOf(b.pick(point)));
                break;
            }
            case 12:
            case 13: {
                what = "manage";
                const int i = roll(6), quick = roll(16);
                windows.a[i].frame = windows.b[i].frame = RectF(screen.area.x() + roll(2000), screen.area.y() + roll(1000), 400, 200);
                const bool tookA = quick < 8 ? quickA.childTile(quick)->manage(&windows.a[i]) : tileA->manage(&windows.a[i]);
                const bool tookB = quick < 8 ? quickB.childTile(quick)->manage(&windows.b[i]) : tileB->manage(&windows.b[i]);
                check(what, tookA == tookB);
                moved += tookB;
                break;
            }
            case 14: {
                what = "unmanage";
                const int i = roll(6);
                const auto from = b.tileForWindow(&windows.b[i]);
                const auto fromRoot = a.tileForWindow(&windows.a[i]);
                check("tileForWindow of the root", allA.indexOf(fromRoot) == allB.indexOf(from) && (fromRoot == &a) == (from == &b));
                if (roll(4) == 0) {
                    check(what, tileA->unmanage(&windows.a[i]) == tileB->unmanage(&windows.b[i]));
                } else if (from && from != &b) {
                    const auto fromA = allA[allB.indexOf(from)];
                    roll(2) ? void((fromA->unmanage(&windows.a[i]), from->unmanage(&windows.b[i]))) : (fromA->forget(&windows.a[i]), from->forget(&windows.b[i]));
                }
                break;
            }
            }
            windows.compare(QList<Original::Tile *>{&a} + a.descendants() + quickA.descendants(), QList<Ours::Tile *>{&b} + b.descendants() + quickB.descendants());
            compareTrees("quick tiles beside others", static_cast<Original::Tile *>(&quickA), static_cast<Ours::Tile *>(&quickB));
            compareTrees(what, static_cast<Original::Tile *>(&a), static_cast<Ours::Tile *>(&b));
        }
        const auto allA = a.descendants();
        const auto allB = b.descendants();
        for (int i = 0; i < std::min(allA.size(), allB.size()); ++i) {
            for (Qt::Edge edge : edges) {
                check("nextTileAt", allA.indexOf(static_cast<Original::CustomTile *>(allA[i])->nextTileAt(edge)) == allB.indexOf(static_cast<Ours::CustomTile *>(allB[i])->nextTileAt(edge)));
            }
        }
        for (auto *tile : std::as_const(Ours::CustomTile::gone)) {
            const auto was = tile->relativeGeometry();
            const auto windows = tile->windows();
            const auto inside = tile->descendants();
            Window gone;
            gone.deleted = true;
            tile->remove();
            check("a tile that has been removed", tile->split(Ours::Tile::LayoutDirection(roll(3))).isEmpty() && tile->descendants() == inside && tile->windows() == windows && same(was, tile->relativeGeometry())
                      && !tile->manage(nullptr) && !tile->manage(&gone));
        }
        // Somebody destroys a tile with everything in it.
        if (roll(2) && a.childCount() > 0) {
            const int i = roll(a.childCount());
            a.destroyChild(a.childTile(i));
            b.destroyChild(b.childTile(i));
            compareTrees("a tile that is destroyed", static_cast<Original::Tile *>(&a), static_cast<Ours::Tile *>(&b));
            windows.compare(QList<Original::Tile *>{&a} + a.descendants(), QList<Ours::Tile *>{&b} + b.descendants());
        }
        managerA.over = managerB.over = true;
        qDeleteAll(std::exchange(Original::CustomTile::gone, {}));
        qDeleteAll(std::exchange(Ours::CustomTile::gone, {}));
    }
}

static void quick()
{
    for (int round = 0; round < 4000; ++round) {
        someScreen();
        Original::TileManager managerA;
        Ours::TileManager managerB;
        Original::RootTile rootA(&managerA);
        Ours::RootTile rootB(&managerB);
        managerA.root = &rootA;
        managerB.root = &rootB;
        Original::QuickRootTile a(&managerA);
        Ours::QuickRootTile b(&managerB);
        managerA.quick = &a;
        managerB.quick = &b;
        Windows windows;
        for (int mode = 0; mode < 32; ++mode) {
            check("tileForMode", a.childTiles().indexOf(a.tileForMode(QuickTileMode(mode))) == b.childTiles().indexOf(b.tileForMode(QuickTileMode(mode))));
        }
        for (int border = 0; border < 11; ++border) {
            check("tileForBorder", a.childTiles().indexOf(a.tileForBorder(ElectricBorder(border))) == b.childTiles().indexOf(b.tileForBorder(ElectricBorder(border))));
        }
        for (int step = 0; step < 20; ++step) {
            const int i = roll(8);
            Window *windowA = &windows.a[roll(4)], *windowB = &windows.b[windowA->number];
            const char *what = "";
            switch (roll(6)) {
            case 0: {
                what = "split";
                const double split = roll(-0.2, 1.2);
                roll(2) ? (a.setHorizontalSplit(split), b.setHorizontalSplit(split)) : (a.setVerticalSplit(split), b.setVerticalSplit(split));
                break;
            }
            case 1: {
                what = "resizing a quick tile";
                const double delta = roll(-400.0, 400.0);
                const Qt::Edge edge = edges[roll(4)];
                a.childTile(i)->resizeByPixels(delta, edge);
                b.childTile(i)->resizeByPixels(delta, edge);
                break;
            }
            case 2: {
                what = "setRelativeGeometry of a quick tile";
                const RectF to = somewhere();
                a.childTile(i)->setRelativeGeometry(to);
                b.childTile(i)->setRelativeGeometry(to);
                break;
            }
            case 3:
                a.childTile(i)->manage(windowA);
                b.childTile(i)->manage(windowB);
                break;
            case 4:
                what = "removing a window";
                a.childTile(i)->remove(windowA);
                b.childTile(i)->remove(windowB);
                break;
            case 5: {
                what = "a smallest size";
                const QSizeF smallest(roll(0.0, 0.5), roll(0.0, 0.5));
                a.setMinimumSize(smallest);
                b.setMinimumSize(smallest);
                break;
            }
            }
            compareTrees(what, static_cast<Original::Tile *>(&a), static_cast<Ours::Tile *>(&b));
            windows.compare(a.childTiles(), b.childTiles());
            check("splits", a.horizontalSplit() == b.horizontalSplit() && a.verticalSplit() == b.verticalSplit());
            check("tileForWindow", a.childTiles().indexOf(a.tileForWindow(windowA)) == b.childTiles().indexOf(b.tileForWindow(windowB)));
        }
        managerA.over = managerB.over = true;
    }
}

// The tiles of three desktops, for one side
template<typename Manager, typename Root, typename Quick, typename Desktops>
struct Side
{
    Manager managers[3];
    std::optional<Root> roots[3];
    std::optional<Quick> quicks[3];
    Desktops desktops;
    Side()
    {
        for (int i = 0; i < 3; ++i) {
            managers[i].root = &roots[i].emplace(&managers[i]);
            managers[i].quick = &quicks[i].emplace(&managers[i]);
            roots[i]->split(Root::LayoutDirection::Horizontal);
            desktops.m_rootTiles[&theDesktops[i]] = &*roots[i], desktops.m_quickRootTiles[&theDesktops[i]] = &*quicks[i];
        }
    }
    ~Side()
    {
        for (Manager &manager : managers) {
            manager.over = true;
        }
    }
    auto tiles()
    {
        decltype(roots[0]->descendants()) all;
        for (int i = 0; i < 3; ++i) {
            all << &*roots[i], all += roots[i]->descendants() + quicks[i]->descendants();
        }
        return all;
    }
};
static void desktops()
{
    int found = 0;
    for (int round = 0; round < 20000; ++round) {
        Windows windows;
        Side<Original::TileManager, Original::RootTile, Original::QuickRootTile, Original::Desktops> a;
        Side<Ours::TileManager, Ours::RootTile, Ours::QuickRootTile, Ours::Desktops> b;
        const auto tilesA = a.tiles();
        const auto tilesB = b.tiles();
        for (int step = 0; step < 20; ++step) {
            const int i = roll(6), which = roll(int(tilesA.size()));
            Window *const windowA = roll(20) ? &windows.a[i] : nullptr, *const windowB = windowA ? &windows.b[i] : nullptr;
            VirtualDesktop *const desktop = roll(5) ? &theDesktops[roll(3)] : nullptr;
            if (windowA && roll(3) && !tilesA[which]->windows().contains(windowA)) {
                tilesA[which]->add(windowA), tilesB[which]->add(windowB);
            } else if (roll(2)) {
                a.desktops.forgetWindow(windowA, desktop), b.desktops.forgetWindow(windowB, desktop);
            }
            const auto at = tilesB.indexOf(b.desktops.tileForWindow(windowB, desktop));
            check("the tile of a window on a desktop", tilesA.indexOf(a.desktops.tileForWindow(windowA, desktop)) == at);
            found += at >= 0;
            for (qsizetype tile = 0; tile < tilesA.size(); ++tile) {
                check("a window that is forgotten", numbers(tilesA[tile]->windows()) == numbers(tilesB[tile]->windows()));
            }
            windows.compare(tilesA, tilesB);
        }
    }
    printf("%d windows in tiles of three desktops\n", found);
}

template<typename Manager, typename Root, typename Custom>
static std::pair<double, double> times()
{
    screen = Output();
    Manager manager;
    Root root(&manager);
    manager.root = &root;
    manager.quick = nullptr;
    root.split(Custom::LayoutDirection::Horizontal);
    static_cast<Custom *>(root.childTile(0))->split(Custom::LayoutDirection::Horizontal);
    static_cast<Custom *>(root.childTile(2))->split(Custom::LayoutDirection::Vertical);
    static_cast<Custom *>(root.childTile(2))->split(Custom::LayoutDirection::Vertical);
    double delta = 3;
    const double drag = nanoseconds([&] {
        root.childTile(1)->resizeByPixels(delta, Qt::RightEdge);
        delta = -delta;
    });
    const double pick = nanoseconds([&] {
        keep(root.pick(QPointF(2500, 700)));
    });
    return {drag, pick};
}

int main()
{
    layouts();
    quick();
    desktops();
    printf("%d times a tile takes a window\ntiles: %d differences\n", moved, differences);
    const auto before = times<Original::TileManager, Original::RootTile, Original::CustomTile>();
    const auto after = times<Ours::TileManager, Ours::RootTile, Ours::CustomTile>();
    printTimesHeader();
    printTimes("dragging an edge between tiles", before.first, after.first);
    printTimes("the tile under the pointer", before.second, after.second);
    return differences != 0;
}
