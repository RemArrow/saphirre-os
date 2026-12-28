// Lists windows for the window switcher, steps through them and presses its shortcuts, with KWin's original code and with
// ours. Both are cut out of the files in tabbox and get simple windows. See tests/facet/compare.sh.
//
// One thing differs on purpose: closing the first window of an empty list read behind its end in the original (an empty
// list has a first row), ours does nothing. So it isn't compared.
#include <QtCore>
#include <QtGui>
#include <algorithm>
#include <functional>
#include <memory>
#include <ranges>

#include "compare.h"
#include "effect/globals.h"
#include "facet/switcher.h"
#include "tabbox/tabboxconfig.h"

using KWin::TabBox::TabBoxConfig;
using namespace KWin;
namespace Facet = KWin::Facet;

static QStringList calls; // what the switcher did
static void did(const QString &what) { calls << what; }

struct VirtualDesktop
{
};
static VirtualDesktop theDesktop;
struct KWin::Window
{
    int number, application, screen = 0;
    KWin::Window *modal = nullptr;
    bool deleted = false, client = true, desktop = false, onDesktop = true, onActivity = true, minimized = false, focus = true, skip = false, special = false, shown = true, above = false, below = false;

    enum class SameApplicationCheck { AllowCrossProcesses };
    // Not every pair that is of one application with a third is of one with each other.
    static bool belongToSameApplication(const Window *a, const Window *b, SameApplicationCheck) { return std::abs(a->application - b->application) <= (a->number & 1); }
    bool isDeleted() const { return deleted; }
    bool isClient() const { return client; }
    bool isDesktop() const { return desktop; }
    bool isOnCurrentDesktop() const { return onDesktop; }
    bool isOnCurrentActivity() const { return onActivity; }
    bool isMinimized() const { return minimized; }
    bool wantsTabFocus() const { return focus; }
    bool skipSwitcher() const { return skip; }
    bool isSpecialWindow() const { return special; }
    bool isShown() const { return shown; }
    bool keepAbove() const { return above; }
    bool keepBelow() const { return below; }
    int output() const { return screen; }
    Window *findModal() const { return modal; }
    QList<VirtualDesktop *> desktops() const { return {&theDesktop}; }
};
struct FocusChain
{
    QList<Window *> recent;
    bool contains(Window *window) const { return recent.contains(window); }
    Window *firstMostRecentlyUsed() const { return recent.isEmpty() ? nullptr : recent.first(); }
    Window *nextMostRecentlyUsed(Window *window) const
    {
        const int i = recent.indexOf(window);
        return i < 0 ? firstMostRecentlyUsed() : i == 0 ? recent.last() : recent[i - 1];
    }
};
struct Workspace
{
    QList<Window *> stack, all;
    FocusChain chain;
    Window *active = nullptr;
    static Workspace *self()
    {
        static Workspace workspace;
        return &workspace;
    }
    const QList<Window *> &stackingOrder() const { return stack; }
    const QList<Window *> &windows() const { return all; }
    FocusChain *focusChain() { return &chain; }
    Window *activeWindow() const { return active; }
    int activeOutput() const { return 0; }
    void lowerWindow(Window *window) { did(QStringLiteral("lower %1").arg(window->number)); }
    void raiseWindow(Window *window) { did(QStringLiteral("raise %1").arg(window->number)); }
    void activateWindow(Window *window) { did(QStringLiteral("activate %1").arg(window->number)); }
};
static Workspace *workspace() { return Workspace::self(); }
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    void setCurrent(VirtualDesktop *, int) { did("other desktop"); }
};
struct Around
{
    bool everyDesktop = false, reasonable = true, fullScreen = false;
    Qt::KeyboardModifiers held;
    int config() const { return 0; }
    bool focusPolicyIsReasonable() const { return reasonable; }
    bool hasActiveFullScreenEffect() const { return fullScreen; }
    Qt::KeyboardModifiers modifiersRelevantForGlobalShortcuts() const { return held; }
};
static Around around, *effects = &around, *options = &around;
static Around *kwinApp() { return &around; }
static Around *input() { return &around; }
struct KConfigGroup
{
    KConfigGroup() = default;
    KConfigGroup(int, const QString &) {}
    bool readEntry(const char *, bool) const { return around.everyDesktop; }
    QHash<QString, QString> entries;
    template<typename T>
    T readEntry(const char *key, const T &standard) const { return entries.contains(key) ? QVariant(entries[key]).value<T>() : standard; }
};
enum class KeyboardKeyState { Released, Pressed, Repeated };
struct KeyboardKeyEvent
{
    KeyboardKeyState state;
    Qt::Key key;
    Qt::KeyboardModifiers modifiers;
};
struct KLazyLocalizedString
{
    const char *text;
    constexpr const char *untranslatedText() const { return text; }
    QString toString() const { return QString::fromUtf8(text); }
};
static constexpr KLazyLocalizedString kli18n(const char *text) { return {text}; }
constexpr int TABBOX_MODE_COUNT = 4;

