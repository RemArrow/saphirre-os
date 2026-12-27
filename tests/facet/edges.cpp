// Which edges and corners screens have, and what happens when the pointer gets there, with KWin's original code and with
// ours. Both are cut out of screenedge.cpp and get the same screens and the same movements. See tests/facet/compare.sh.
#define QT_NO_DEBUG // Parts of a screen can be too small for two corners. Both would stop there, but not in a release build.
#include <QtCore>
#include <span>

#include "compare.h"
#include "core/region.h"
#include "effect/globals.h"
#include "facet/edges.h"
#include "facet/edgeuse.h"

using namespace KWin;
using namespace std::chrono_literals;

struct VirtualDesktop
{
};
static VirtualDesktop desktops[12];
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager all;
        return &all;
    }
    int columns = 4, rows = 3;
    bool wraps = false;
    VirtualDesktop *current = desktops;
    VirtualDesktop *currentDesktop(void *) const { return current; }
    bool isNavigationWrappingAround() const { return wraps; }
    VirtualDesktop *move(VirtualDesktop *from, int dx, int dy, bool wrap) const
    {
        const int number = from - desktops;
        int x = number % 4 + dx, y = number / 4 + dy;
        x = wrap ? (x + columns) % columns : std::clamp(x, 0, columns - 1);
        y = wrap ? (y + rows) % rows : std::clamp(y, 0, rows - 1);
        return &desktops[y * 4 + x];
    }
    VirtualDesktop *toLeft(VirtualDesktop *from, bool wrap) const { return move(from, -1, 0, wrap); }
    VirtualDesktop *toRight(VirtualDesktop *from, bool wrap) const { return move(from, 1, 0, wrap); }
    VirtualDesktop *above(VirtualDesktop *from, bool wrap) const { return move(from, 0, -1, wrap); }
    VirtualDesktop *below(VirtualDesktop *from, bool wrap) const { return move(from, 0, 1, wrap); }
    void setCurrent(VirtualDesktop *to, void *) { if (follows) current = to; }
    bool follows = true;
};
struct LogicalOutput
{
    Rect area;
    Rect geometry() const { return area; }
};
struct Window
{
    LogicalOutput *screen;
    RectF frame;
    bool allowed = true;
    int shown = 0;
    bool isDeleted() const { return false; }
    LogicalOutput *output() const { return screen; }
    RectF frameGeometry() const { return frame; }
    void showOnScreenEdge() { ++shown; }
    const Window *rules() const { return this; }
    QList<VirtualDesktop *> checkDesktops(const QList<VirtualDesktop *> &wanted) const { return allowed ? wanted : QList<VirtualDesktop *>{}; }
};
struct Workspace
{
    static Workspace *self()
    {
        static Workspace all;
        return &all;
    }
    QList<LogicalOutput *> outputs() const { return screens; }
    Rect geometry() const
    {
        Rect all;
        for (const LogicalOutput *screen : screens) {
            all = all.united(screen->area);
        }
        return all;
    }
    Window *moveResizeWindow() const { return moving; }
    QList<LogicalOutput *> screens;
    Window *moving = nullptr;
};
static Workspace *workspace() { return Workspace::self(); }
struct Effects
{
    bool activeFullScreenEffect() const { return full; }
    bool full = false;
};
static Effects theEffects, *effects = &theEffects;

namespace Original
{
#define EDGES_MEMBERS "edges-members-old.inc"
#include "edges.inc"
#undef EDGES_MEMBERS
#include "edges-old.inc"
}
namespace Ours
{
#define EDGES_MEMBERS "edges-members-new.inc"
#include "edges.inc"
#include "edges-new.inc"
}

static void check(const char *what, bool same)
{
    if (!same && ++differences < 20) {
        printf("%s differs\n", what);
    }
}

