// Moves the pointer over several screens, with KWin's original code and with ours: held at their edges, kept or locked in
// its place by a program, and put back when screens change. And puts tablets on screens. Both are cut out of
// pointer_input.cpp and tablet_input.cpp. See tests/facet/compare.sh.
//
// Two things differ on purpose. KWin notes the time of a movement before it asks how long ago the last one was, so its
// edges never forget anything. Here, both are told the right time. And if a tablet's screen is gone, KWin looks for the
// next one behind the end of the list, in memory that belongs to nobody. Ours takes the first one, and the original isn't
// asked. Ours also adds up pushes at an edge in another order, so there the last digits may differ.
#include <QtCore>
#include <cmath>

#include "compare.h"
#include "core/region.h"
#include "core/regionbridge.h"
#include "effect/globals.h"
#include "facet/aim.h"
#include "facet/desk.h"

namespace Facet = KWin::Facet;
using KWin::flooredPoint, KWin::Rect, KWin::RectF, KWin::RegionBridge, KWin::RegionF;

struct Facts
{
    std::vector<RectF> screens;
    std::optional<RegionF> confinement, lock;
    std::optional<QPointF> hint;
    RectF inside; // of the window with the pointer
    int pulled = 0, barrier = 100;
    bool corners, hidden, placeholder, constraints, active, focused, entered, tablets[3];
    QString tabletScreens[3];
    std::chrono::microseconds time{0};
};
static Facts facts;

struct Deed
{
    std::string_view what;
    double x, y;
};
static std::vector<Deed> deeds;
static bool quiet = false; // to measure the time
static void did(std::string_view what, double x, double y = 0)
{
    if (!quiet) {
        deeds.emplace_back(what, x, y);
    }
}
static void did(std::string_view what, const QPointF &at) { did(what, at.x(), at.y()); }

namespace Before
{
#include "aim-world.h"
#include "aim-old.inc"
}
namespace After
{
#include "aim-world.h"
#include "aim-new.inc"
}

static double part(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(from, to); }

static RegionF someRegion()
{
    RegionF region;
    for (int i = roll(4); i >= 0; --i) {
        region = region.united(RectF(part(-20, 300), part(-20, 300), part(0, 300), part(0, 300)));
    }
    return region;
}

static void changeScreens()
{
    const double width = roll(3) ? 1920 : roll(1200., 1600.), height = roll(3) ? 1080 : roll(700., 900.);
    facts.screens = {RectF(0, 0, width, height), RectF(width, roll(400) - 200, 1920, 1080), RectF(roll(300), height, 2560, 1440), RectF(-800, 0, 799.5, 600.3)};
    facts.screens.resize(1 + roll(4));
    std::ranges::shuffle(facts.screens, dice);
    Before::theWorkspace.m_outputs.clear();
    After::theWorkspace.m_outputs.clear();
    for (size_t i = 0; i < facts.screens.size(); ++i) {
        Before::theWorkspace.m_outputs.append(&Before::outputs[i]);
        After::theWorkspace.m_outputs.append(&After::outputs[i]);
    }
}

static void change()
{
    facts.pulled = roll(3) ? 0 : 1 + roll(2), facts.barrier = roll(4) ? 100 : roll(300);
    facts.corners = roll(2), facts.hidden = roll(2), facts.placeholder = roll(4) == 0, facts.constraints = roll(3);
    facts.active = roll(8), facts.focused = roll(8), facts.entered = roll(8);
    Before::theWorkspace.window.own = roll(8) ? &Before::theSurface : nullptr;
    After::theWorkspace.window.own = Before::theWorkspace.window.own ? &After::theSurface : nullptr;
    const RectF &screen = facts.screens[roll(facts.screens.size())];
    facts.inside = RectF(screen.left() + part(0, 1200), screen.top() + part(0, 700), part(0, 500), part(0, 500));
    facts.confinement = roll(3) ? std::nullopt : std::optional(someRegion()), facts.lock = roll(8) ? std::nullopt : std::optional(someRegion());
    facts.hint = roll(2) ? std::nullopt : std::optional(QPointF(part(-100, 500), part(-100, 500)));
}

