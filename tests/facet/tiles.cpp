// Custom tile layouts and quick tiles, with KWin's original code and with ours. Both are cut out of tile.cpp,
// customtile.cpp and quicktile.cpp, and get the same layouts and the same things to do. See tests/facet/compare.sh.
//
// Left out on purpose: a smallest size of more than half the screen. KWin gives std::clamp bounds in the wrong order then,
// which ends the program in the way Arch builds it. Ours keeps going.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/tiles.h"

using namespace KWin;

struct Window
{
    RectF frame;
    RectF moveResizeGeometry() const { return frame; }
    void moveResize(const RectF &) { }
};
struct Output
{
    RectF area = RectF(1920, 0, 2560, 1440);
    RectF work = RectF(1920, 0, 2560, 1396);
    RectF geometryF() const { return area; }
    Rect geometry() const { return area.toRect(); }
};
static Output screen;
struct Everything
{
    RectF clientArea(int, Output *output) const { return output->work; }
};
static Everything *workspace()
{
    static Everything everything;
    return &everything;
}

Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::QuickTileMode) // as in utils/common.h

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

template<typename A, typename B>
static void compareTrees(const char *what, A *a, B *b)
{
    check(what, same(a->relativeGeometry(), b->relativeGeometry()) && a->changes == b->changes && a->layouts == b->layouts
              && a->m_quickTileMode == b->m_quickTileMode && a->windows() == b->windows() && a->childCount() == b->childCount());
    check("the place on the screen", same(a->absoluteGeometry(), b->absoluteGeometry()) && same(a->absoluteGeometryInScreen(), b->absoluteGeometryInScreen())
              && same(a->windowGeometry(), b->windowGeometry()));
    check("edges", a->anchors() == b->anchors());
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

static void layouts()
{
    static Window windows[6];
    for (int round = 0; round < 4000; ++round) {
        someScreen();
        Original::TileManager managerA;
        Ours::TileManager managerB;
        Original::RootTile a(&managerA);
        Ours::RootTile b(&managerB);
        managerA.root = &a;
        managerB.root = &b;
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
            switch (roll(12)) {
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
                Window *window = &windows[roll(6)];
                window->frame = RectF(point.x() - 200, point.y() - 100, 400, 200);
                tileA->manage(window);
                tileB->manage(window);
                break;
            }
            }
            compareTrees(what, static_cast<Original::Tile *>(&a), static_cast<Ours::Tile *>(&b));
        }
        const auto allA = a.descendants();
        const auto allB = b.descendants();
        for (int i = 0; i < std::min(allA.size(), allB.size()); ++i) {
            for (Qt::Edge edge : edges) {
                check("nextTileAt", allA.indexOf(static_cast<Original::CustomTile *>(allA[i])->nextTileAt(edge)) == allB.indexOf(static_cast<Ours::CustomTile *>(allB[i])->nextTileAt(edge)));
            }
        }
        qDeleteAll(std::exchange(Original::CustomTile::gone, {}));
        qDeleteAll(std::exchange(Ours::CustomTile::gone, {}));
    }
}

static void quick()
{
    static Window windows[4];
    for (int round = 0; round < 4000; ++round) {
        someScreen();
        Original::TileManager managerA;
        Ours::TileManager managerB;
        Original::QuickRootTile a(&managerA);
        Ours::QuickRootTile b(&managerB);
        for (int mode = 0; mode < 32; ++mode) {
            check("tileForMode", a.childTiles().indexOf(a.tileForMode(QuickTileMode(mode))) == b.childTiles().indexOf(b.tileForMode(QuickTileMode(mode))));
        }
        for (int border = 0; border < 11; ++border) {
            check("tileForBorder", a.childTiles().indexOf(a.tileForBorder(ElectricBorder(border))) == b.childTiles().indexOf(b.tileForBorder(ElectricBorder(border))));
        }
        for (int step = 0; step < 20; ++step) {
            const int i = roll(8);
            Window *window = &windows[roll(4)];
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
                a.childTile(i)->manage(window);
                b.childTile(i)->manage(window);
                break;
            case 4:
                what = "removing a window";
                a.childTile(i)->remove(window);
                b.childTile(i)->remove(window);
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
            check("splits", a.horizontalSplit() == b.horizontalSplit() && a.verticalSplit() == b.verticalSplit());
            check("tileForWindow", a.childTiles().indexOf(a.tileForWindow(window)) == b.childTiles().indexOf(b.tileForWindow(window)));
        }
    }
}

template<typename Manager, typename Root, typename Custom>
static std::pair<double, double> times()
{
    screen = Output();
    Manager manager;
    Root root(&manager);
    manager.root = &root;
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
    printf("tiles: %d differences\n", differences);
    const auto before = times<Original::TileManager, Original::RootTile, Original::CustomTile>();
    const auto after = times<Ours::TileManager, Ours::RootTile, Ours::CustomTile>();
    printTimesHeader();
    printTimes("dragging an edge between tiles", before.first, after.first);
    printTimes("the tile under the pointer", before.second, after.second);
    return differences != 0;
}
