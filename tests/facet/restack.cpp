// Raises, lowers and looks for windows with KWin's original code and with ours, and lets both say who is active next. Everything
// is cut out of layers.cpp, activation.cpp and workspace.cpp and gets simple windows. See tests/facet/compare.sh.
//
// Every window of a group is in the stack, as in KWin once a window is managed.
//
// Not the same: when KWin looks for a wallpaper or for the window below the pointer without a screen, it asks windows whether they are
// on none, and crashes. Ours then looks on all of them.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/next.h"
#include "facet/restack.h"

using namespace KWin;

// The windows here are no objects of Qt's.
#define qobject_cast dynamic_cast
#undef qCWarning
#define qCWarning(category) QNoDebug()
#define KWIN_BUILD_X11 1
using xcb_window_t = uint32_t;

struct VirtualDesktop
{
};
struct LogicalOutput
{
    VirtualDesktop *current;
};
static VirtualDesktop desktops[3];
static LogicalOutput outputs[3];

// Everything that happens on the way.
static std::vector<QString> events;
static void happens(const char *what, const void *who = nullptr, const void *whom = nullptr) { events.push_back(QString::asprintf("%s %p %p", what, who, whom)); }

struct Pointed
{
    bool pointer;
    bool contains(QPointF) const { return pointer; }
};

struct Window
{
    virtual ~Window() = default;
    int number = 0;
    Layer m_layer = NormalLayer;
    LogicalOutput *m_output = outputs;
    bool client = true, deleted = false, shown = true, activity = true, tab = true, special = false, wallpaper = false, pointer = false;
    uint touched = 0; // screens
    QList<VirtualDesktop *> on;
    QList<Window *> children, parents;

    bool isClient() const { return client; }
    bool isUnmanaged() const { return !client; }
    bool isDeleted() const { return deleted; }
    bool isShown() const { return shown && !deleted; }
    bool isOnCurrentActivity() const { return activity; }
    bool isOnDesktop(VirtualDesktop *desktop) const { return on.isEmpty() || on.contains(desktop); }
    bool isOnCurrentDesktop() const { return isOnDesktop(m_output->current); }
    bool isOnOutput(LogicalOutput *output) const { return touched >> (output - outputs) & 1; }
    bool isOnActiveOutput() const;
    bool isDesktop() const { return wallpaper; }
    bool isSpecialWindow() const { return special; }
    bool wantsTabFocus() const
    {
        if (deleted) {
            happens("asked a closed window", this);
        }
        return tab;
    }
    Layer layer() const { return m_layer; }
    LogicalOutput *output() const { return m_output; }
    Pointed frameGeometry() const { return {pointer}; }
    void cancelAutoRaise() { happens("cancel", this); }
    void setStackingOrder(int) { }
    bool isTransient() const { return !parents.isEmpty(); }
    const QList<Window *> &transients() const { return children; }
    QList<Window *> mainWindows() const { return parents; }
    Window *transientFor() const { return parents.size() == 1 ? parents[0] : nullptr; }
    QList<Window *> allMainWindows() const
    {
        auto all = parents;
        for (const auto parent : parents) {
            all += parent->allMainWindows();
        }
        return all;
    }
    static bool belongToSameApplication(const Window *a, const Window *b);
};

struct X11Window;
struct Group
{
    QList<X11Window *> all;
    const QList<X11Window *> &members() const { return all; }
};
struct X11Window : Window
{
    Group *m_group = nullptr;
    int session = -1;
    bool preview = false;
    const Group *group() const { return m_group; }
    int sessionStackingOrder() const { return session; }
    bool hiddenPreview() const { return preview; }
    xcb_window_t window() const { return 1000 + number; }
};

// Nobody says that this is the same in both directions.
static bool same[70][70];
bool Window::belongToSameApplication(const Window *a, const Window *b) { return same[a->number][b->number]; }

struct Options
{
    bool separate, reasonable, mouse;
    bool isSeparateScreenFocus() const { return separate; }
    bool focusPolicyIsReasonable() const { return reasonable; }
    bool isNextFocusPrefersMouse() const { return mouse; }
};
static Options theOptions, *options = &theOptions;

struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager it;
        return &it;
    }
    VirtualDesktop *currentDesktop(LogicalOutput *output) const { return output->current; }
};
struct Cursors
{
    static Cursors *self()
    {
        static Cursors it;
        return &it;
    }
    Cursors *mouse() { return this; }
    QPointF pos() const { return {}; }
};
struct FocusChain
{
    Window *next = nullptr;
    bool has = false, usable = false;
    void moveAfterWindow(Window *window, Window *reference) { happens("after", window, reference); }
    void moveBeforeWindow(Window *window, Window *reference) { happens("before", window, reference); }
    Window *nextForDesktop(Window *, VirtualDesktop *) const { return next; }
    Window *getForActivation(VirtualDesktop *) const { return next; }
    bool contains(Window *, VirtualDesktop *) const { return has; }
    bool isUsableFocusCandidate(Window *, Window *) const { return usable; }
};
static FocusChain chain;
struct RootInfo
{
    xcb_window_t supportWindow() const { return 1; }
    void list(const char *name, const xcb_window_t *windows, int count)
    {
        QString line = QString::fromLatin1(name);
        for (int i = 0; i < count; ++i) {
            line += QChar(' ') + QString::number(windows[i]);
        }
        events.push_back(line);
    }
    void setClientList(const xcb_window_t *windows, int count) { list("list", windows, count); }
    void setClientListStacking(const xcb_window_t *windows, int count) { list("stacking", windows, count); }
};
static RootInfo root;
static RootInfo *rootInfo() { return &root; }
namespace Xcb
{
static void restackWindows(const QList<xcb_window_t> &windows) { root.list("restack", windows.data(), windows.size()); }
}
static LogicalOutput *theActiveOutput = outputs;
static bool focusWorks = true, showing = false;
bool Window::isOnActiveOutput() const { return isOnOutput(theActiveOutput); }

#define WORKSPACE(MORE) \
    struct Workspace \
    { \
        MORE \
        QList<Window *> unconstrained_stacking_order, stacking_order, m_windows; \
        QList<xcb_window_t> manual_overlays; \
        xcb_window_t guard = 2, *m_guardWindow = &guard; \
        FocusChain *m_focusChain = &chain; \
        Window *m_activeWindow = nullptr, *m_moveResizeWindow = nullptr; \
        int m_blockStackingUpdates = 0; \
        bool m_blockedPropagatingNewWindows = false, force_restacking = false; \
        void constrain(Window *below, Window *above); \
        void updateStackingOrder(bool propagate_new_windows = false); \
        void propagateWindows(bool propagate_new_windows); \
        void blockStackingUpdates(bool block); \
        bool areConstrained(const Window *below, const Window *above) const; \
        QList<Window *> constrainedStackingOrder(); \
        Window *topWindowOnDesktop(VirtualDesktop *desktop, LogicalOutput *output = nullptr, bool unconstrained = false, bool only_normal = true) const; \
        Window *findDesktop(VirtualDesktop *desktop, LogicalOutput *output) const; \
        Window *windowUnderMouse(LogicalOutput *output) const; \
        void raiseOrLowerWindow(Window *window); \
        void lowerWindow(Window *window, bool nogroup = false); \
        void raiseWindow(Window *window, bool nogroup = false); \
        void lowerWindowWithinApplication(Window *window); \
        void raiseWindowWithinApplication(Window *window); \
        void stackBelow(Window *window, Window *reference); \
        void stackAbove(Window *window, Window *reference); \
        void restackWindowUnderActive(Window *window); \
        void restoreSessionStackingOrder(X11Window *window); \
        QList<X11Window *> ensureStackingOrder(const QList<X11Window *> &list) const; \
        QList<Window *> ensureStackingOrder(const QList<Window *> &list) const; \
        void activateNextWindow(Window *window); \
        void activateWindowOnDesktop(VirtualDesktop *desktop); \
        const QList<Window *> &stackingOrder() const { return stacking_order; } \
        LogicalOutput *activeOutput() const { return theActiveOutput; } \
        bool showingDesktop() const { return showing; } \
        void closeActivePopup() { happens("popup"); } \
        void resetFocus() { happens("reset"); } \
        bool requestFocus(Window *window) \
        { \
            happens("focus", window); \
            return focusWorks; \
        } \
        void stackingOrderChanged() { happens("changed"); } \
    }; \
    struct StackingUpdatesBlocker \
    { \
        Workspace *workspace; \
        explicit StackingUpdatesBlocker(Workspace *it) \
            : workspace(it) \
        { \
            it->blockStackingUpdates(true); \
        } \
        ~StackingUpdatesBlocker() { workspace->blockStackingUpdates(false); } \
    }; \
    static Workspace *workspace();

