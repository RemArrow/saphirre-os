// When the pointer can use an edge of the screen, and which edges are reserved for an action or for switching desktops, with
// KWin's original code and with ours. Both are cut out of screenedge.cpp. See tests/facet/compare.sh.
#include <QtCore>
#include <memory>

#include "compare.h"
#include "effect/globals.h"
#include "facet/edgeuse.h"

using namespace KWin;
namespace Facet = KWin::Facet;

struct VirtualDesktop
{
};
static VirtualDesktop desktops[9];
struct VirtualDesktopManager
{
    int current = 0;
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager all;
        return &all;
    }
    VirtualDesktop *currentDesktop(void *) const { return &desktops[current]; }
    VirtualDesktop *move(VirtualDesktop *from, int dx, int dy, bool wrap) const
    {
        const int number = from - desktops;
        int x = number % 3 + dx, y = number / 3 + dy;
        x = wrap ? (x + 3) % 3 : std::clamp(x, 0, 2);
        y = wrap ? (y + 3) % 3 : std::clamp(y, 0, 2);
        return &desktops[y * 3 + x];
    }
    VirtualDesktop *toLeft(VirtualDesktop *from, bool wrap) const { return move(from, -1, 0, wrap); }
    VirtualDesktop *toRight(VirtualDesktop *from, bool wrap) const { return move(from, 1, 0, wrap); }
    VirtualDesktop *above(VirtualDesktop *from, bool wrap) const { return move(from, 0, -1, wrap); }
    VirtualDesktop *below(VirtualDesktop *from, bool wrap) const { return move(from, 0, 1, wrap); }
};
struct Window
{
    bool resizing;
    bool isInteractiveResize() const { return resizing; }
};
// The pointer, the seat, the options and the workspace, all in one.
struct Around
{
    bool constrained, dragging, pressed, wraps;
    Window *held;
    static Around *self();
    Around *pointer() { return this; }
    Around *seat() { return this; }
    bool isConstrained() const { return constrained; }
    bool isDragPointer() const { return dragging; }
    bool areButtonsPressed() const { return pressed; }
    bool isRollOverDesktops() const { return wraps; }
    Window *moveResizeWindow() const { return held; }
};
static Around around, *options = &around;
Around *Around::self() { return &around; }
using Workspace = Around;
static Around *input() { return &around; }
static Around *waylandServer() { return &around; }
static Around *workspace() { return &around; }
// Says None for an entry that isn't there.
struct KConfigGroup
{
    QString text;
    QString readEntry(const char *, const char *other) const { return text.isNull() ? QString::fromUtf8(other) : text; }
};

#define CLASSES                                                                                                         \
    struct ScreenEdges;                                                                                                 \
    struct Edge                                                                                                         \
    {                                                                                                                   \
        ScreenEdges *m_edges = nullptr;                                                                                 \
        ElectricBorder m_border = ElectricNone;                                                                         \
        ElectricBorderAction m_action = ElectricActionNone, m_touchAction = ElectricActionNone;                         \
        QList<int> m_callBacks, m_touchCallbacks;                                                                       \
        Window *m_client = nullptr;                                                                                     \
        void *m_output = nullptr;                                                                                       \
        bool m_blocked = false;                                                                                         \
        int m_reserved = 0;                                                                                             \
        QStringList news;                                                                                               \
        ElectricBorder border() const { return m_border; }                                                              \
        bool isLeft() const { return m_border == ElectricLeft || m_border == ElectricTopLeft || m_border == ElectricBottomLeft; } \
        bool isRight() const { return m_border == ElectricRight || m_border == ElectricTopRight || m_border == ElectricBottomRight; } \
        bool isTop() const { return m_border == ElectricTop || m_border == ElectricTopLeft || m_border == ElectricTopRight; } \
        bool isBottom() const { return m_border == ElectricBottom || m_border == ElectricBottomLeft || m_border == ElectricBottomRight; } \
        bool isCorner() const { return (isLeft() || isRight()) && (isTop() || isBottom()); }                            \
        bool isScreenEdge() const { return m_border == ElectricLeft || m_border == ElectricRight || m_border == ElectricTop || m_border == ElectricBottom; } \
        void reserve() { ++m_reserved, news << "reserve"; }                                                             \
        void unreserve() { --m_reserved, news << "unreserve"; }                                                         \
        void setAction(ElectricBorderAction action) { m_action = action, news << QStringLiteral("action %1").arg(int(action)); } \
        void setTouchAction(ElectricBorderAction action) { m_touchAction = action, news << QStringLiteral("touch %1").arg(int(action)); } \
        bool activatesForPointer() const;                                                                               \
        bool activatesForTouchGesture() const;                                                                          \
    };                                                                                                                  \
    struct ScreenEdges                                                                                                  \
    {                                                                                                                   \
        std::vector<std::unique_ptr<Edge>> m_edges;                                                                     \
        QMap<ElectricBorder, ElectricBorderAction> m_touchCallbacks;                                                    \
        Qt::Orientations m_virtualDesktopLayout;                                                                        \
        bool switching = false, switchingWindows = false;                                                               \
        bool isDesktopSwitching() const { return switching; }                                                           \
        bool isDesktopSwitchingMovingClients() const { return switchingWindows; }                                       \
        void reserveDesktopSwitching(bool isToReserve, Qt::Orientations o);                                             \
        void setActionForBorder(ElectricBorder border, ElectricBorderAction *oldValue, ElectricBorderAction newValue);  \
        void setActionForTouchBorder(ElectricBorder border, ElectricBorderAction newValue);                             \
    };

