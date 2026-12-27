// Lets KWin's original code and ours decide about the same toplevel windows: what can be done with them, the first values, what is in
// a configure, where a commit puts them, who draws the frame, and who belongs to whom. All of it is cut out of xdgshellwindow.cpp. Also
// compares Gravity::apply(). See tests/facet/compare.sh.
//
// Not the same: a program can make two of its windows each other's parent. KWin then never comes back from raising or lowering one of
// them. Ours refuses a parent that belongs to the window itself, and here that has to be the only difference.
#include <QtGui>

#include "compare.h"
#include "core/pixelgrid.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/toplevel.h"
#include "utils/common.h"
#include "utils/gravity.h"

#include <climits>
#include <variant>

using namespace KWin;

#undef qCDebug
#define qCDebug(category) QNoDebug()
#define KWIN_BUILD_ACTIVITIES 1
#define connect(...) did("connect")
#define disconnect(...) did("disconnect")

// The enums, as they are in KWin's headers.
#include "toplevels-types.inc"

struct SessionValues
{
    std::optional<QString> outputLayoutId;
    std::optional<QPointF> position;
    std::optional<QSizeF> size;
    std::optional<bool> keepAbove, keepBelow, skipSwitcher, skipPager, skipTaskbar;
    std::optional<MaximizeMode> maximizeMode;
    std::optional<bool> fullscreen, minimized;
    std::optional<DecorationPolicy> decorationPolicy;
    std::optional<QStringList> desktops, activities;
    std::optional<QString> shortcut;
    std::optional<bool> excludeFromCapture;
};

static struct
{
    Qt::Edges anchors;
    RectF drawn, wanted, area;
    QMarginsF borders;
    QSizeF least, most;
    QString layout;
    SessionValues values;
    int role, wish, oldWish, placement, fullscreenRule, maximizeRule, minimizeRule, requestedMaximize, now;
    bool session, saved, panelFocus, positionSet, underCursor, fixedPosition, fixedSize, plugin, shadows, frameFails, waiting, closed, ready, active,
        suspended, fullscreen, requestedFullscreen, moving, tiled, elsewhere, answers, everywhere, confined, moveEnabled;
} facts;
struct Options
{
    bool interactiveWindowMoveEnabled() const { return facts.moveEnabled; }
};
static Options theOptions, *options = &theOptions;

static std::vector<QString> events;
template<typename... T>
static void did(const char *what, const T &...values)
{
    QString line;
    QDebug stream(&line);
    stream << what;
    (stream << ... << values);
    events.push_back(line);
}

namespace Original
{
#include "toplevels-world.h"
#include "toplevels-old.inc"
}
namespace KWin
{
namespace Now
{
#include "toplevels-world.h"
#include "toplevels-new.inc"
}
}

static double number() { return roll(3) ? roll(5000) / 4.0 - 200 : roll(-300, 3000); }
static RectF box() { return RectF(number(), number(), roll(6) ? std::abs(number()) : 0, roll(6) ? std::abs(number()) : 0); }
template<typename T>
static std::optional<T> maybe(T value) { return roll(2) ? std::optional<T>(value) : std::nullopt; }