#define CLASSES                                                                                                                   \
    struct QTimer                                                                                                                 \
    {                                                                                                                             \
        static void singleShot(int time, void *, auto what) { did(QStringLiteral("after %1").arg(time)), what(); }                \
    };                                                                                                                            \
    struct QAction                                                                                                                \
    {                                                                                                                             \
        QAction(void *) {}                                                                                                        \
        QString name, text;                                                                                                       \
        QList<QKeySequence> cuts;                                                                                                 \
        std::function<void()> run;                                                                                                \
        void setProperty(const char *, const QString &) {}                                                                        \
        void setObjectName(const QString &to) { name = to; }                                                                      \
        QString objectName() const { return name; }                                                                               \
        void setText(const QString &to) { text = to; }                                                                            \
        void triggered() {}                                                                                                       \
    };                                                                                                                            \
    struct KGlobalAccel                                                                                                           \
    {                                                                                                                             \
        std::vector<QAction *> actions;                                                                                           \
        std::function<void(QAction *)> changed;                                                                                   \
        static KGlobalAccel *self()                                                                                               \
        {                                                                                                                         \
            static KGlobalAccel accel;                                                                                            \
            return &accel;                                                                                                        \
        }                                                                                                                         \
        void globalShortcutChanged() {}                                                                                           \
        void setGlobalShortcut(QAction *action, const QList<QKeySequence> &cuts) { action->cuts = cuts, actions.push_back(action); } \
        QList<QKeySequence> shortcut(QAction *action) const { return action->cuts; }                                              \
        static void setInverseShortcutActions(QAction *one, QAction *other) { did(one->name + " and " + other->name); }           \
    };                                                                                                                            \
    struct ClientModel : QAbstractItemModel                                                                                       \
    {                                                                                                                             \
        QList<Window *> m_clientList, m_mutableClientList;                                                                        \
        int columnCount(const QModelIndex &parent = QModelIndex()) const override;                                                \
        int rowCount(const QModelIndex &parent = QModelIndex()) const override;                                                   \
        QModelIndex parent(const QModelIndex &) const override { return QModelIndex(); }                                          \
        QVariant data(const QModelIndex &, int) const override { return QVariant(); }                                             \
        QModelIndex index(int row, int column, const QModelIndex &parent = QModelIndex()) const override;                         \
        QModelIndex index(Window *client) const;                                                                                  \
        void createClientList(bool partialReset);                                                                                 \
        void createFocusChainClientList(Window *start);                                                                           \
        void createStackingOrderClientList(Window *start);                                                                        \
        QList<Window *> clientList() const;                                                                                       \
    };                                                                                                                            \
    struct TabBoxHandlerPrivate                                                                                                   \
    {                                                                                                                             \
        ClientModel model;                                                                                                        \
        TabBoxConfig config;                                                                                                      \
        QModelIndex index;                                                                                                        \
        ClientModel *clientModel() { return &model; }                                                                             \
        int wheelAngleDelta = 0;                                                                                                  \
        QObject *window() const { return qApp; }                                                                                  \
    };                                                                                                                            \
    struct TabBoxHandler : QObject                                                                                                \
    {                                                                                                                             \
        TabBoxHandlerPrivate *d = new TabBoxHandlerPrivate;                                                                       \
        const TabBoxConfig &config() const { return d->config; }                                                                  \
        const QModelIndex &currentIndex() const { return d->index; }                                                              \
        QList<Window *> clientList() const { return d->model.clientList(); }                                                      \
        QModelIndex nextPrev(bool forward) const;                                                                                 \
        void setCurrentIndex(const QModelIndex &index) { d->index = index, did(QStringLiteral("row %1").arg(index.row())); }      \
        bool eventFilter(QObject *watched, QEvent *e);                                                                            \
    };                                                                                                                            \
    struct TabBoxHandlerImpl : TabBoxHandler                                                                                      \
    {                                                                                                                             \
        Window *nextClientFocusChain(Window *client) const;                                                                       \
        Window *firstClientFocusChain() const;                                                                                    \
        bool isInFocusChain(Window *client) const;                                                                                \
        Window *activeClient() const;                                                                                             \
        bool checkDesktop(Window *client) const;                                                                                  \
        bool checkActivity(Window *client) const;                                                                                 \
        bool checkApplications(Window *client) const;                                                                             \
        bool checkMinimized(Window *client) const;                                                                                \
        bool checkMultiScreen(Window *client) const;                                                                              \
        Window *clientToAddToList(Window *client) const;                                                                          \
        QList<Window *> stackingOrder() const;                                                                                    \
        Window *desktopClient() const;                                                                                            \
        void raiseClient(Window *) const;                                                                                         \
        QList<Window *> windows(Window *first) const;                                                                             \
    };                                                                                                                            \
    static TabBoxHandlerImpl theHandler, *tabBox = &theHandler;                                                                   \
    struct TabBox                                                                                                                 \
    {                                                                                                                             \
        enum Direction {                                                                                                          \
            Backward = -1,                                                                                                        \
            Steady = 0,                                                                                                           \
            Forward = 1,                                                                                                          \
        };                                                                                                                        \
        struct Shortcut                                                                                                           \
        {                                                                                                                         \
            Shortcut() = default;                                                                                                 \
            explicit Shortcut(const QList<QKeySequence> &sequences);                                                              \
            bool isHeld() const;                                                                                                  \
            QList<uint32_t> keys;                                                                                                 \
            Qt::KeyboardModifiers held;                                                                                           \
        };                                                                                                                        \
        TabBoxMode m_tabBoxMode = TabBoxWindowsMode;                                                                              \
        TabBoxHandlerImpl *m_tabBox = &theHandler;                                                                                \
        bool m_ready = true, m_tabGrab = false, m_noModifierGrab = false;                                                         \
        std::array<Shortcut, 2 * TABBOX_MODE_COUNT> m_shortcuts;                                                                  \
        std::unique_ptr<QObject> m_change;                                                                                        \
        QList<QKeySequence> m_cutWalkThroughWindows, m_cutWalkThroughWindowsReverse;                                              \
        QList<QKeySequence> m_cutWalkThroughWindowsAlternative, m_cutWalkThroughWindowsAlternativeReverse;                        \
        QList<QKeySequence> m_cutWalkThroughCurrentAppWindows, m_cutWalkThroughCurrentAppWindowsReverse;                          \
        QList<QKeySequence> m_cutWalkThroughCurrentAppWindowsAlternative, m_cutWalkThroughCurrentAppWindowsAlternativeReverse;    \
                                                                                                                                  \
        TabBoxMode mode() const { return m_tabBoxMode; }                                                                          \
        bool isGrabbed() const { return m_tabGrab; }                                                                              \
        void setMode(TabBoxMode mode) { m_tabBoxMode = mode, did(QStringLiteral("mode %1").arg(int(mode))); }                     \
        void accept(bool close = true) { did(QStringLiteral("accept %1").arg(close)); }                                           \
        void close(bool abort) { did(QStringLiteral("close %1").arg(abort)); }                                                    \
        void reset() { did("reset"); }                                                                                            \
        void nextPrev(bool next) { did(QStringLiteral("next %1").arg(next)); }                                                    \
        void grabbedKeyEvent(QKeyEvent *event) { did(QStringLiteral("key %1").arg(event->key())); }                               \
        bool startKDEWalkThroughWindows(bool forward, TabBoxMode mode) { return did(QStringLiteral("start %1 %2").arg(forward).arg(int(mode))), true; } \
        void KDEOneStepThroughWindows(bool forward, TabBoxMode mode) { did(QStringLiteral("one step %1 %2").arg(forward).arg(int(mode))); } \
        void connect(QAction *action, void (QAction::*)(), TabBox *box, auto slot)                                                \
        {                                                                                                                         \
            if constexpr (std::is_member_function_pointer_v<decltype(slot)>) {                                                    \
                action->run = [=] { (box->*slot)(); };                                                                            \
            } else {                                                                                                              \
                action->run = slot;                                                                                               \
            }                                                                                                                     \
        }                                                                                                                         \
        void connect(KGlobalAccel *accel, void (KGlobalAccel::*)(), TabBox *, auto slot) { accel->changed = slot; }               \
                                                                                                                                  \
        template<typename Slot>                                                                                                   \
        QAction *key(const KLazyLocalizedString &actionName, Slot slot, const QList<QKeySequence> &shortcuts = QList<QKeySequence>()); \
        QAction *key(int which, const QList<QKeySequence> &shortcuts);                                                            \
        void initShortcuts();                                                                                                     \
        void globalShortcutChanged(QAction *action, const QList<QKeySequence> &seq);                                              \
        void navigatingThroughWindows(bool forward, const QList<QKeySequence> &shortcut, TabBoxMode mode);                        \
        void navigatingThroughWindows(TabBoxMode mode, bool forward);                                                             \
        void slotWalkThroughWindows();                                                                                            \
        void slotWalkBackThroughWindows();                                                                                        \
        void slotWalkThroughWindowsAlternative();                                                                                 \
        void slotWalkBackThroughWindowsAlternative();                                                                             \
        void slotWalkThroughCurrentAppWindows();                                                                                  \
        void slotWalkBackThroughCurrentAppWindows();                                                                              \
        void slotWalkThroughCurrentAppWindowsAlternative();                                                                       \
        void slotWalkBackThroughCurrentAppWindowsAlternative();                                                                   \
        void KDEWalkThroughWindows(bool forward);                                                                                 \
        void CDEWalkThroughWindows(bool forward);                                                                                 \
        Direction matchShortcuts(const KeyboardKeyEvent &keyEvent, const QList<QKeySequence> &forward, const QList<QKeySequence> &backward) const; \
        QList<QKeySequence> activationShortcut(TabBoxMode mode) const;                                                            \
        void keyPress(const KeyboardKeyEvent &keyEvent);                                                                          \
        void loadConfig(const KConfigGroup &config, TabBoxConfig &tabBoxConfig);                                                  \
        void modifiersReleased();                                                                                                 \
        Window *nextClientStatic(Window *) const;                                                                                 \
        Window *previousClientStatic(Window *) const;                                                                             \
    };                                                                                                                            \
    static TabBox theBox;

