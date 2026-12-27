// Plugs displays in and out, puts panels at their edges and looks for the display at a place, with KWin's original code and
// with ours. Both are cut out of workspace.cpp and get simple displays and windows. See tests/facet/compare.sh.
#include <QtCore>
#include <ranges>
#include <span>

#include "compare.h"
#include "facet/desk.h"
#include "facet/displays.h"
#include "facet/room.h"
#include "utils/common.h"

using namespace KWin;
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtCriticalMsg)
namespace KWin
{
#include "desk-strut.inc"
}

// Says which text it is and what is in it.
static QString i18nc(const char *context, const char *text, const auto &...parts) { return (QStringList{QString::fromUtf8(context), QString::fromUtf8(text)} << ... << parts).join(u'|'); }
static QString i18n(const char *text) { return i18nc("", text); }

struct BackendOutput
{
    QString id, source, maker, type, serial, connector;
    bool enabled = true, special = false, internal = false;
    QPoint place;
    int references = 0;

    QString uuid() const { return id; }
    QString replicationSource() const { return source; }
    QString manufacturer() const { return maker; }
    QString model() const { return type; }
    QString serialNumber() const { return serial; }
    QString name() const { return connector; }
    bool isEnabled() const { return enabled; }
    bool isNonDesktop() const { return special; }
    bool isInternal() const { return internal; }
    QPoint position() const { return place; }
    QSize modeSize() const { return QSize(1920, 1080); }
    int refreshRate() const { return 60000; }
    int transform() const { return 0; }
    double scale() const { return 1; }
    void setAutoRotateAvailable(bool) {}
    void setAutoBrightnessAvailable(bool) {}
    void unref() { --references; }
};
struct PlaceholderOutput : BackendOutput
{
    PlaceholderOutput(const QSize &, double) { connector = QStringLiteral("Placeholder-1"); }
};
struct LogicalOutput
{
    BackendOutput *backend = nullptr;
    RectF area;
    QString description;
    int changes = 0;

    LogicalOutput(BackendOutput *output)
        : backend(output)
    {
    }
    explicit LogicalOutput(const RectF &area)
        : area(area)
    {
    }
    BackendOutput *backendOutput() const { return backend; }
    Rect geometry() const { return area.rounded(); }
    RectF geometryF() const { return area; }
    void setData(const QPoint &position, const QSize &size, int, int, double, const QString &text) { area = RectF(position, QSizeF(size)), description = text; }
    void changed() { ++changes; }
};

struct VirtualDesktop
{
};
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    QList<VirtualDesktop *> desktops() const { return {}; }
};
struct Window
{
    LogicalOutput *screen;
    RectF strips[4]; // from the top, clockwise
    bool panel;
    int checked = 0;

    bool hasStrut() const { return panel; }
    StrutRect strutRect(StrutArea area) const
    {
        const RectF &strip = strips[std::countr_zero(unsigned(area))];
        return strip.isEmpty() ? StrutRect() : StrutRect(strip, area);
    }
    StrutRects strutRects() const;
    LogicalOutput *output() const { return screen; }
    LogicalOutput *moveResizeOutput() const { return screen; }
    bool isOnAllDesktops() const { return true; }
    QList<VirtualDesktop *> desktops() const { return {}; }
    bool isClient() const { return !panel; }
    void checkWorkspacePosition(const RectF &, LogicalOutput *) { ++checked; }
};
#include "desk-window.inc"

struct Sensor
{
    bool isAvailable() const { return true; }
};
struct PlaceholderInputEventFilter
{
};
struct Around
{
    QList<BackendOutput *> plugged;
    Around *outputBackend() { return this; }
    QList<BackendOutput *> outputs() const { return plugged; }
    void installInputEventFilter(PlaceholderInputEventFilter *) {}
    void stop() {}
};
static Around around;
static Around *kwinApp() { return &around; }
static Around *input() { return &around; }

#define CLASS                                                                                       \
    struct Workspace                                                                                \
    {                                                                                               \
        QList<LogicalOutput *> m_outputs;                                                           \
        QList<Window *> m_windows;                                                                  \
        Rect m_geometry;                                                                            \
        RectF m_workArea;                                                                           \
        StrutRects m_restrictedArea;                                                                \
        QHash<const LogicalOutput *, RectF> m_screenAreas;                                          \
        bool m_inRearrange = false;                                                                 \
        Around m_rearrangeTimer;                                                                    \
        std::unique_ptr<Sensor> m_orientationSensor = std::make_unique<Sensor>();                   \
        std::unique_ptr<Sensor> m_lightSensor = std::make_unique<Sensor>();                         \
        BackendOutput *m_placeholderOutput = nullptr;                                               \
        std::unique_ptr<PlaceholderInputEventFilter> m_placeholderFilter;                           \
                                                                                                    \
        void aboutToRearrange() {}                                                                  \
        void updateOutputs();                                                                       \
        void rearrange(const QHash<Window *, LogicalOutput *> &oldOutputs);                         \
        LogicalOutput *outputAt(const QPointF &pos) const;                                          \
        RectF adjustClientArea(Window *window, const RectF &area) const;                            \
        RectF clientArea(clientAreaOption opt, const LogicalOutput *output) const;                  \
        RectF clientArea(clientAreaOption opt, const Window *window) const;                         \
        RectF clientArea(clientAreaOption opt, const Window *window, const LogicalOutput *output) const; \
        RectF clientArea(clientAreaOption opt, const Window *window, const QPointF &pos) const;     \
    };
