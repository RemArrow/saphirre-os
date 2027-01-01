// Compares how KWin's original overview, grid of desktops and window view open, close and lead to each other with how ours do,
// for shortcuts, screen edges, gestures, other programs and settings that change. The whole effects take part, without QML. Qt's
// signals and the rest of KWin are made up and write down what they are told.
// Ours corrects one mistake of the original, and it isn't compared: which windows the window view is about was never set
// before it was first asked.
// It also corrects this, and compare.sh does the same there: the window view went on to listen to screen edges, for the pointer
// and for fingers, after the settings no longer had them.
#include "effect/effecttogglablestate.h"

#include "facet/effectview.h"
#include "facet/screen.h"

#include <QUuid>

namespace KWin
{

using namespace std::chrono_literals;

struct VirtualDesktop { };
struct LogicalOutput { };
struct EffectWindow
{
    QUuid id;
    QUuid internalId() const { return id; }
};
struct QTimer : Thing
{
    using Thing::Thing;
    bool runs = false;
    void timeout() { tell(&QTimer::timeout); }
    void setSingleShot(bool) { }
    void start(int time) { told("timer", time), runs = true; }
    void stop() { told("no timer"), runs = false; }
};

struct Touch
{
    ElectricBorder border;
    QAction *action;
    std::function<void(ElectricBorder, const QPointF &, const LogicalOutput *)> pull;
};
struct Settings
{
    QList<int> borders[8];
    bool filter = true, ignore = false, organized = false;
};
struct Effect : Thing
{
    enum ReconfigureFlags { ReconfigureAll };
    using Thing::Thing;
};
struct EffectsHandler : Thing
{
    bool isLocked = false;
    int speed = 1;
    Effect *whole = nullptr;
    Settings settings;
    std::vector<Touch> touches;
    std::vector<QTimer *> timers;
    std::vector<QAction *> actions;
    LogicalOutput outputs[2];
    EffectWindow windows[3]{{QUuid(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)}, {QUuid(2, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)}, {QUuid(3, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)}};

    void desktopChanging(VirtualDesktop *old, QPointF offset, EffectWindow *window, LogicalOutput *output) { tell(&EffectsHandler::desktopChanging, old, offset, window, output); }
    void desktopChanged(VirtualDesktop *old, VirtualDesktop *now, EffectWindow *window, LogicalOutput *output) { tell(&EffectsHandler::desktopChanged, old, now, window, output); }
    void desktopChangingCancelled() { tell(&EffectsHandler::desktopChangingCancelled); }
    void screenRemoved(LogicalOutput *output) { tell(&EffectsHandler::screenRemoved, output); }
    void screenAboutToLock() { tell(&EffectsHandler::screenAboutToLock); }