int main()
{
    long motions = 0, held = 0, crossings = 0, caged = 0, locked = 0, tablets = 0, inexact = 0;
    double largest = 0;
    const auto compare = [&](const char *name, const std::vector<Deed> &before, const std::vector<Deed> &after) {
        const auto near = [&](const Deed &a, const Deed &b) {
            const double off = std::max(std::abs(a.x - b.x), std::abs(a.y - b.y));
            largest = std::max(largest, off), inexact += off != 0;
            return a.what == b.what && off < 1e-7;
        };
        if (!std::ranges::equal(before, after, near) && ++differences <= 8) {
            printf("%s differs:\n", name);
            for (const auto *deeds : {&before, &after}) {
                printf("   ");
                for (const Deed &deed : *deeds) {
                    printf(" %s %.17g %.17g,", deed.what.data(), deed.x, deed.y);
                }
                printf("\n");
            }
        }
    };
    for (int round = 0; round < 20000; ++round) {
        changeScreens(), change();
        Before::PointerInputRedirection before;
        After::PointerInputRedirection after;
        Before::TabletInputRedirection pen;
        After::TabletInputRedirection ourPen;
        before.m_pos = after.m_pos = facts.screens[0].center();
        double x = 0, y = 0;
        const auto both = [&](const char *name, auto &&act) {
            deeds.clear();
            act(before, pen);
            did("place", before.m_pos), did("state", before.m_confined, before.m_locked);
            static std::vector<Deed> original;
            std::swap(original, deeds);
            deeds.clear();
            act(after, ourPen);
            did("place", after.m_pos), did("state", after.m_confined, after.m_locked);
            compare(name, original, deeds);
            after.m_pos = before.m_pos; // so that last digits don't add up
        };
        for (int step = 0; step < 200; ++step) {
            facts.time += std::chrono::microseconds(roll(200000));
            if (roll(25) == 0) {
                x = roll(-40., 40.), y = roll(-40., 40.);
                change();
            }
            const QPointF from = before.m_pos;
            const int kind = roll(40);
            if (kind == 0) {
                changeScreens();
                both("other screens", [](auto &pointer, auto &) { pointer.updateAfterScreenChange(); });
            } else if (kind == 1) {
                both("breaking constraints", [](auto &pointer, auto &) { pointer.breakPointerConstraints(pointer.focus() ? pointer.focus()->surface() : nullptr); });
            } else if (kind == 2) {
                const QPointF to(part(-1000, 4500), part(-500, 2700));
                both("tablet", [&](auto &, auto &tablet) { tablet.setPosition(nullptr, to), did("pen", tablet.m_lastPosition); });
            } else if (kind == 3) {
                ++tablets;
                for (int i = 0; i < 3; ++i) {
                    facts.tablets[i] = roll(3) || i == 0;
                    facts.tabletScreens[i] = roll(3) ? QString::number(roll(facts.screens.size())) : QString();
                }
                const Facts start = facts;
                both("tablet's screen", [&](auto &, auto &tablet) { facts = start, tablet.trackNextOutput(); });
            } else {
                ++motions;
                const QPointF motion = roll(50) ? QPointF(x + roll(-3., 3.), roll(9) ? y + roll(-3., 3.) : 0) : QPointF();
                const QPointF to = roll(50) ? from + motion : roll(2) ? from + QPointF(1e-13, 0) : QPointF(part(-1000, 4500), part(-500, 2700));
                both("motion", [&](auto &pointer, auto &) { pointer.updatePosition(to, motion, facts.time); });
                const RectF &screen = facts.screens[Before::theWorkspace.outputAt(from)->number];
                crossings += !screen.contains(before.m_pos), held += screen.contains(before.m_pos) && !screen.contains(to);
                caged += before.m_confined && before.m_pos != to, locked += before.m_locked;
                before.m_lastMoveTime = facts.time;
                both("constraints", [](auto &pointer, auto &) { pointer.updatePointerConstraints(); });
            }
            before.m_lastMoveTime = after.m_lastMoveTime = facts.time;
        }
    }
    // A tablet whose screen was unplugged
    changeScreens();
    facts.tablets[0] = true, facts.tabletScreens[0] = QStringLiteral("gone");
    After::TabletInputRedirection().trackNextOutput();
    differences += facts.tabletScreens[0] != QStringLiteral("0");
    printf("%ld motions (held at an edge %ld times, went on %ld times, kept by a program %ld times, locked %ld times) and %ld times tablets,\n"
           "%ld numbers with other last digits, by %.1e at most, %d differ\n\n", motions, held, crossings, caged, locked, tablets, inexact, largest, differences);

    printTimesHeader();
    quiet = true;
    facts.screens = {RectF(0, 0, 1920, 1080), RectF(1920, 0, 2560, 1440)};
    Before::theWorkspace.m_outputs = {&Before::outputs[0], &Before::outputs[1]}, After::theWorkspace.m_outputs = {&After::outputs[0], &After::outputs[1]};
    facts.pulled = 0, facts.barrier = 100, facts.focused = false, facts.hidden = false;
    Before::PointerInputRedirection before;
    After::PointerInputRedirection after;
    const auto timed = [&](const char *name, const QPointF &from, const QPointF &by) {
        const auto one = [&](auto &pointer) {
            return nanoseconds([&] {
                pointer.m_pos = from;
                pointer.updatePosition(from + by, by, facts.time);
                keep(pointer.m_pos);
            });
        };
        printTimes(name, one(before), one(after));
    };
    timed("motion on a screen", QPointF(500, 500), QPointF(3, 4));
    timed("motion at the edge", QPointF(1919, 500), QPointF(3, 4));
    return differences != 0;
}
