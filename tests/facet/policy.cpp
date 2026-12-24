// Keeps track of the last used windows, and moves through virtual desktops, with KWin's original code and with ours. Both
// are cut out of focuschain.cpp and virtualdesktops.cpp and get simple windows. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/policy.h"

using namespace KWin;

namespace KWin
{
class LogicalOutput
{
};
class VirtualDesktop
{
public:
    uint number = 0;
    uint x11DesktopNumber() const { return number; }
};
class Window
{
public:
    bool shown = true, activity = true, tab = true, deleted = false;
    int application = 0;
    QList<VirtualDesktop *> places;
    LogicalOutput *screen = nullptr;

    bool isShown() const { return shown; }
    bool isOnCurrentActivity() const { return activity; }
    bool wantsTabFocus() const { return tab; }
    bool isDeleted() const { return deleted; }
    QList<VirtualDesktop *> desktops() const { return places; }
    bool isOnAllDesktops() const { return places.isEmpty(); }
    bool isOnDesktop(VirtualDesktop *desktop) const { return isOnAllDesktops() || places.contains(desktop); }
    bool isOnCurrentDesktop() const;
    LogicalOutput *output() const { return screen; }
    bool isOnOutput(LogicalOutput *output) const { return screen == output; }
    static bool belongToSameApplication(const Window *a, const Window *b) { return a->application == b->application; }
};
}

static LogicalOutput screens[2];
static VirtualDesktop desktops[25];
static VirtualDesktop *shownOn[2] = {&desktops[0], &desktops[0]};
static LogicalOutput *activeScreen = &screens[0];
bool Window::isOnCurrentDesktop() const { return isOnDesktop(shownOn[activeScreen - screens]); }

struct Everything
{
    LogicalOutput *activeOutput() const { return activeScreen; }
};
static Everything *workspace()
{
    static Everything everything;
    return &everything;
}

// What both sides of the desktops need around them.
struct Around
{
    enum class Direction { Up, Down, Right, Left, Next, Previous };
    QList<VirtualDesktop *> m_desktops;
    uint m_rows = 2;
    bool wraps = false;
    int now = 0;
    QPointF m_currentDesktopOffset;
    QList<int> said;

    uint count() const { return m_desktops.size(); }
    VirtualDesktop *currentDesktop(LogicalOutput * = nullptr) const { return m_desktops.at(now); }
    bool isNavigationWrappingAround() const { return wraps; }
    void setCurrent(VirtualDesktop *desktop) { said << 1000 + m_desktops.indexOf(desktop); }
    void currentChangingCancelled() { said << -1; }
    void layoutChanged(int columns, int rows) { said << columns << rows; }
    void rowsChanged(uint rows) { said << rows; }
    VirtualDesktop *desktopForX11Id(uint) const { return nullptr; }
};
#define FUNCTIONS                                                                                             \
    VirtualDesktop *above(VirtualDesktop *desktop, bool wrap) const;                                          \
    VirtualDesktop *below(VirtualDesktop *desktop, bool wrap) const;                                          \
    VirtualDesktop *toLeft(VirtualDesktop *desktop, bool wrap) const;                                         \
    VirtualDesktop *toRight(VirtualDesktop *desktop, bool wrap) const;                                        \
    VirtualDesktop *next(VirtualDesktop *desktop, bool wrap) const;                                           \
    VirtualDesktop *previous(VirtualDesktop *desktop, bool wrap) const;                                       \
    VirtualDesktop *inDirection(VirtualDesktop *desktop, Direction direction, bool wrap);                     \
    void gestureReleasedX();                                                                                  \
    void gestureReleasedY();                                                                                  \
    void updateLayout();

namespace Original
{
struct VirtualDesktopManager : Around
{
    static VirtualDesktopManager *self() { return nullptr; }
#include "grid-class.inc"
    VirtualDesktopGrid m_grid;
    FUNCTIONS
};
using VirtualDesktopGrid = VirtualDesktopManager::VirtualDesktopGrid;
static const double GESTURE_SWITCH_THRESHOLD = .25;
#include "desktops-old.inc"
}
namespace Ours
{
struct VirtualDesktopManager : Around
{
    static VirtualDesktopManager *self() { return nullptr; }
#include "grid-class.inc"
    VirtualDesktopGrid m_grid;
    VirtualDesktop *neighbor(VirtualDesktop *desktop, Direction direction, bool wrap) const;
    void endSwipe(bool horizontal, double offset);
    FUNCTIONS
};
using VirtualDesktopGrid = VirtualDesktopManager::VirtualDesktopGrid;
#include "desktops-new.inc"
}