namespace Original
{
struct Workspace;
WORKSPACE(struct Constraint {
    Window *below;
    Window *above;
    QList<Constraint *> parents;
    QList<Constraint *> children;
    bool enqueued = false;
}; QList<Constraint *> m_constraints; ~Workspace() { qDeleteAll(m_constraints); }
    Window *findWindowToActivateOnDesktop(VirtualDesktop *desktop);)
#include "restack-old.inc"
static Workspace *current;
static Workspace *workspace() { return current; }
}
namespace KWin
{
struct Workspace;
WORKSPACE(struct Holder { Facet::Constraints *it = Facet::facet_constraints_new(); Facet::Constraints *get() const { return it; } } m_constraints;
    ~Workspace() { Facet::facet_constraints_free(m_constraints.it); }
    Window *topmost(const QList<Window *> &stack, Facet::StackSearch wanted, VirtualDesktop *desktop, LogicalOutput *output) const;)
#include "restack-new.inc"
static Workspace *current;
[[maybe_unused]] static Workspace *workspace() { return current; }
}

static std::vector<std::unique_ptr<Window>> windows;
static std::vector<std::unique_ptr<Group>> groups;

static void furnish(int count)
{
    windows.clear();
    groups.clear();
    for (int i = 0; i < 3; ++i) {
        groups.push_back(std::make_unique<Group>());
        outputs[i].current = &desktops[roll(3)];
    }
    for (int i = 0; i < count; ++i) {
        const auto x11 = roll(2) ? new X11Window : nullptr;
        const auto window = x11 ? x11 : new Window;
        windows.emplace_back(window);
        window->number = i;
        window->m_layer = roll(3) ? NormalLayer : roll(2) ? ActiveLayer : Layer(roll(NumLayers));
        window->m_output = &outputs[roll(3)];
        window->client = !x11 || roll(8);
        window->deleted = roll(10) == 0;
        window->shown = roll(5);
        window->activity = roll(6);
        window->tab = roll(5);
        window->special = roll(6) == 0;
        window->wallpaper = roll(6) == 0;
        window->pointer = roll(3) == 0;
        window->touched = 1u << (window->m_output - outputs) | uint(roll(4) == 0) << roll(3);
        for (int on = roll(3); on > 0; --on) {
            window->on.append(&desktops[roll(3)]);
        }
        if (x11) {
            x11->session = roll(3) ? roll(6) : -1;
            x11->preview = roll(4) == 0;
            if (x11->client && !x11->deleted && roll(3)) {
                x11->m_group = groups[roll(3)].get();
                x11->m_group->all.append(x11);
            }
        }
        // Some have a parent, and those of X11 can have several.
        for (int parents = i && roll(3) == 0 ? 1 + (roll(3) == 0) : 0; parents > 0; --parents) {
            const auto parent = windows[roll(i)].get();
            if (!window->parents.contains(parent)) {
                window->parents.append(parent);
                parent->children.append(window);
            }
        }
    }
    for (auto &row : same) {
        for (bool &one : row) {
            one = roll(4) == 0;
        }
    }
}