namespace Before
{
#include "switcher-config-old.inc"
CLASSES
QList<Window *> ClientModel::clientList() const { return m_mutableClientList; }
#include "switcher-old.inc"
}
namespace After
{
CLASSES
QList<Window *> ClientModel::clientList() const { return m_clientList; }
#include "switcher-new.inc"
}

static void compare(const QStringList &before, const QStringList &after, const char *what)
{
    if (before != after && ++differences <= 12) {
        printf("%s: '%s' instead of '%s'\n", what, qPrintable(after.join(", ")), qPrintable(before.join(", ")));
    }
}

static QStringList numbers(const QList<Window *> &list)
{
    QStringList ret;
    for (const Window *window : list) {
        ret << QString::number(window->number);
    }
    return ret;
}

static void shuffle(QList<Window *> &list)
{
    for (int i = list.size() - 1; i > 0; --i) {
        list.swapItemsAt(i, roll(i + 1));
    }
}

static std::vector<Window> windows(int count)
{
    std::vector<Window> ret(count);
    for (int i = 0; i < count; ++i) {
        Window &window = ret[i];
        window.number = i, window.application = roll(4), window.screen = roll(4) == 0;
        window.modal = roll(5) ? nullptr : &ret[roll(count)];
        window.deleted = roll(20) == 0, window.client = roll(8), window.desktop = roll(8) == 0;
        window.onDesktop = roll(5), window.onActivity = roll(8), window.minimized = roll(4) == 0;
        window.focus = roll(10), window.skip = roll(10) == 0, window.special = roll(10) == 0, window.shown = roll(10);
        window.above = roll(8) == 0, window.below = roll(8) == 0;
        workspace()->all << &window;
    }
    return ret;
}