namespace Focus
{
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    VirtualDesktop *currentDesktop(LogicalOutput *output) const { return shownOn[output - screens]; }
};
namespace Original
{
#include "focuschain-old.inc"
}
namespace Ours
{
#include "focuschain-new.inc"
}
}

template<typename T>
static void same(const char *what, const T &original, const T &ours)
{
    if (original != ours && ++differences <= 12) {
        qWarning() << what << "original" << original << "ours" << ours;
    }
}

static void compareFocus()
{
    long answers = 0, found = 0;
    for (int round = 0; round < 3000; ++round) {
        Focus::Original::FocusChain original;
        Focus::Ours::FocusChain ours;
        std::vector<Window> windows(1 + roll(12));
        const int used = 1 + roll(5);
        const auto somewhere = [&] {
            QList<VirtualDesktop *> places;
            for (int i = roll(4); i > 0; --i) {
                if (auto desktop = &desktops[roll(used)]; !places.contains(desktop)) {
                    places << desktop;
                }
            }
            return places;
        };
        for (auto &window : windows) {
            window.application = roll(4), window.screen = &screens[roll(2)], window.places = somewhere();
        }
        const auto any = [&] { return &windows[roll(windows.size())]; };
        const auto anyOrNone = [&] { return roll(6) ? any() : nullptr; };
        for (int i = 0; i < used; ++i) {
            original.addDesktop(&desktops[i]), ours.addDesktop(&desktops[i]);
        }
        for (int step = 0; step < 150; ++step) {
            Window *window = any();
            switch (roll(12)) {
            case 0:
                window->shown = roll(4), window->activity = roll(4), window->tab = roll(6), window->deleted = !roll(12);
                break;
            case 1:
                window->places = somewhere(), window->screen = &screens[roll(2)];
                break;
            case 2: {
                shownOn[roll(2)] = &desktops[roll(used)], activeScreen = &screens[roll(2)];
                const bool separate = roll(2);
                original.setSeparateScreenFocus(separate), ours.setSeparateScreenFocus(separate);
                break;
            }
            case 3: {
                Window *active = anyOrNone();
                original.setActiveWindow(active), ours.setActiveWindow(active);
                break;
            }
            case 4:
                original.remove(window), ours.remove(window);
                break;
            case 5: {
                auto desktop = &desktops[roll(used)];
                if (roll(2)) {
                    original.addDesktop(desktop), ours.addDesktop(desktop);
                } else {
                    original.removeDesktop(desktop), ours.removeDesktop(desktop);
                }
                break;
            }
            case 6: {
                Window *reference = any();
                original.moveAfterWindow(window, reference), ours.moveAfterWindow(window, reference);
                break;
            }
            case 7: {
                Window *reference = any();
                original.moveBeforeWindow(window, reference), ours.moveBeforeWindow(window, reference);
                break;
            }
            default: {
                const int change = roll(3);
                original.update(window, Focus::Original::FocusChain::Change(change)), ours.update(window, Focus::Ours::FocusChain::Change(change));
            }
            }
            same("last of all", original.firstMostRecentlyUsed(), ours.firstMostRecentlyUsed());
            Window *reference = anyOrNone();
            same("one before", original.nextMostRecentlyUsed(reference), ours.nextMostRecentlyUsed(reference));
            same("known", original.contains(window), ours.contains(window));
            for (int i = 0; i < used + 1; ++i) {
                auto desktop = &desktops[i];
                same("on desktop", original.contains(window, desktop), ours.contains(window, desktop));
                same("to activate", original.getForActivation(desktop), ours.getForActivation(desktop));
                same("to activate on a screen", original.getForActivation(desktop, &screens[1]), ours.getForActivation(desktop, &screens[1]));
                const auto next = original.nextForDesktop(reference, desktop);
                same("next on a desktop", next, ours.nextForDesktop(reference, desktop));
                found += next != nullptr, ++answers;
            }
            if (reference) {
                same("usable", original.isUsableFocusCandidate(window, reference), ours.isUsableFocusCandidate(window, reference));
            }
        }
        // The whole order at the end, one window after the other.
        Window *a = original.firstMostRecentlyUsed(), *b = ours.firstMostRecentlyUsed();
        for (size_t i = 0; i < windows.size() && a && b; ++i) {
            a = original.nextMostRecentlyUsed(a), b = ours.nextMostRecentlyUsed(b);
            same("order", a, b);
        }
    }
    printf("focus: %ld of %ld searches found a window\n", found, answers);
}