static void furnish()
{
    facts.anchors = Qt::Edges(roll(16));
    facts.drawn = box();
    facts.wanted = box();
    facts.area = box();
    facts.borders = roll(3) ? QMarginsF(roll(9), roll(40), roll(9), roll(9)) : QMarginsF();
    facts.least = QSizeF(20, roll(2) ? 20 : 400);
    facts.most = QSizeF(roll(2) ? 20 : 500, roll(2) ? 400 : INT_MAX);
    facts.layout = QString::number(roll(2));
    const auto some = [] { return maybe(roll(2) == 0); };
    QStringList ids;
    for (int i = roll(4); i > 0; --i) {
        ids << QString::number(roll(7));
    }
    facts.values = {maybe(QString::number(roll(2))), maybe(QPointF(number(), number())), maybe(box().size()), some(), some(), some(), some(), some(),
                    maybe(MaximizeMode(roll(4))), some(), some(), maybe(DecorationPolicy(roll(4))), maybe(ids), maybe(QStringList{QStringLiteral("there")}), maybe(QStringLiteral("F9")), some()};
    for (int *one : {&facts.role, &facts.wish, &facts.oldWish, &facts.placement, &facts.fullscreenRule, &facts.maximizeRule, &facts.minimizeRule, &facts.requestedMaximize, &facts.now}) {
        *one = roll(64);
    }
    facts.role %= 8, facts.wish %= 4, facts.oldWish %= 3, facts.placement %= 3, facts.requestedMaximize %= 4;
    facts.fullscreenRule %= 8, facts.maximizeRule %= 16, facts.minimizeRule %= 8;
    for (bool *one : {&facts.session, &facts.saved, &facts.panelFocus, &facts.positionSet, &facts.underCursor, &facts.fixedPosition, &facts.fixedSize, &facts.plugin, &facts.shadows, &facts.frameFails,
                      &facts.waiting, &facts.closed, &facts.ready, &facts.active, &facts.suspended, &facts.fullscreen, &facts.requestedFullscreen, &facts.moving, &facts.tiled, &facts.elsewhere, &facts.answers, &facts.everywhere, &facts.confined, &facts.moveEnabled}) {
        *one = roll(2);
    }
    // What mostly isn't so, or nothing else would ever happen.
    for (bool *one : {&facts.closed, &facts.fixedPosition, &facts.fixedSize, &facts.frameFails, &facts.fullscreen, &facts.requestedFullscreen, &facts.moving}) {
        *one = *one && roll(2);
    }
    facts.plugin = facts.plugin || roll(4);
}

template<typename World>
static QString run(World &windows, int what, int with, int value)
{
    auto &window = *windows[with];
    using Window = std::remove_reference_t<decltype(window)>;
    switch (what) {
    case 0:
        return QString::asprintf("%d%d%d%d%d%d%d", window.isMovable(), window.isMovableAcrossScreens(), window.isResizable(), window.isFullScreenable(), window.isMaximizable(), window.isMinimizable(), window.acceptsFocus());
    case 1: {
        const auto configure = window.sendRoleConfigure();
        QString line;
        QDebug(&line) << configure->bounds << int(typename decltype(window.event.gravity)::Kind(configure->gravity)) << configure->serial << configure->scale;
        delete static_cast<std::remove_reference_t<decltype(window.event)> *>(configure);
        return line;
    }
    case 2:
        window.handleRoleCommit();
        break;
    case 3:
        window.doSetActive();
        window.doSetFullScreen();
        window.doSetMaximized();
        window.doSetQuickTileMode();
        window.doSetSuspended();
        break;
    case 4:
        window.handleStatesAcknowledged(decltype(Window::m_nextStates)::fromInt(value));
        break;
    case 5:
        window.initialize();
        break;
    case 6:
        window.updateCapabilities();
        break;
    case 7:
        window.updateRole(&window.plasma);
        break;
    case 8:
        window.configureDecoration();
        break;
    case 9:
        window.shell.parent = value % 4 == 3 ? nullptr : &windows[value % 4]->shell;
        window.handleTransientForChanged();
        break;
    }
    return QString::asprintf("%x %x %x %d %d", int(window.m_nextStates), int(window.m_acknowledgedStates), int(window.m_capabilities), int(window.m_windowType), window.m_isTransient);
}

template<typename World>
static void start(World &windows)
{
    windows.clear();
    for (int i = 0; i < 3; ++i) {
        auto &window = windows.emplace_back(std::make_unique<typename World::value_type::element_type>());
        window->number = window->own.number = i;
        window->shell.mine = &window->own;
    }
}