    bool isScreenLocked() const { return isLocked; }
    Effect *activeFullScreenEffect() const { return whole; }
    QList<LogicalOutput *> screens() { return {&outputs[0], &outputs[1]}; }
    int config() const { return 0; }
    int qmlEngine() const { return 0; }
    void reserveElectricBorder(ElectricBorder border, Effect *) { told("reserve", border); }
    void unreserveElectricBorder(ElectricBorder border, Effect *) { told("give back", border); }
    void registerRealtimeTouchBorder(ElectricBorder border, QAction *action, const auto &pull)
    {
        told("touch border", border);
        touches.push_back({border, action, pull});
    }
    void unregisterTouchBorder(ElectricBorder border, QAction *action)
    {
        told("give back touch border", border);
        std::erase_if(touches, [&](const auto &touch) { return touch.border == border && touch.action == action; });
    }
    EffectWindow *findWindow(const QUuid &id)
    {
        const auto found = std::ranges::find(windows, id, &EffectWindow::id);
        return found == std::end(windows) ? nullptr : found;
    }
    EffectWindow *findWindow(long id) { return id > 0 && id <= 3 ? &windows[id - 1] : nullptr; }
};
static EffectsHandler *effects = nullptr;

struct QuickSceneView
{
    QObject *rootItem() const { return nullptr; }
};
struct QuickSceneEffect : Effect
{
    bool m_running = false;
    bool isRunning() const { return m_running; }
    void setRunning(bool running) { told("run", m_running = running); }
    void setDelegate(auto *) { }
    void loadFromModule(const QString &, const QString &) { }
    QuickSceneView *viewForScreen(LogicalOutput *) const { return told("view"), nullptr; }
    static std::chrono::milliseconds animationTime(std::chrono::milliseconds time) { return time * effects->speed; }
};
struct EffectTogglableGesture
{
    explicit EffectTogglableGesture(EffectTogglableState *) { }
    void addTouchpadSwipeGesture(SwipeDirection way, uint fingers) { told("swipe", int(way), fingers); }
    void addTouchscreenSwipeGesture(SwipeDirection way, uint fingers) { told("touch", int(way), fingers); }
};
struct EffectTogglableTouchBorder
{
    explicit EffectTogglableTouchBorder(EffectTogglableState *) { }
    void setBorders(const QList<int> &borders) { told("touch borders", contents(borders.data(), borders.size() * sizeof(int))); }
};
struct QQmlComponent : Thing
{
    enum Mode { Asynchronous };
    QQmlComponent(int, Thing *) { }
    void statusChanged() { }
    bool isError() const { return false; }
    QString errorString() const { return {}; }
    void loadFromModule(const QString &, const QString &, Mode) { }
};
namespace KRunner
{
struct RunnerManager
{
    explicit RunnerManager(Thing *) { }
};
}
struct KGlobalAccel : Thing
{
    static KGlobalAccel *self()
    {
        static KGlobalAccel keys;
        return &keys;
    }
    void globalShortcutChanged(QAction *action, const QKeySequence &keys) { tell(&KGlobalAccel::globalShortcutChanged, action, keys); }
    static void setGlobalShortcut(QAction *action, const auto &) { effects->actions.push_back(action); }
    static void setInverseShortcutActions(QAction *, QAction *) { }
    static QList<QKeySequence> shortcut(QAction *) { return {}; }
};
struct QDBusConnection
{
    static QDBusConnection sessionBus() { return {}; }
    void registerObject(const QString &, Effect *) { }
    void registerService(const QString &) { }
    void unregisterObject(const QString &) { }
    void unregisterService(const QString &) { }
};
struct WindowView1Adaptor
{
    explicit WindowView1Adaptor(Effect *) { }
};
template<typename T> void qmlRegisterUncreatableType(const char *, int, int, const char *, const QString &) { }
static QString i18n(const char *) { return {}; }
static QString i18nc(const char *, const char *) { return {}; }

struct Config
{
    static void instance(int) { }
    void read() { }
    static bool filterWindows() { return effects->settings.filter; }
    static bool ignoreMinimized() { return effects->settings.ignore; }
    static bool organizedGrid() { return effects->settings.organized; }
    static QList<int> borderActivate() { return effects->settings.borders[0]; }
    static QList<int> gridBorderActivate() { return effects->settings.borders[1]; }
    static QList<int> touchBorderActivate() { return effects->settings.borders[2]; }
    static QList<int> gridTouchBorderActivate() { return effects->settings.borders[3]; }
    static QList<int> borderActivateAll() { return effects->settings.borders[1]; }
    static QList<int> borderActivateClass() { return effects->settings.borders[4]; }
    static QList<int> borderActivateClassCurrentDesktop() { return effects->settings.borders[5]; }
    static QList<int> touchBorderActivateAll() { return effects->settings.borders[3]; }
    static QList<int> touchBorderActivateClass() { return effects->settings.borders[6]; }
    static QList<int> touchBorderActivateClassCurrentDesktop() { return effects->settings.borders[7]; }
};
struct OverviewConfig : Config
{
    static OverviewConfig *self()
    {
        static OverviewConfig config;
        return &config;
    }
};
struct WindowViewConfig : Config
{
    static WindowViewConfig *self()
    {
        static WindowViewConfig config;
        return &config;
    }
};

namespace Original
{
#include "views-old.inc"
}
namespace Ours
{
#include "views-new.inc"
}

template<typename Overview, typename View>
struct Side
{
    Card log;
    EffectsHandler world;
    std::unique_ptr<Overview> overview;
    std::unique_ptr<View> view;
    size_t ofOverview; // Its actions come first.

    void use() { card = &log, effects = &world; }
    explicit Side(const Settings &settings)
    {
        use();
        world.settings = settings;
        overview = std::make_unique<Overview>();
        ofOverview = world.actions.size();
        view = std::make_unique<View>();
        view->setMode(View::ModeAllDesktops), view->setMode(View::ModeCurrentDesktop);
        log.log.clear();
    }
    ~Side()
    {
        use();
        overview.reset(), view.reset();
        KGlobalAccel::self()->listeners.clear();
    }
    void show()
    {
        for (const EffectTogglableState *state : {overview->m_overviewState, overview->m_transitionState, overview->m_gridState}) {
            told("way", int(state->m_status), state->m_factor, state->m_inProgress);
        }
        told("overview", overview->isRunning(), overview->m_searchText.toStdString(), overview->animationDuration(), overview->filterWindows(), overview->ignoreMinimized(), overview->organizedGrid());
        for (LogicalOutput &output : world.outputs) {
            told("offset", overview->desktopOffsetForScreen(&output).x());
        }
        told("window view", view->isRunning(), int(view->m_status), int(view->mode()), view->partialActivationFactor(), view->gestureInProgress(), view->m_searchText.toStdString(), view->m_windowIds.size());
    }
};

}

using namespace KWin;
using Before = Side<Original::OverviewEffect, Original::WindowViewEffect>;
using After = Side<Ours::OverviewEffect, Ours::WindowViewEffect>;

