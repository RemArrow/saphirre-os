// Moves and resizes windows with the pointer, with KWin's original code and with ours. Both are cut out of window.cpp and
// get simple stand-ins for the rest. See tests/facet/compare.sh.
#include <QtCore>
#include <cmath>
#include <numeric>
#include <variant>

#include "compare.h"
#include "core/rect.h"
#include "core/region.h"
#include "effect/globals.h"
#include "facet/drag.h"
#include "utils/gravity.h"

using namespace KWin;
using ElectricBorderMode = std::variant<QuickTileMode, MaximizeMode>;

struct LogicalOutput
{
    Rect area;
    Rect geometry() const { return area; }
};
struct Workspace
{
    std::vector<LogicalOutput> screens;
    std::vector<RectF> struts;
    RectF all, maximized;
    QList<LogicalOutput *> outputs()
    {
        QList<LogicalOutput *> list;
        for (auto &screen : screens) {
            list << &screen;
        }
        return list;
    }
    const std::vector<RectF> &restrictedMoveArea() const { return struts; }
    const LogicalOutput *activeOutput() const { return &screens.front(); }
    RectF clientArea(clientAreaOption option, const LogicalOutput *) const { return option == FullArea ? all : RectF(); }
    template<typename Window>
    RectF clientArea(clientAreaOption, const Window *, const QPointF &) const { return maximized; }
    template<typename Window>
    RectF adjustWindowSize(const Window *, const RectF &geometry, Gravity) const { return geometry; }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }
struct Options
{
    bool tiling = true, maximize = true;
    float corner = 0.25;
    bool electricBorderTiling() const { return tiling; }
    bool electricBorderMaximize() const { return maximize; }
    float electricBorderCornerRatio() const { return corner; }
};
static Options theOptions, *options = &theOptions;

// What both windows know. They only differ in the functions below.
struct Facts
{
    RectF initial, current;
    QPointF offset;
    QSizeF least, most, visible;
    Gravity gravity;
    bool resizable = true, unrestricted = false, maximizable = true;

    QSizeF minVisibleArea() const { return visible; }
    QSizeF minSize() const { return least; }
    QSizeF maxSize() const { return most; }
    // With a frame around it
    QSizeF nextClientSizeToFrameSize(const QSizeF &size) const { return size + QSizeF(2, 30); }
    QSizeF constrainFrameSize(const QSizeF &size) const
    {
        const QSizeF inside = size - QSizeF(2, 30);
        return nextClientSizeToFrameSize(QSizeF(std::clamp(std::max(inside.width(), 1.0), least.width(), most.width()), std::clamp(std::max(inside.height(), 1.0), least.height(), most.height())));
    }
    Gravity interactiveMoveResizeGravity() const { return gravity; }
    RectF moveResizeGeometry() const { return current; }
    RectF initialInteractiveMoveResizeGeometry() const { return initial; }
    QPointF interactiveMoveOffset() const { return offset; }
    bool isResizable() const { return resizable; }
    bool isMaximizable() const { return maximizable; }
    bool isUnrestrictedInteractiveMoveResize() const { return unrestricted; }
    std::pair<std::optional<ElectricBorderMode>, bool> zone;
};
#define WINDOW                                                                                      \
    struct Window : Facts                                                                           \
    {                                                                                               \
        std::optional<QPointF> confineInteractiveMove(const RectF &geometry) const;                 \
        std::optional<QPointF> confineInteractiveResize(const RectF &geometry, Gravity gravity) const; \
        RectF nextInteractiveResizeGeometry(const QPointF &global) const;                           \
        void checkQuickTilingMaximizationZones(int xroot, int yroot);                               \
    };
namespace Before
{
WINDOW
#include "drag-old.inc"
}
namespace After
{
WINDOW
#include "drag-new.inc"
}

static bool same(const std::optional<QPointF> &a, const std::optional<QPointF> &b) { return a.has_value() == b.has_value() && (!a || (a->x() == b->x() && a->y() == b->y())); }
static bool same(const RectF &a, const RectF &b) { return a.left() == b.left() && a.top() == b.top() && a.right() == b.right() && a.bottom() == b.bottom(); }

// One to three screens, next to each other or with gaps, and panels at their edges.
static void furnish()
{
    static const QSize sizes[]{{1920, 1080}, {2560, 1440}, {1280, 1024}, {1080, 1920}, {1536, 864}};
    Workspace &w = theWorkspace;
    w.screens.clear();
    w.struts.clear();
    QPoint next;
    for (int i = 1 + roll(3); i > 0; --i) {
        const Rect screen(next, sizes[roll(5)]);
        w.screens.push_back({screen});
        next = roll(3) ? QPoint(screen.right() + (roll(5) ? 0 : 200), screen.top() + (roll(2) ? 0 : roll(900) - 450)) : QPoint(screen.left() + roll(400) - 200, screen.bottom());
        const double thick = roll(2) ? 44 : roll(20.0, 90.0);
        switch (roll(5)) {
        case 0: w.struts.push_back(RectF(screen.left(), screen.bottom() - thick, screen.width(), thick)); break;
        case 1: w.struts.push_back(RectF(screen.left(), screen.top(), screen.width(), thick)); break;
        case 2: w.struts.push_back(RectF(screen.left(), screen.top(), thick, screen.height())); break;
        case 3: w.struts.push_back(RectF(screen.right() - thick, screen.top() + 200, thick, screen.height() - 400)); break;
        }
    }
    w.all = std::accumulate(w.screens.begin(), w.screens.end(), RectF(), [](const RectF &all, const LogicalOutput &screen) { return all.united(RectF(screen.area)); });
}
static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(3) ? std::round(roll(from, to) * 1.25) / 1.25 : roll(from, to); }