// The same for both.
template<typename Window>
static void prepare(Window &window, const std::array<int, 12> &random, const RectF &a, const RectF &b, const RectF &c)
{
    using Gravity = decltype(window.event.gravity);
    window.m_plasmaShellSurface = random[0] % 2 ? &window.plasma : nullptr;
    window.m_xdgDecoration = random[1] % 2 ? &window.frame : nullptr;
    window.m_serverDecoration = random[2] % 2 ? &window.oldFrame : nullptr;
    window.m_windowType = WindowType(random[3] % 20 - 1);
    window.m_decorationPolicy = DecorationPolicy(random[4] % 4);
    window.m_spontaneousGravity = Gravity(typename Gravity::Kind(random[5] % 9));
    window.m_configureGravity = Gravity(typename Gravity::Kind(random[6] % 9));
    window.event.gravity = Gravity(typename Gravity::Kind(random[7] % 9));
    window.event.bounds = a;
    window.event.states = decltype(window.event.states)::fromInt(random[8] % 1024);
    window.m_initialStates = decltype(window.event.states)::fromInt(random[9] % 8);
    window.m_nextTargetScale = std::array{1.0, 1.25, 1.5, 2.0}[random[10] % 4];
    window.m_isTransient = random[11] % 2;
    window.m_isUnrestricted = random[11] % 3 == 0;
    window.m_isMinimized = random[11] % 5 == 0;
    window.m_isInitialized = random[11] % 7 > 2;
    window.m_frameGeometry = b;
    window.m_windowGeometry = c;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 60000;
    int steps = 0, circles = 0, lines = 0;
    QSet<QString> kinds;
    for (int round = 0; round < rounds; ++round) {
        start(Original::all);
        start(Now::all);
        for (int step = 0; step < 10; ++step) {
            ++steps;
            furnish();
            const int what = roll(10), with = roll(3), value = roll(1024);
            std::array<int, 12> random;
            for (int &one : random) {
                one = roll(1 << 20);
            }
            const RectF a = box(), b = box(), c = roll(4) ? box() : facts.drawn;
            if (what != 9) {
                prepare(*Original::all[with], random, a, b, c);
                prepare(*Now::all[with], random, a, b, c);
            }
            // The original makes circles of parents. Ours refuses them, and that has to be all.
            if (what == 9 && value % 4 != 3) {
                const Original::XdgToplevelWindow *ancestor = Original::all[value % 4].get();
                while (ancestor && ancestor->number != with) {
                    ancestor = ancestor->transientFor();
                }
                if (ancestor) {
                    ++circles;
                    const auto child = Now::all[with].get();
                    child->shell.parent = &Now::all[value % 4]->shell;
                    child->handleTransientForChanged();
                    differences += child->transientFor() || child->m_isTransient;
                    // Without a parent, both are alike again.
                    child->shell.parent = nullptr;
                    Original::all[with]->shell.parent = nullptr;
                    Original::all[with]->handleTransientForChanged();
                    continue;
                }
            }
            events.clear();
            const auto first = run(Original::all, what, with, value);
            const auto firstEvents = events;
            events.clear();
            const auto second = run(Now::all, what, with, value);
            lines += firstEvents.size();
            for (const auto &event : firstEvents) {
                kinds.insert(event.section(QChar('"'), 0, 1).section(QChar(' '), 0, 1));
            }
            if (first != second || firstEvents != events) {
                if (++differences < 6) {
                    printf("differ: round %d, step %d, kind %d: %s, %s\n", round, step, what, qPrintable(first), qPrintable(second));
                    for (size_t i = 0; i < std::max(firstEvents.size(), events.size()); ++i) {
                        const auto before = i < firstEvents.size() ? firstEvents[i] : QString(), after = i < events.size() ? events[i] : QString();
                        if (before != after) {
                            printf("    %s | %s\n", qPrintable(before), qPrintable(after));
                        }
                    }
                }
            }
        }
    }
    printf("%d steps with %d things done, %d circles of parents refused, %d differ\n", steps, lines, circles, differences);

    int places = 0;
    for (int i = 0; i < rounds * 10; ++i) {
        ++places;
        const Gravity::Kind kind = Gravity::Kind(roll(9));
        const RectF window = box(), bounds = box();
        const RectF before = Original::Gravity(Original::Gravity::Kind(kind)).apply(window, bounds), after = Gravity(kind).apply(window, bounds);
        if (memcmp(&before, &after, sizeof(before)) != 0 && ++differences < 6) {
            printf("differ: gravity %d\n", kind);
        }
    }
    printf("%d places by gravity, %d differ\n", places, differences);

    printTimesHeader();
    start(Original::all);
    start(Now::all);
    do {
        furnish();
    } while (facts.closed || facts.moving || facts.fullscreen || !facts.answers);
    std::array<int, 12> random{};
    prepare(*Original::all[0], random, box(), box(), box());
    prepare(*Now::all[0], random, box(), box(), box());
    for (const auto &[name, what] : {std::pair{"what is possible", 0}, {"configure", 1}, {"commit", 2}, {"states", 3}, {"first values", 5}}) {
        const auto time = [&](auto &world) {
            return nanoseconds([&] {
                events.clear();
                keep(run(world, what, 0, 3));
            });
        };
        const double before = time(Original::all), after = time(Now::all);
        printTimes(name, before, after);
    }
    return differences != 0;
}