namespace Before
{
CLASS
#include "desk-old.inc"
}
namespace After
{
CLASS
#include "desk-new.inc"
}

static void count(bool same, const char *what)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s\n", what);
    }
}

static void plug()
{
    long shown = 0, mirrored = 0, empty = 0;
    QMap<QString, int> names;
    Before::Workspace before;
    After::Workspace after;
    for (int round = 0; round < 300000; ++round) {
        std::vector<BackendOutput> displays(roll(6));
        for (BackendOutput &display : displays) {
            // Few different texts, so that they are often the same.
            const auto text = [](const char *letters, int empty) { return roll(empty) ? QString(QLatin1Char(letters[roll(3)])) : QString(); };
            display = {text("abc", 20), roll(3) ? QString() : text("abc", 4), text("MNN", 6), text("xyy", 6), text("123", 4), QStringLiteral("DP-%1").arg(roll(9)),
                       roll(5) != 0, roll(8) == 0, roll(4) == 0, QPoint(roll(9) * 960 - 3000, roll(5) * 540 - 900)};
        }
        around.plugged.clear();
        for (BackendOutput &display : displays) {
            around.plugged << &display;
        }
        // A display that stays keeps its screen.
        if (roll(2)) {
            before.updateOutputs(), after.updateOutputs();
            around.plugged.removeIf([](BackendOutput *) { return roll(3) == 0; });
        }
        before.updateOutputs(), after.updateOutputs();
        count(before.m_outputs.size() == after.m_outputs.size(), "how many screens");
        for (const auto &[a, b] : std::views::zip(before.m_outputs, after.m_outputs)) {
            count((a->backend == b->backend || (a->backend == before.m_placeholderOutput && b->backend == after.m_placeholderOutput)) && a->area == b->area && a->changes == b->changes, "screen");
            count(a->description == b->description, "name");
            ++names[a->description.contains(u'|') ? a->description.section(u'|', 0, 1) : QStringLiteral("its connector")];
        }
        shown += before.m_outputs.size();
        empty += before.m_placeholderOutput != nullptr;
        mirrored += std::ranges::count_if(around.plugged, [](BackendOutput *display) { return display->enabled && !display->special; }) - before.m_outputs.size();
        before.m_outputs.clear(), after.m_outputs.clear();
    }
    printf("300000 times other displays: %ld screens, %ld mirrored, %ld times none\n", shown, mirrored + empty, empty);
    for (const auto &[name, times] : names.asKeyValueRange()) {
        printf("  %8d %s\n", times, qPrintable(name));
    }
}

// Screens next to each other, some with fractions, and sometimes anywhere
static std::vector<LogicalOutput> screens()
{
    std::vector<LogicalOutput> ret;
    double x = roll(3) ? 0 : roll(4000) - 2000;
    for (int i = roll(4); i >= 0; --i) {
        const double scale = roll(3) ? 1 : 1 + roll(8) / 8.0 + roll(2) / 120.0;
        const RectF area(x, roll(2) ? 0 : roll(1000) - 500, (1 + roll(30)) * 128 / scale, (1 + roll(18)) * 120 / scale);
        ret.emplace_back(roll(40) ? area : RectF());
        x = roll(10) ? area.right() : roll(3000);
    }
    return ret;
}

static void find()
{
    long outside = 0;
    for (int round = 0; round < 300000; ++round) {
        auto all = screens();
        Before::Workspace before;
        After::Workspace after;
        if (roll(100)) {
            for (LogicalOutput &screen : all) {
                before.m_outputs << &screen, after.m_outputs << &screen;
            }
        }
        for (int i = 0; i < 10; ++i) {
            const RectF &area = all[roll(all.size())].area;
            QPointF pos(roll(2) ? roll(-3000.0, 9000.0) : (roll(2) ? area.left() : area.right()) + roll(5) / 2.0 - 1, roll(2) ? roll(-2000.0, 4000.0) : (roll(2) ? area.top() : area.bottom()) + roll(5) / 2.0 - 1);
            if (roll(500) == 0) {
                pos.setX(roll(2) ? qQNaN() : roll(2) ? qInf() : -1e300);
            }
            count(before.outputAt(pos) == after.outputAt(pos), "screen at a place");
            outside += std::ranges::none_of(all, [&](const LogicalOutput &screen) { return RectF(screen.geometry()).contains(pos); });
        }
    }
    printf("3000000 places, %ld of them outside of every screen\n", outside);
}