static void clear()
{
    *workspace() = Workspace();
    for (auto *model : {&Before::theHandler.d->model}) {
        model->m_clientList.clear(), model->m_mutableClientList.clear();
    }
    After::theHandler.d->model.m_clientList.clear();
}

static void lists()
{
    long entries = 0, dialogs = 0, twice = 0, desktops = 0, steps = 0;
    for (int round = 0; round < 500000; ++round) {
        clear();
        auto all = windows(roll(9));
        // Any number can be in the settings file.
        KConfigGroup file;
        for (const char *key : {"DesktopMode", "ActivitiesMode", "ApplicationsMode", "MinimizedMode", "MultiScreenMode"}) {
            file.entries[key] = QString::number(roll(4));
        }
        for (const char *key : {"ShowDesktopMode", "OrderMinimizedMode", "SwitchingMode", "ShowScreenMode"}) {
            file.entries[key] = QString::number(roll(2));
        }
        for (const char *key : {"ShowTabBox", "HighlightWindows"}) {
            file.entries[key] = roll(2) ? "true" : "false";
        }
        file.entries["LayoutName"] = QString::number(roll(3));
        file.entries.removeIf([](const auto &) { return roll(8) == 0; });
        auto &before = Before::theHandler.d->config;
        auto &after = After::theHandler.d->config;
        Before::theBox.loadConfig(file, before), After::theBox.loadConfig(file, after);
        const auto text = [](auto... numbers) { return QStringList{QString::number(int(numbers))...}; };
        compare(text(before.clientDesktopMode(), before.clientActivitiesMode(), before.clientApplicationsMode(), before.orderMinimizedMode(), before.clientMinimizedMode(), before.showDesktopMode(), before.clientMultiScreenMode(), before.clientSwitchingMode(), before.showScreenMode(), before.isShowTabBox(), before.isHighlightWindows()) << before.layoutName(),
                text(after.desktopMode, after.activitiesMode, after.applicationsMode, after.orderMinimizedMode, after.minimizedMode, after.showDesktopMode, after.multiScreenMode, after.switchingMode, after.showScreenMode, after.showTabBox, after.highlightWindows) << after.layoutName, "settings");
        for (int again = 0; again < 3; ++again) {
            auto &space = *workspace();
            space.stack = space.all, shuffle(space.stack);
            space.chain.recent = roll(10) ? space.all : QList<Window *>(), shuffle(space.chain.recent);
            space.chain.recent.removeIf([](Window *) { return roll(6) == 0; });
            space.active = all.empty() || roll(8) == 0 ? nullptr : &all[roll(all.size())];
            const bool partial = roll(2);
            Before::theHandler.d->model.createClientList(partial), After::theHandler.d->model.createClientList(partial);
            const auto list = Before::theHandler.clientList();
            compare(numbers(list), numbers(After::theHandler.clientList()), "list");
            entries += list.size(), twice += QSet<Window *>(list.begin(), list.end()).size() != list.size();
            dialogs += std::ranges::any_of(all, [&](const Window &window) { return window.modal && list.contains(window.modal); });
            desktops += !list.isEmpty() && list.last()->desktop;
            for (Window &window : all) {
                compare({QString::number(Before::theHandler.d->model.index(&window).row())}, {QString::number(After::theHandler.d->model.index(&window).row())}, "row of a window");
                window.minimized ^= roll(6) == 0, window.deleted |= roll(20) == 0;
            }
            // The row that was chosen can be behind the end of a new list, and an empty list has rows, too.
            for (int i = 0; i < 6; ++i, ++steps) {
                const bool forward = roll(2);
                auto &before = Before::theHandler.d->index, &after = After::theHandler.d->index;
                before = Before::theHandler.nextPrev(forward), after = After::theHandler.nextPrev(forward);
                compare({QString::number(before.row()), QString::number(before.isValid())}, {QString::number(after.row()), QString::number(after.isValid())}, "step");
            }
            if (roll(20) == 0) {
                Before::theHandler.d->index = QModelIndex(), After::theHandler.d->index = QModelIndex();
            }
        }
    }
    printf("1500000 lists with %ld windows: %ld with dialogs, %ld with a window twice, %ld end with a desktop; %ld steps\n", entries, dialogs, twice, desktops, steps);
}

