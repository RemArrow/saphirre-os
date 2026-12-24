// Looks for the next screen in every direction, and unplugs screens under windows, with KWin's original code and with ours.
// Both are cut out of workspace.cpp and placementtracker.cpp. See tests/facet/compare.sh.
#include <QtCore>
#include <ranges>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/displays.h"

using namespace KWin;

struct LogicalOutput
{
    Rect area;
    QString id;
    Rect geometry() const { return area; }
    QString uuid() const { return id; }
};
struct Window
{
    // How it is, and what was done to it
    LogicalOutput *screen;
    RectF place, before, beforeFull;
    MaximizeMode maximized;
    QuickTileMode tile;
    bool fullscreen, wantsFullscreen;
    uint32_t handled;
    bool operator==(const Window &) const = default;

    const LogicalOutput *moveResizeOutput() const { return screen; }
    RectF moveResizeGeometry() const { return place; }
    MaximizeMode requestedMaximizeMode() const { return maximized; }
    QuickTileMode requestedQuickTileMode() const { return tile; }
    RectF geometryRestore() const { return before; }
    RectF fullscreenGeometryRestore() const { return beforeFull; }
    bool isRequestedFullScreen() const { return wantsFullscreen; }
    bool isFullScreen() const { return fullscreen; }
    uint32_t interactiveMoveResizeCount() const { return handled; }
    void setQuickTileMode(QuickTileMode mode, const QPointF &) { tile = mode; }
    void setMaximize(bool vertically, bool horizontally) { maximized = MaximizeMode(int(vertically) | int(horizontally) << 1); }
    void setFullScreen(bool full) { fullscreen = wantsFullscreen = full; }
    void moveResize(const RectF &rect) { place = rect; }
    void setGeometryRestore(const RectF &rect) { before = rect; }
    void setFullscreenGeometryRestore(const RectF &rect) { beforeFull = rect; }
};
static bool operator==(const LogicalOutput &a, const LogicalOutput &b) { return &a == &b; }

struct WorkspaceFacts
{
    QList<LogicalOutput *> m_outputs;
    QList<LogicalOutput *> outputs() const { return m_outputs; }
};
struct TrackerFacts
{
#include "screens-data.inc"
    WorkspaceFacts *m_workspace;
    QString m_currentKey;
    QList<Window *> m_savedWindows;
    QHash<QString, QHash<Window *, WindowData>> m_data;
    QHash<Window *, WindowData> m_lastRestoreData;
    void inhibit() {}
    void uninhibit() {}
};
#define CLASSES                                                                                                      \
    struct Workspace : WorkspaceFacts                                                                                \
    {                                                                                                                \
        enum Direction { DirectionNorth, DirectionEast, DirectionSouth, DirectionWest, DirectionPrev, DirectionNext }; \
        LogicalOutput *findOutput(LogicalOutput *reference, Direction direction, bool wrapAround) const;             \
    };                                                                                                               \
    struct PlacementTracker : TrackerFacts                                                                           \
    {                                                                                                                \
        WindowData dataForWindow(Window *window) const;                                                              \
        void restore(const QString &key);                                                                            \
    };
namespace Before
{
CLASSES
#include "screens-old.inc"
}
namespace After
{
CLASSES
#include "screens-new.inc"
}

static bool same(const TrackerFacts::WindowData &a, const TrackerFacts::WindowData &b)
{
    return a.outputUuid == b.outputUuid && a.geometry == b.geometry && a.maximize == b.maximize && a.quickTile == b.quickTile && a.geometryRestore == b.geometryRestore
        && a.fullscreen == b.fullscreen && a.fullscreenGeometryRestore == b.fullscreenGeometryRestore && a.interactiveMoveResizeCount == b.interactiveMoveResizeCount;
}