int main()
{
    int moved = 0, resized = 0, stuck = 0, tiled = 0, maximized = 0, passing = 0;
    const auto count = [](bool same, const char *what) {
        if (!same && ++differences <= 10) {
            printf("differs: %s\n", what);
        }
    };
    for (int round = 0; round < 500000; ++round) {
        if (round % 8 == 0) {
            furnish();
        }
        const RectF &all = theWorkspace.all;
        Facts facts;
        const auto window = [&] { return RectF(number(all.left() - 700, all.right() + 100), number(all.top() - 200, all.bottom() + 100), roll(20) ? number(120, 1400) : number(0, 110), roll(20) ? number(60, 1000) : number(0, 60)); };
        facts.initial = window();
        facts.current = roll(4) ? facts.initial : window();
        facts.offset = QPointF(roll(0.0, 1.0), roll(0.0, 1.0));
        facts.visible = QSizeF(100, roll(2) ? 30 : number(18, 50));
        facts.least = roll(2) ? QSizeF(0, 0) : QSizeF(number(0, 500), number(0, 400));
        facts.most = roll(3) ? QSizeF(INT_MAX, INT_MAX) : roll(3) ? facts.least + QSizeF(number(0, 600), number(0, 500)) : facts.least;
        facts.gravity = Gravity::Kind(roll(9));
        facts.resizable = roll(30) != 0;
        facts.unrestricted = roll(8) == 0;
        facts.maximizable = roll(8) != 0;
        const Before::Window before{facts};
        const After::Window after{facts};

        const auto place = before.confineInteractiveMove(facts.current);
        moved += place && !same(place, facts.current.topLeft());
        stuck += !place;
        count(same(place, after.confineInteractiveMove(facts.current)), "moved");

        const Gravity gravity = facts.gravity == Gravity::Center ? Gravity(Gravity::Bottom) : facts.gravity;
        const auto corner = before.confineInteractiveResize(facts.current, gravity);
        stuck += !corner;
        count(same(corner, after.confineInteractiveResize(facts.current, gravity)), "resized");

        const QPointF pointer(number(all.left(), all.right()), number(all.top(), all.bottom()));
        const RectF result = before.nextInteractiveResizeGeometry(pointer);
        resized += !same(result, facts.current);
        count(same(result, after.nextInteractiveResizeGeometry(pointer)), "pulled");

        // Mostly at the edges of a screen, where something happens.
        const Rect screen = theWorkspace.screens[roll(theWorkspace.screens.size())].area;
        const int x = roll(2) ? screen.left() + roll(screen.width()) : roll(2) ? screen.left() + roll(60) : screen.right() - 1 - roll(60);
        const int y = roll(2) ? screen.top() + roll(screen.height()) : roll(2) ? screen.top() + roll(12) : screen.bottom() - 1 - roll(40);
        theWorkspace.maximized = RectF(screen).adjusted(roll(3) ? 0 : 44, roll(3) ? 0 : 33.6, roll(3) ? 0 : -44, roll(3) ? 0 : -44);
        theOptions = {roll(8) != 0, roll(8) != 0, float(roll(3) ? 0.25 : roll(0.0, 0.5))};
        Before::Window dropBefore{facts};
        After::Window dropAfter{facts};
        dropBefore.checkQuickTilingMaximizationZones(x, y);
        dropAfter.checkQuickTilingMaximizationZones(x, y);
        const auto &[mode, behind] = dropBefore.zone;
        tiled += mode && mode->index() == 0;
        maximized += mode && mode->index() == 1;
        passing += behind;
        count(dropBefore.zone == dropAfter.zone, "dropped");
    }
    printf("500000 windows: %d held back while moved, %d resized, %d times no place, %d would be tiled, %d maximized, %d at another screen: %d differ\n\n",
           moved, resized, stuck, tiled, maximized, passing, differences);

    printTimesHeader();
    theWorkspace.screens = {{Rect(0, 0, 2560, 1440)}, {Rect(2560, 200, 1920, 1080)}};
    theWorkspace.struts = {RectF(0, 1396, 2560, 44)};
    theWorkspace.all = RectF(0, 0, 4480, 1440);
    Facts facts;
    facts.initial = facts.current = RectF(300, 300, 900, 700);
    facts.visible = QSizeF(100, 30);
    facts.most = QSizeF(INT_MAX, INT_MAX);
    facts.gravity = Gravity::BottomRight;
    const Before::Window before{facts};
    const After::Window after{facts};
    double x = 0;
    const auto pointer = [&] { return QPointF(1200 + std::fmod(x += 3, 400), 900); };
    printTimes("window moved", nanoseconds([&] { keep(before.confineInteractiveMove(facts.current)); }), nanoseconds([&] { keep(after.confineInteractiveMove(facts.current)); }));
    printTimes("corner pulled", nanoseconds([&] { keep(before.nextInteractiveResizeGeometry(pointer())); }), nanoseconds([&] { keep(after.nextInteractiveResizeGeometry(pointer())); }));
    return differences != 0;
}