static LogicalOutput screens[5];
static void someScreens()
{
    auto &all = workspace()->screens;
    all.clear();
    const int count = 1 + roll(5);
    for (int i = 0; i < count; ++i) {
        const int sizes[][2] = {{1920, 1080}, {2560, 1440}, {1280, 1024}, {1080, 1920}, {200, 90}};
        const auto [width, height] = sizes[roll(5)];
        Rect area(0, 0, width, height);
        if (i > 0) {
            // Next to another one, but not always exactly. Sometimes over it.
            const Rect other = screens[roll(i)].area;
            const int slide = roll(3) ? 0 : roll(900) - 450, gap = roll(6) ? 0 : roll(100) - 50;
            switch (roll(5)) {
            case 0: area.translate(other.right() + gap, other.top() + slide); break;
            case 1: area.translate(other.left() - width - gap, other.top() + slide); break;
            case 2: area.translate(other.left() + slide, other.bottom() + gap); break;
            case 3: area.translate(other.left() + slide, other.top() - height - gap); break;
            case 4: area = roll(3) ? area.translated(other.topLeft()) : other; break;
            }
        }
        screens[i].area = area;
        all << &screens[i];
    }
}

static void compareEdges(const Original::ScreenEdges &a, const Ours::ScreenEdges &b, const char *what)
{
    check("the number of edges", a.m_edges.size() == b.m_edges.size());
    for (size_t i = 0; i < std::min(a.m_edges.size(), b.m_edges.size()); ++i) {
        auto &x = *a.m_edges[i];
        auto &y = *b.m_edges[i];
        check(what, x.border() == y.border() && x.output() == y.output() && x.client() == y.client() && x.m_geometry == y.m_geometry
                  && x.m_approachGeometry == y.m_approachGeometry && x.gesture.geometry == y.gesture.geometry && x.m_reserved == y.m_reserved
                  && x.m_action == y.m_action && x.m_touchAction == y.m_touchAction);
        check("getting closer", x.news == y.news && x.isApproaching() == y.isApproaching());
        check("triggering", x.handled == y.handled && x.m_pushBackBlocked == y.m_pushBackBlocked);
        x.news.clear();
        y.news.clear();
    }
    check("moving the pointer", Original::input()->mouse.warps == Ours::input()->mouse.warps);
    Original::input()->mouse.warps.clear();
    Ours::input()->mouse.warps.clear();
}