static void compareDesktops()
{
    for (int count = 1; count <= 25; ++count) {
        for (int rows = 1; rows <= 26; ++rows) {
            Original::VirtualDesktopManager original;
            Ours::VirtualDesktopManager ours;
            for (int i = 0; i < count; ++i) {
                original.m_desktops << &desktops[i], ours.m_desktops << &desktops[i];
            }
            original.m_rows = ours.m_rows = rows;
            original.updateLayout(), ours.updateLayout();
            for (int index = 0; index < count; ++index) {
                original.now = ours.now = index;
                for (int wrap = 0; wrap < 2; ++wrap) {
                    original.wraps = ours.wraps = wrap;
                    for (VirtualDesktop *from : {static_cast<VirtualDesktop *>(nullptr), &desktops[index]}) {
                        for (int direction = 0; direction < 6; ++direction) {
                            same("direction", original.inDirection(from, Around::Direction(direction), wrap), ours.inDirection(from, Around::Direction(direction), wrap));
                        }
                        same("above", original.above(from, wrap), ours.above(from, wrap));
                        same("below", original.below(from, wrap), ours.below(from, wrap));
                        same("left", original.toLeft(from, wrap), ours.toLeft(from, wrap));
                        same("right", original.toRight(from, wrap), ours.toRight(from, wrap));
                        same("next", original.next(from, wrap), ours.next(from, wrap));
                        same("previous", original.previous(from, wrap), ours.previous(from, wrap));
                    }
                    for (double offset : {-3.0, -0.25, -0.2499, 0.0, 0.2499, 0.25, 0.7, qQNaN()}) {
                        original.m_currentDesktopOffset = ours.m_currentDesktopOffset = {offset, offset};
                        original.gestureReleasedX(), ours.gestureReleasedX();
                        same("offset", original.m_currentDesktopOffset, ours.m_currentDesktopOffset);
                        original.m_currentDesktopOffset = ours.m_currentDesktopOffset = {offset, offset};
                        original.gestureReleasedY(), ours.gestureReleasedY();
                    }
                }
            }
            same("signals", original.said, ours.said);
        }
    }
}

int main()
{
    compareFocus();
    compareDesktops();
    printf("%d differences\n", differences);

    printTimesHeader();
    std::vector<Window> windows(30);
    Focus::Original::FocusChain original;
    Focus::Ours::FocusChain ours;
    for (int i = 0; i < 4; ++i) {
        original.addDesktop(&desktops[i]), ours.addDesktop(&desktops[i]);
    }
    for (auto &window : windows) {
        window.application = roll(8), window.screen = &screens[0], window.places = {&desktops[roll(4)]};
        original.update(&window, Focus::Original::FocusChain::MakeFirst), ours.update(&window, Focus::Ours::FocusChain::MakeFirst);
    }
    int i = 0;
    printTimes("another window gets used", nanoseconds([&] { original.update(&windows[i++ % 30], Focus::Original::FocusChain::MakeFirst); }), nanoseconds([&] { ours.update(&windows[i++ % 30], Focus::Ours::FocusChain::MakeFirst); }));
    printTimes("which one is next", nanoseconds([&] { keep(original.nextForDesktop(&windows[3], &desktops[1])); }), nanoseconds([&] { keep(ours.nextForDesktop(&windows[3], &desktops[1])); }));
    return differences != 0;
}