static void withoutList()
{
    long some = 0;
    around.reasonable = false; // otherwise it has a list
    for (int round = 0; round < 1000000; ++round) {
        clear();
        auto all = windows(roll(9));
        workspace()->stack = workspace()->all, shuffle(workspace()->stack);
        around.everyDesktop = roll(2);
        const bool forward = roll(2);
        calls.clear(), Before::theBox.CDEWalkThroughWindows(forward);
        const auto before = calls;
        calls.clear(), After::theBox.CDEWalkThroughWindows(forward);
        compare(before, calls, "without a list");
        some += !before.isEmpty();
    }
    printf("1000000 steps without a list, %ld of them to a window\n", some);
}

static QKeySequence someShortcut()
{
    static const Qt::Key keys[]{Qt::Key_Tab, Qt::Key_Backtab, Qt::Key_QuoteLeft, Qt::Key_AsciiTilde, Qt::Key_A};
    const auto one = [] {
        Qt::KeyboardModifiers modifiers;
        modifiers.setFlag(Qt::ShiftModifier, roll(2)).setFlag(Qt::AltModifier, roll(2)).setFlag(Qt::MetaModifier, roll(4) == 0).setFlag(Qt::ControlModifier, roll(6) == 0).setFlag(Qt::KeypadModifier, roll(20) == 0);
        return modifiers | keys[roll(5)];
    };
    return roll(20) == 0 ? QKeySequence() : roll(6) ? QKeySequence(one()) : QKeySequence(one(), one(), one());
}