int main()
{
    const auto count = [](bool same, const char *what) {
        if (!same && ++differences <= 10) {
            printf("differs: %s\n", what);
        }
    };
    long found = 0, stayed = 0, circles = 0;
    for (int round = 0; round < 300000; ++round) {
        std::vector<LogicalOutput> screens(1 + roll(6));
        const int step = roll(2) ? 100 : 1; // Mostly in a grid, where edges meet
        for (LogicalOutput &screen : screens) {
            screen.area = Rect((roll(4000) - 2000) / step * step, (roll(3000) - 1500) / step * step, (step + roll(2500)) / step * step, (step + roll(1500)) / step * step);
        }
        WorkspaceFacts facts;
        for (LogicalOutput &screen : screens) {
            facts.m_outputs << &screen;
        }
        const auto first = [](const Rect &a, const Rect &b) { return a.bottom() <= b.top() || (a.top() < b.bottom() && a.left() < b.left()); };
        if (screens.size() > 2) {
            const Rect &a = screens[0].area, &b = screens[1].area, &c = screens[2].area;
            circles += first(a, b) && first(b, c) && first(c, a);
        }
        const Before::Workspace before{facts};
        const After::Workspace after{facts};
        for (LogicalOutput &screen : screens) for (int direction = 0; direction < 6; ++direction) for (bool wrap : {false, true}) {
            const LogicalOutput *next = before.findOutput(&screen, Before::Workspace::Direction(direction), wrap);
            count(next == after.findOutput(&screen, After::Workspace::Direction(direction), wrap), "next screen");
            found++;
            stayed += next == &screen;
        }
    }
    printf("300000 desks: %ld times the next screen, %ld times there was none; %ld with three screens in a circle\n", found, stayed, circles);

    long restored = 0, left = 0;
    for (int round = 0; round < 300000; ++round) {
        LogicalOutput screens[]{{Rect(0, 0, 1920, 1080), QStringLiteral("a")}, {Rect(1920, 0, 1920, 1080), QStringLiteral("b")}, {Rect(0, 1080, 1920, 1080), QStringLiteral("c")}};
        // Few different values, so that they are often the same.
        const auto window = [&] {
            static const QuickTileFlag tiles[]{QuickTileFlag::None, QuickTileFlag::Left, QuickTileFlag::Custom, QuickTileFlag::Horizontal};
            const bool full = roll(8) == 0;
            return Window{&screens[roll(3)], RectF(roll(5), 0, 100, 100), RectF(roll(5), 0, 50, 50), RectF(roll(5), 0, 60, 60), MaximizeMode(roll(3) ? 0 : roll(4)), tiles[roll(2) ? 0 : roll(4)],
                          full, roll(20) ? full : !full, uint32_t(roll(3) == 0)};
        };
        Window ours[2]{window(), window()}, original[2]{ours[0], ours[1]};
        WorkspaceFacts workspace;
        for (LogicalOutput &screen : screens) {
            if (roll(3)) {
                workspace.m_outputs << &screen;
            }
        }
        // The same memories for both, each about its own windows.
        TrackerFacts before{&workspace, QStringLiteral("now"), {&original[0], &original[1]}}, after{&workspace, QStringLiteral("now"), {&ours[0], &ours[1]}};
        for (int i = 0; i < 2; ++i) {
            for (const QString &key : {QStringLiteral("now"), QStringLiteral("then"), QStringLiteral("last")}) {
                Window past = roll(2) ? ours[i] : window();
                if (roll(3) == 0) {
                    past.tile = QuickTileFlag::Custom;
                }
                const auto data = Before::PlacementTracker{before}.dataForWindow(&past);
                if (roll(6) == 0) {
                    continue; // it wasn't there yet
                }
                (key == u"last" ? before.m_lastRestoreData : before.m_data[key])[&original[i]] = data;
                (key == u"last" ? after.m_lastRestoreData : after.m_data[key])[&ours[i]] = data;
            }
        }
        const Window old = original[0];
        Before::PlacementTracker first{before};
        After::PlacementTracker second{after};
        // There and back again
        for (const QString &key : {QStringLiteral("then"), QStringLiteral("now")}) {
            first.restore(key);
            second.restore(key);
            for (int i = 0; i < 2; ++i) {
                count(original[i] == ours[i], "window");
                count(same(first.m_data[key][&original[i]], second.m_data[key][&ours[i]]), "what is kept in mind");
                count(first.m_lastRestoreData.contains(&original[i]) == second.m_lastRestoreData.contains(&ours[i])
                          && same(first.m_lastRestoreData[&original[i]], second.m_lastRestoreData[&ours[i]]),
                      "last place");
            }
        }
        (old == original[0] ? left : restored)++;
    }
    printf("300000 desks with two windows: %ld went back, %ld stayed: %d differ\n\n", restored, left, differences);

    printTimesHeader();
    LogicalOutput screens[]{{Rect(0, 0, 1920, 1080), {}}, {Rect(1920, 0, 1920, 1080), {}}, {Rect(0, 1080, 1920, 1080), {}}};
    WorkspaceFacts facts{{&screens[0], &screens[1], &screens[2]}};
    const Before::Workspace before{facts};
    const After::Workspace after{facts};
    printTimes("next screen", nanoseconds([&] { keep(before.findOutput(&screens[0], Before::Workspace::DirectionNext, true)); }),
               nanoseconds([&] { keep(after.findOutput(&screens[0], After::Workspace::DirectionNext, true)); }));
    return differences != 0;
}