static void panels()
{
    long some = 0, whole = 0, strips = 0, narrower = 0;
    for (int round = 0; round < 500000; ++round) {
        auto all = screens();
        const auto offered = all;
        std::vector<Window> windows(roll(6));
        for (Window &window : windows) {
            window.screen = &all[roll(all.size())];
            window.panel = roll(4);
            // Where it thinks that its screen is
            const RectF at = roll(10) ? window.screen->area : all[roll(all.size())].area.translated(roll(300) - 150, roll(300) - 150);
            const auto thick = [&](double whole) { return roll(12) ? roll(120) + roll(4) / 4.0 : roll(0.0, 1.3) * whole; };
            for (int side = 0; side < 4; ++side) {
                if (roll(4)) {
                    continue;
                }
                RectF strip = at;
                switch (side) {
                case 0:
                    strip.setHeight(thick(at.height()));
                    break;
                case 1:
                    strip.setLeft(at.right() - thick(at.width()));
                    break;
                case 2:
                    strip.setTop(at.bottom() - thick(at.height()));
                    break;
                case 3:
                    strip.setWidth(thick(at.width()));
                    break;
                }
                window.strips[side] = roll(20) ? strip : RectF(roll(3000) - 1000, roll(2000) - 700, roll(2000), roll(1500));
            }
        }
        auto others = windows;
        Before::Workspace before;
        After::Workspace after;
        for (LogicalOutput &screen : all) {
            before.m_outputs << &screen, after.m_outputs << &screen;
            before.m_geometry = after.m_geometry = before.m_geometry.united(screen.geometry());
        }
        for (auto &&[a, b] : std::views::zip(windows, others)) {
            before.m_windows << &a, after.m_windows << &b;
            const RectF area = roll(2) ? RectF(before.m_geometry) : all[roll(all.size())].area;
            const RectF left = before.adjustClientArea(&a, area);
            count(left == after.adjustClientArea(&b, area), "what one panel leaves");
            narrower += left != area;
        }
        before.rearrange({}), after.rearrange({});
        count(before.m_workArea == after.m_workArea, "free area of the desk");
        count(before.m_screenAreas == after.m_screenAreas, "free area of a screen");
        count(before.m_restrictedArea == after.m_restrictedArea && std::ranges::equal(before.m_restrictedArea, after.m_restrictedArea, {}, &StrutRect::area, &StrutRect::area), "strips");
        for (const auto &[a, b] : std::views::zip(windows, others)) {
            count(a.checked == b.checked, "windows hear of it");
        }
        some += before.m_workArea != RectF(before.m_geometry);
        whole += before.m_workArea == RectF(before.m_geometry) && !before.m_restrictedArea.isEmpty();
        strips += before.m_restrictedArea.size();
    }
    printf("500000 desks with panels: %ld got smaller, %ld stayed although there were panels, %ld strips, %ld panels took something\n", some, whole, strips, narrower);
}

int main()
{
    plug();
    find();
    panels();
    printf("%d differ\n\n", differences);

    printTimesHeader();
    LogicalOutput all[]{LogicalOutput(RectF(0, 0, 1920, 1080)), LogicalOutput(RectF(1920, 0, 1920, 1080)), LogicalOutput(RectF(0, 1080, 1920, 1080))};
    std::vector<Window> windows(40);
    for (Window &window : windows) {
        window.screen = &all[roll(3)], window.panel = false;
    }
    for (int i = 0; i < 3; ++i) {
        windows[i * 5] = {&all[i], {RectF(), RectF(), RectF(all[i].area.left(), all[i].area.bottom() - 44, 1920, 44)}, true};
    }
    Before::Workspace before;
    After::Workspace after;
    for (LogicalOutput &screen : all) {
        before.m_outputs << &screen, after.m_outputs << &screen;
    }
    before.m_geometry = after.m_geometry = Rect(0, 0, 3840, 2160);
    for (Window &window : windows) {
        before.m_windows << &window, after.m_windows << &window;
    }
    printTimes("screen at a place", nanoseconds([&] { keep(before.outputAt(QPointF(2000, 500))); }), nanoseconds([&] { keep(after.outputAt(QPointF(2000, 500))); }));
    printTimes("room beside three panels", nanoseconds([&] { before.rearrange({}); }), nanoseconds([&] { after.rearrange({}); }));
    return differences != 0;
}