static void keys()
{
    const auto twice = [](auto what, const char *name) {
        calls.clear(), what(Before::theBox, *Before::KGlobalAccel::self());
        const auto before = calls;
        calls.clear(), what(After::theBox, *After::KGlobalAccel::self());
        compare(before, calls, name);
        return !before.isEmpty();
    };
    clear();
    twice([](auto &box, auto &) { box.initShortcuts(); }, "pairs");
    twice([](auto &, auto &accel) {
        for (auto *action : accel.actions) {
            did(action->name + action->text + QKeySequence::listToString(action->cuts));
        }
    }, "shortcuts");
    QMap<QString, int> what;
    for (int round = 0; round < 1000000; ++round) {
        // First with the shortcuts that everybody has
        if (round > 100000 && roll(4) == 0) {
            QList<QKeySequence> cuts;
            for (int i = roll(4); i > 0; --i) {
                cuts << someShortcut();
            }
            const int which = roll(8);
            twice([&](auto &, auto &accel) { accel.actions[which]->cuts = cuts, accel.changed(accel.actions[which]); }, "change");
        }
        Before::theBox.m_tabBoxMode = After::theBox.m_tabBoxMode = TabBoxMode(roll(4));
        Before::theBox.m_tabGrab = After::theBox.m_tabGrab = roll(10);
        Before::theBox.m_noModifierGrab = After::theBox.m_noModifierGrab = roll(4) == 0;
        std::vector<Window> all(roll(4));
        Before::theHandler.d->model.m_clientList.clear();
        for (Window &window : all) {
            Before::theHandler.d->model.m_clientList << &window;
        }
        After::theHandler.d->model.m_clientList = Before::theHandler.d->model.m_mutableClientList = Before::theHandler.d->model.m_clientList;
        const int row = roll(4);
        Before::theHandler.d->index = Before::theHandler.d->model.index(row, 0), After::theHandler.d->index = After::theHandler.d->model.index(row, 0);
        const QKeyCombination key = roll(20) ? someShortcut()[0] : QKeyCombination(Qt::Key_Escape);
        const KeyboardKeyEvent event{roll(3) ? KeyboardKeyState::Pressed : KeyboardKeyState::Repeated, key.key(), key.keyboardModifiers()};
        twice([&](auto &box, auto &) { box.keyPress(event); }, "key");
        ++what[calls.join(", ").section(u' ', 0, 0)];

        around.held = Qt::KeyboardModifiers(someShortcut()[0].keyboardModifiers());
        Before::theBox.m_tabGrab = After::theBox.m_tabGrab = roll(2);
        twice([](auto &box, auto &) { box.modifiersReleased(); }, "modifiers");
        what["let go"] += !calls.isEmpty();
        around.reasonable = roll(10), around.fullScreen = roll(20) == 0;
        const int which = roll(8);
        twice([&](auto &, auto &accel) { accel.actions[which]->run(); }, "shortcut");
        ++what[calls.join(", ").section(u' ', 0, 0)];
    }
    printf("1000000 keys, modifiers and shortcuts:");
    for (const auto &[name, times] : what.asKeyValueRange()) {
        printf(" %d %s,", times, name.isEmpty() ? "nothing" : qPrintable(name));
    }
    printf("\n");
}