int main(int argc, char **argv)
{
    Window stranger;
    const int rounds = argc > 1 ? atoi(argv[1]) : 40000;
    int steps = 0, found = 0, moved = 0, handed = 0;
    for (int round = 0; round < rounds; ++round) {
        const int count = 1 + roll(14);
        furnish(count);
        Original::Workspace before;
        KWin::Workspace after;
        Original::current = &before;
        KWin::current = &after;
        QList<Window *> all;
        for (const auto &window : windows) {
            all.append(window.get());
        }
        before.m_windows = after.m_windows = all;
        std::shuffle(all.begin(), all.end(), dice);
        before.unconstrained_stacking_order = after.unconstrained_stacking_order = all;
        for (const auto &window : windows) {
            for (const auto parent : std::as_const(window->parents)) {
                if (roll(4)) {
                    before.constrain(parent, window.get());
                    after.constrain(parent, window.get());
                }
            }
        }
        for (int overlay = roll(3); overlay > 0; --overlay) {
            before.manual_overlays.append(5000 + overlay);
            after.manual_overlays.append(5000 + overlay);
        }
        for (int step = 0; step < 12; ++step) {
            ++steps;
            theOptions = {roll(2) == 0, roll(4) != 0, roll(2) == 0};
            theActiveOutput = &outputs[roll(3)];
            focusWorks = roll(4);
            showing = roll(4) == 0;
            const auto any = [&] { return roll(4) ? windows[roll(count)].get() : nullptr; };
            chain = {any(), roll(2) == 0, roll(2) == 0};
            before.m_activeWindow = after.m_activeWindow = any();
            before.m_moveResizeWindow = after.m_moveResizeWindow = roll(2) ? before.m_activeWindow : any();
            const auto window = windows[roll(count)].get(), other = windows[roll(count)].get();
            const auto desktop = &desktops[roll(3)];
            const auto output = &outputs[roll(3)];
            const int what = roll(16), flags = roll(8);
            const auto run = [&](auto &workspace) -> QList<Window *> {
                switch (what) {
                case 0:
                    return {workspace.topWindowOnDesktop(desktop, flags & 1 ? output : nullptr, flags & 2, flags & 4)};
                case 1:
                    return {workspace.findDesktop(desktop, output)};
                case 2:
                    return {workspace.windowUnderMouse(output)};
                case 3:
                    workspace.raiseOrLowerWindow(window);
                    break;
                case 4:
                    workspace.lowerWindow(window, flags == 0);
                    break;
                case 5:
                    workspace.raiseWindow(window, flags == 0);
                    break;
                case 6:
                    workspace.lowerWindowWithinApplication(window);
                    break;
                case 7:
                    workspace.raiseWindowWithinApplication(window);
                    break;
                case 8:
                    workspace.stackBelow(window, other);
                    break;
                case 9:
                    workspace.stackAbove(window, other);
                    break;
                case 10:
                    workspace.restackWindowUnderActive(window);
                    break;
                case 11:
                    if (const auto x11 = dynamic_cast<X11Window *>(window)) {
                        workspace.restoreSessionStackingOrder(x11);
                    }
                    break;
                case 12:
                    workspace.updateStackingOrder(flags & 1);
                    break;
                case 13: {
                    // Also with some that are there twice, or not in the stack.
                    QList<Window *> some{window, other};
                    if (flags & 1) {
                        some.prepend(&stranger);
                    }
                    if (flags & 2) {
                        some << window << any();
                        some.removeAll(nullptr);
                    }
                    return workspace.ensureStackingOrder(some);
                }
                case 14:
                    workspace.activateNextWindow(flags ? workspace.m_activeWindow : window);
                    break;
                case 15:
                    workspace.activateWindowOnDesktop(desktop);
                    break;
                }
                return {};
            };
            const auto then = dice;
            const auto stack = before.unconstrained_stacking_order;
            events.clear();
            const auto first = run(before);
            const auto firstEvents = events;
            dice = then;
            events.clear();
            const auto second = run(after);
            found += !first.isEmpty() && first[0];
            moved += stack != before.unconstrained_stacking_order;
            handed += what >= 14 && firstEvents.size() > 1;
            if (first != second || firstEvents != events || before.unconstrained_stacking_order != after.unconstrained_stacking_order || before.stacking_order != after.stacking_order) {
                if (++differences < 6) {
                    printf("differ: round %d, step %d, kind %d with %d windows\n", round, step, what, count);
                }
                after.unconstrained_stacking_order = before.unconstrained_stacking_order;
                after.stacking_order = before.stacking_order;
            }
        }
    }
    printf("%d steps (%d found a window, %d changed the order, %d gave the keyboard on), %d differ\n", steps, found, moved, handed, differences);

    printTimesHeader();
    for (const int count : {10, 60}) {
        furnish(count);
        Original::Workspace before;
        KWin::Workspace after;
        for (const auto &window : windows) {
            window->deleted = false;
            before.unconstrained_stacking_order.append(window.get());
        }
        after.unconstrained_stacking_order = before.stacking_order = after.stacking_order = before.m_windows = after.m_windows = before.unconstrained_stacking_order;
        const auto window = windows[count / 2].get();
        before.m_activeWindow = after.m_activeWindow = windows[count / 3].get();
        const auto time = [&](const char *name, auto work) {
            events.clear();
            events.reserve(1 << 20);
            const auto quiet = [&](auto &workspace) {
                return nanoseconds([&] {
                    work(workspace);
                    events.clear();
                });
            };
            printTimes((std::to_string(count) + " windows, " + name).c_str(), quiet(before), quiet(after));
        };
        time("look", [](auto &workspace) {
            keep(workspace.topWindowOnDesktop(desktops, outputs));
        });
        time("raise or lower", [&](auto &workspace) {
            workspace.raiseOrLowerWindow(window);
        });
        time("below active", [&](auto &workspace) {
            workspace.restackWindowUnderActive(window);
        });
        time("tell X11", [](auto &workspace) {
            workspace.propagateWindows(true);
        });
        time("next", [](auto &workspace) {
            workspace.activateNextWindow(workspace.m_activeWindow);
        });
    }
    return differences != 0;
}