static Settings randomSettings()
{
    Settings settings;
    for (QList<int> &borders : settings.borders) {
        for (int count = roll(3); count > 0; --count) {
            borders << (roll(20) ? roll(10) : int(dice()));
        }
    }
    settings.filter = roll(2), settings.ignore = roll(2), settings.organized = roll(2);
    return settings;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    listen();
    long calls = 0, changes = 0, begun = 0;
    int statuses[3][5] = {};
    for (int round = 0; round < rounds; ++round) {
        const Settings settings = randomSettings();
        Before before(settings);
        After after(settings);
        const auto both = [&](auto &&work) {
            before.use(), work(before), before.show();
            after.use(), work(after), after.show();
        };
        for (int step = 5 + roll(40); step > 0; --step) {
            const unsigned which = dice();
            const double part = roll(8) == 0 ? 0.5 : roll(-0.2, 1.2);
            const QPointF at(roll(-300.0, 300.0), roll(-300.0, 300.0));
            ++calls;
            switch (roll(12)) {
            case 0:
            case 1:
                both([&](auto &side) { side.world.actions[which % side.ofOverview]->triggered(); });
                break;
            case 2:
                both([&](auto &side) { side.world.actions[side.ofOverview + which % (side.world.actions.size() - side.ofOverview)]->triggered(); });
                break;
            case 3:
            case 4:
                both([&](auto &side) { (which % 3 == 0 ? side.overview->m_overviewState : which % 3 == 1 ? side.overview->m_transitionState : side.overview->m_gridState)->hold(part, which & 8); });
                break;
            case 5:
                both([&](auto &side) {
                    const auto state = which % 3 == 0 ? side.overview->m_overviewState : which % 3 == 1 ? side.overview->m_transitionState : side.overview->m_gridState;
                    which & 8 ? state->activate() : state->deactivate();
                });
                break;
            case 6:
                both([&](auto &side) { told("took it", which & 32 ? side.overview->borderActivated(ElectricBorder(which % 10)) : side.view->borderActivated(ElectricBorder(which % 10))); });
                break;
            case 7:
                both([&](auto &side) {
                    if (!side.world.touches.empty()) {
                        const Touch touch = side.world.touches[which % side.world.touches.size()];
                        if (which & 0x100000) {
                            touch.pull(touch.border, at, nullptr);
                        }
                        touch.action->triggered();
                    }
                });
                break;
            case 8:
                both([&](auto &side) {
                    for (auto *timer : {side.overview->m_shutdownTimer, side.view->m_shutdownTimer}) {
                        if (std::exchange(timer->runs, false)) {
                            timer->timeout();
                        }
                    }
                });
                break;
            case 9:
                both([&](auto &side) {
                    LogicalOutput *const output = &side.world.outputs[which & 1];
                    switch (which >> 1 & 3) {
                    case 0:
                        side.world.desktopChanging(nullptr, at, nullptr, output);
                        break;
                    case 1:
                        side.world.desktopChanged(nullptr, nullptr, nullptr, output);
                        break;
                    case 2:
                        side.world.desktopChangingCancelled();
                        break;
                    case 3:
                        side.world.screenRemoved(output);
                    }
                    side.overview->setSearchText(QStringLiteral("abc"));
                });
                break;
            case 10:
                both([&, next = randomSettings()](auto &side) {
                    if (which & 1) {
                        side.world.settings = next, side.world.speed = which >> 1 & 3;
                        side.overview->reconfigure(Effect::ReconfigureAll);
                        side.view->reconfigure(Effect::ReconfigureAll);
                    } else if (which & 2) {
                        side.world.whole = which & 4 ? nullptr : which & 8 ? side.view.get() : static_cast<Effect *>(side.overview.get());
                    } else if ((side.world.isLocked = which & 4)) {
                        side.world.screenAboutToLock();
                    }
                });
                break;
            case 11:
                both([&](auto &side) {
                    switch (which % 5) {
                    case 0:
                        side.overview->activate();
                        break;
                    case 1:
                        side.overview->deactivate();
                        break;
                    case 2:
                        side.view->activate(which & 64 ? QStringList{QStringLiteral("2"), side.world.windows[0].id.toString(), QStringLiteral("no")} : QStringList{QStringLiteral("9")});
                        break;
                    case 3:
                        side.view->partialDeactivate(part);
                        break;
                    case 4:
                        side.view->partialActivate(part);
                    }
                });
            }
            const EffectTogglableState *const states[] = {before.overview->m_overviewState, before.overview->m_transitionState, before.overview->m_gridState};
            for (int i = 0; i < 3; ++i) {
                ++statuses[i][int(states[i]->m_status)];
            }
        }
        before.use();
        compareLogs("views", before.log, after.log);
        changes += before.log.log.size();
        begun += std::ranges::count(before.log.log, "run 1");
    }
    printf("%d rounds, %ld events, %ld lines about them, %ld times something opened, and each way was so often off, opening, closing, on and stopped:", rounds, calls, changes, begun);
    for (const auto &way : statuses) {
        printf(" %d %d %d %d %d.", way[0], way[1], way[2], way[3], way[4]);
    }
    printf("\n%d differ\n", differences);

    printTimesHeader();
    Before before{Settings()};
    After after{Settings()};
    before.log.writes = after.log.writes = false;
    const auto around = [](auto &side) {
        side.use();
        for (int i = 0; i < 3; ++i) {
            side.world.actions[0]->triggered();
        }
    };
    printTimes("once around", nanoseconds([&] { around(before); }), nanoseconds([&] { around(after); }));
    return differences != 0;
}