static void wheel()
{
    long steps = 0;
    for (int round = 0; round < 100000; ++round) {
        std::vector<Window> all(roll(5));
        auto &before = Before::theHandler;
        auto &after = After::theHandler;
        before.d->model.m_clientList.clear();
        for (Window &window : all) {
            before.d->model.m_clientList << &window;
        }
        after.d->model.m_clientList = before.d->model.m_clientList;
        before.d->index = after.d->index = QModelIndex();
        before.d->wheelAngleDelta = after.d->wheelAngleDelta = 0;
        for (int turn = 0; turn < 20; ++turn) {
            const auto some = [] { return roll(3) == 0 ? 0 : roll(2) ? (roll(9) - 4) * 120 : roll(700) - 350; };
            QWheelEvent event(QPointF(), QPointF(), QPoint(), QPoint(some(), some()), Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
            QObject other;
            QObject *const watched = roll(10) ? qApp : &other;
            calls.clear(), did(QString::number(before.eventFilter(watched, &event))), did(QString::number(before.d->wheelAngleDelta));
            const auto was = calls;
            calls.clear(), did(QString::number(after.eventFilter(watched, &event))), did(QString::number(after.d->wheelAngleDelta));
            compare(was, calls, "wheel");
            steps += was.size() - 2;
        }
    }
    printf("2000000 turns of the wheel, %ld steps\n", steps);
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    lists();
    withoutList();
    keys();
    wheel();
    printf("%d differ\n\n", differences);

    printTimesHeader();
    clear();
    std::vector<Window> all(30);
    for (int i = 0; i < 30; ++i) {
        all[i].number = i, all[i].application = i / 3;
        workspace()->all << &all[i];
    }
    workspace()->stack = workspace()->chain.recent = workspace()->all;
    workspace()->active = &all[29];
    Before::theHandler.d->config = Before::TabBoxConfig(), After::theHandler.d->config = TabBoxConfig();
    printTimes("list of 30 windows", nanoseconds([&] { Before::theHandler.d->model.createClientList(false); }), nanoseconds([&] { After::theHandler.d->model.createClientList(false); }));
    printTimes("a step", nanoseconds([&] { Before::theHandler.d->index = Before::theHandler.nextPrev(true); }), nanoseconds([&] { After::theHandler.d->index = After::theHandler.nextPrev(true); }));
    const KeyboardKeyEvent event{KeyboardKeyState::Pressed, Qt::Key_Backtab, Qt::AltModifier | Qt::ShiftModifier};
    Before::theBox.m_tabGrab = After::theBox.m_tabGrab = true;
    printTimes("a key", nanoseconds([&] { calls.clear(), Before::theBox.keyPress(event); }), nanoseconds([&] { calls.clear(), After::theBox.keyPress(event); }));
    return differences != 0;
}