namespace Before
{
CLASSES
#include "edgeuse-old.inc"
static ElectricBorderAction action(const KConfigGroup &group) { return electricBorderAction(group.readEntry("Top", "None")); }
}
namespace After
{
CLASSES
#include "edgeuse-new.inc"
static ElectricBorderAction action(const KConfigGroup &group) { return electricBorderAction(group, "Top"); }
}

static void check(bool same, const char *what)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s\n", what);
    }
}

// Every combination there is.
static void uses()
{
    long ready = 0, all = 0;
    Before::ScreenEdges first;
    After::ScreenEdges second;
    Before::Edge before;
    After::Edge after;
    before.m_edges = &first, after.m_edges = &second;
    Window held;
    for (int bits = 0; bits < 1 << 10; ++bits) {
        const auto bit = [bits](int which) { return bool(bits >> which & 1); };
        around = {bit(0), bit(1), bit(2), bit(3), bit(4) ? &held : nullptr};
        held.resizing = bit(5);
        first.switching = second.switching = bit(6), first.switchingWindows = second.switchingWindows = bit(7);
        before.m_client = after.m_client = bit(8) ? &held : nullptr;
        before.m_callBacks = after.m_callBacks = bit(9) ? QList<int>{1} : QList<int>();
        for (int action = 0; action <= ELECTRIC_ACTION_COUNT; ++action) {
            before.m_action = after.m_action = ElectricBorderAction(action);
            for (int border = 0; border <= ElectricNone; ++border) {
                before.m_border = after.m_border = ElectricBorder(border);
                for (int &desktop = VirtualDesktopManager::self()->current = 0; desktop < 9; ++desktop, ++all) {
                    const bool result = before.activatesForPointer();
                    check(result == after.activatesForPointer(), "ready for the pointer");
                    ready += result;
                }
                VirtualDesktopManager::self()->current = 0;
                before.m_touchAction = after.m_touchAction = ElectricBorderAction(action), before.m_blocked = after.m_blocked = bit(0);
                before.m_touchCallbacks = after.m_touchCallbacks = before.m_callBacks;
                check(before.activatesForTouchGesture() == after.activatesForTouchGesture(), "ready for a finger");
            }
        }
    }
    printf("%ld situations, all there are, %ld of them with an edge that is ready\n", all, ready);
}

static void reserved()
{
    long changes = 0;
    for (int round = 0; round < 100000; ++round) {
        Before::ScreenEdges before;
        After::ScreenEdges after;
        for (int i = roll(12); i > 0; --i) {
            const ElectricBorder border = ElectricBorder(roll(ElectricNone + 1));
            before.m_edges.push_back(std::make_unique<Before::Edge>()), after.m_edges.push_back(std::make_unique<After::Edge>());
            before.m_edges.back()->m_border = after.m_edges.back()->m_border = border;
        }
        ElectricBorderAction first[ELECTRIC_COUNT]{}, second[ELECTRIC_COUNT]{};
        for (int step = 0; step < 12; ++step) {
            const ElectricBorder border = ElectricBorder(roll(ELECTRIC_COUNT));
            const ElectricBorderAction action = ElectricBorderAction(roll(2) ? 0 : roll(ELECTRIC_ACTION_COUNT));
            const Qt::Orientations layout(roll(4)), given(roll(4) ? int(layout) : roll(4));
            const bool reserve = roll(2);
            const int what = roll(3);
            const auto change = [&](auto &edges, auto *actions) {
                if (what == 0) {
                    edges.m_virtualDesktopLayout = layout, edges.reserveDesktopSwitching(reserve, given);
                } else if (what == 1) {
                    edges.setActionForBorder(border, &actions[border], action);
                } else {
                    edges.setActionForTouchBorder(border, action);
                }
            };
            change(before, first), change(after, second);
        }
        check(std::ranges::equal(first, second) && before.m_touchCallbacks == after.m_touchCallbacks, "actions");
        for (size_t i = 0; i < before.m_edges.size(); ++i) {
            check(before.m_edges[i]->news == after.m_edges[i]->news && before.m_edges[i]->m_reserved == after.m_edges[i]->m_reserved, "what an edge is told");
            changes += before.m_edges[i]->news.size();
        }
    }
    printf("1200000 changes of actions and desktops, edges were told %ld times\n", changes);
}

static void names()
{
    for (const char *name : {"ShowDesktop", "LOCKSCREEN", "krunner", "ActivityManager", "applicationlauncher", "None", "", " krunner", "krunner2", "\u212arunner", "KRUNNER"}) {
        const KConfigGroup group{QString::fromUtf8(name)};
        check(Before::action(group) == After::action(group), name);
    }
    check(Before::action({}) == After::action({}), "no name");
}

int main()
{
    uses();
    reserved();
    names();
    printf("%d differ\n\n", differences);

    printTimesHeader();
    Before::ScreenEdges first;
    After::ScreenEdges second;
    first.switching = second.switching = true;
    around = {};
    Before::Edge before{&first, ElectricLeft};
    After::Edge after{&second, ElectricLeft};
    printTimes("is an edge ready", nanoseconds([&] { keep(before.activatesForPointer()); }), nanoseconds([&] { keep(after.activatesForPointer()); }));
    return differences != 0;
}