static void screenEdges()
{
    auto *vds = VirtualDesktopManager::self();
    int triggered = 0, switched = 0;
    for (int round = 0; round < 6000; ++round) {
        someScreens();
        Original::ScreenEdges a;
        Ours::ScreenEdges b;
        const bool allCorners = roll(2), switching = roll(2);
        const int target = roll(3) ? 8 : 1 + roll(60), push = roll(4) ? 1 : roll(20);
        const std::chrono::milliseconds delay(roll(3) ? 75 : roll(300)), cooldown = delay + std::chrono::milliseconds(50 + roll(400));
        const Qt::Orientations layout(roll(4));
        const auto setup = [&](auto &edges) {
            edges.allCorners = allCorners;
            edges.switching = switching;
            edges.m_touchTarget = target;
            edges.m_cursorPushBackDistance = QSize(push, push);
            edges.delay = delay;
            edges.cooldown = cooldown;
            edges.m_virtualDesktopLayout = layout;
            edges.recreateEdges();
        };
        setup(a);
        setup(b);
        Window panels[3];
        for (Window &panel : panels) {
            LogicalOutput *screen = workspace()->screens[roll(workspace()->screens.size())];
            panel = Window{screen, RectF(screen->area).adjusted(roll(-300.0, 300.0), roll(-300.0, 300.0), roll(-300.0, 300.0), roll(-300.0, 300.0))};
            const ElectricBorder border(ElectricBorder(roll(4) ? roll(4) * 2 : roll(10)));
            check("an edge for a panel", a.createEdgeForClient(&panel, border) == b.createEdgeForClient(&panel, border));
        }
        compareEdges(a, b, "an edge");
        if (a.m_edges.size() != b.m_edges.size() || a.m_edges.empty()) {
            continue;
        }

        Window moving{&screens[0], RectF()};
        const Rect all = workspace()->geometry();
        QPoint near = all.center();
        std::chrono::microseconds now(0);
        for (int step = 0; step < 60; ++step) {
            if (roll(8) == 0) {
                // Something else about an edge changes.
                const int i = roll(a.m_edges.size());
                const bool active = roll(5), blocked = roll(6) == 0, switches = roll(2);
                const auto change = [&](auto &edge) {
                    edge.pointerActive = active;
                    edge.m_blocked = blocked;
                    edge.switches = switches;
                    edge.m_reserved = 1;
                    if (edge.unblock) {
                        edge.unblock();
                    }
                };
                change(*a.m_edges[i]);
                change(*b.m_edges[i]);
                theEffects.full = roll(6) == 0;
                moving.allowed = roll(3);
                workspace()->moving = roll(3) ? nullptr : &moving;
                vds->wraps = roll(2);
                vds->follows = roll(5);
                vds->columns = 1 + roll(4);
                vds->rows = 1 + roll(3);
            }
            if (roll(6) == 0) {
                // To some edge, often its outermost corner or pixel.
                const Rect edge = a.m_edges[roll(a.m_edges.size())]->m_approachGeometry;
                near = QPoint(roll(2) ? edge.left() : edge.right() - 1, roll(2) ? edge.top() : edge.bottom() - 1);
                if (roll(2)) {
                    near = edge.center();
                }
            } else if (roll(3) == 0) {
                near += QPoint(roll(40) - 20, roll(40) - 20);
            }
            const QPointF pos = QPointF(near) + (roll(2) ? QPointF(roll(-0.6, 0.6), roll(-0.6, 0.6)) : QPointF());
            now += roll(2) ? std::chrono::microseconds(roll(200000)) : roll(2) ? std::chrono::microseconds(delay) : std::chrono::microseconds(cooldown - delay);
            // Both start from the same desktop.
            VirtualDesktop *start = &desktops[roll(vds->rows) * 4 + roll(vds->columns)];
            vds->current = start;
            a.handlePointerMotion(pos, now);
            VirtualDesktop *end = std::exchange(vds->current, start);
            b.handlePointerMotion(pos, now);
            check("the desktop", vds->current == end);
            switched += end != start;
            compareEdges(a, b, "an edge after moving");
        }
        for (const auto &edge : a.m_edges) {
            triggered += edge->handled;
        }
        // Panels that lose their edge show up, everything else is made again.
        setup(a);
        const int shown = std::exchange(panels[0].shown, 0) + std::exchange(panels[1].shown, 0) + std::exchange(panels[2].shown, 0);
        setup(b);
        check("showing panels", shown == panels[0].shown + panels[1].shown + panels[2].shown);
        compareEdges(a, b, "an edge that was made again");
        workspace()->moving = nullptr;
        theEffects.full = false;
    }
    printf("%d edges triggered, %d other desktops\n", triggered, switched);
    differences += triggered < 1000 || switched < 100;
}

template<typename Edges>
static std::pair<double, double> times()
{
    workspace()->screens = {&screens[0], &screens[1], &screens[2]};
    screens[0].area = Rect(0, 0, 1920, 1080);
    screens[1].area = Rect(1920, 0, 2560, 1440);
    screens[2].area = Rect(4480, 200, 1080, 1920);
    Edges edges;
    const double make = nanoseconds([&] { edges.recreateEdges(); });
    for (auto &edge : edges.m_edges) {
        edge->m_reserved = 1;
    }
    std::chrono::microseconds now(0);
    int x = 0;
    const double move = nanoseconds([&] {
        now += std::chrono::milliseconds(8);
        edges.handlePointerMotion(QPointF(x++ % 5000, 20), now);
        for (auto &edge : edges.m_edges) {
            edge->news.clear();
        }
    });
    return {make, move};
}

int main()
{
    screenEdges();
    printf("edges: %d differences\n", differences);
    const auto before = times<Original::ScreenEdges>();
    const auto after = times<Ours::ScreenEdges>();
    printTimesHeader();
    printTimes("edges of three screens", before.first, after.first);
    printTimes("moving the pointer", before.second, after.second);
    return differences != 0;
}
