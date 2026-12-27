// Switches to the window in a direction and gives windows shortcuts, with KWin's original code and with ours. Both are cut out
// of useractions.cpp and get simple windows. See tests/facet/compare.sh.
//
// One thing differs on purpose: the original has no answer for the directions "previous" and "next" and runs into undefined
// behaviour, ours finds no window. Nobody asks for them, so they aren't compared.
#include <QtCore>
#include <QtGui>
#include <ranges>

#include "compare.h"
#include "core/rect.h"
#include "facet/shortcut.h"
#include "facet/toward.h"

using namespace KWin;

struct VirtualDesktop
{
};
struct VirtualDesktopManager
{
    VirtualDesktop desktops[2];
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    VirtualDesktop *currentDesktop(int) { return &desktops[0]; }
};
struct Rules
{
    QString checkShortcut(const QString &text) const { return text; }
};
// Which shortcuts other windows and programs have
static QList<QKeySequence> taken;

#define CLASSES                                                                                                         \
    struct Window                                                                                                       \
    {                                                                                                                   \
        RectF frame;                                                                                                    \
        bool client = true, focus = true, minimized = false, here = true;                                               \
        VirtualDesktop *desktop = nullptr;                                                                              \
        QKeySequence _shortcut;                                                                                         \
        int updates = 0;                                                                                                \
        Rules theRules;                                                                                                 \
        double x() const { return frame.x(); }                                                                          \
        double y() const { return frame.y(); }                                                                          \
        double width() const { return frame.width(); }                                                                  \
        double height() const { return frame.height(); }                                                                \
        int output() const { return 0; }                                                                                \
        bool isClient() const { return client; }                                                                        \
        bool wantsTabFocus() const { return focus; }                                                                    \
        bool isMinimized() const { return minimized; }                                                                  \
        bool isOnCurrentActivity() const { return here; }                                                               \
        bool isOnDesktop(VirtualDesktop *which) const { return !desktop || desktop == which; }                          \
        const Rules *rules() const { return &theRules; }                                                                \
        QKeySequence shortcut() const { return _shortcut; }                                                             \
        void setShortcutInternal() { ++updates; }                                                                       \
        void setShortcut(const QString &cut);                                                                           \
    };                                                                                                                  \
    struct Workspace                                                                                                    \
    {                                                                                                                   \
        enum Direction {                                                                                                \
            DirectionNorth,                                                                                             \
            DirectionEast,                                                                                              \
            DirectionSouth,                                                                                             \
            DirectionWest,                                                                                              \
            DirectionPrev,                                                                                              \
            DirectionNext,                                                                                              \
        };                                                                                                              \
        QList<Window *> stack;                                                                                          \
        Window *m_activeWindow = nullptr, *activated = nullptr;                                                         \
        Rect desk;                                                                                                      \
        const QList<Window *> &stackingOrder() const { return stack; }                                                  \
        Rect geometry() const { return desk; }                                                                          \
        void activateWindow(Window *window) { activated = window; }                                                     \
        bool shortcutAvailable(const QKeySequence &cut, Window *ignore) const { return cut == ignore->shortcut() || !taken.contains(cut); } \
        void switchWindow(Direction direction);                                                                         \
        bool switchWindow(Window *window, Direction direction, QPoint curPos, VirtualDesktop *desktop);                 \
    };                                                                                                                  \
    static Workspace theWorkspace;                                                                                      \
    static Workspace *workspace() { return &theWorkspace; }

namespace Before
{
CLASSES
#include "actions-old.inc"
}
namespace After
{
CLASSES
#include "actions-new.inc"
}

static void differs(const QString &what)
{
    if (++differences <= 12) {
        printf("differs: %s\n", qPrintable(what));
    }
}

template<typename Space, typename Window>
static void fill(Space &space, std::vector<Window> &windows, int active, const Rect &desk)
{
    space.stack.clear();
    for (Window &window : windows) {
        space.stack << &window;
    }
    space.m_activeWindow = active < 0 ? nullptr : &windows[active];
    space.activated = nullptr;
    space.desk = desk;
}

static void directions()
{
    long found = 0, none = 0, turned = 0;
    for (int round = 0; round < 1000000; ++round) {
        std::vector<Before::Window> before(roll(9));
        std::vector<After::Window> after(before.size());
        const bool even = roll(2); // so that several are as close
        for (auto &&[a, b] : std::views::zip(before, after)) {
            a.frame = even ? RectF(roll(5) * 100, roll(5) * 100, 100, 100) : RectF(roll(-2000.0, 6000.0), roll(-2000.0, 4000.0), roll(0.0, 3000.0), roll(0.0, 2000.0));
            a.client = roll(8), a.focus = roll(8), a.minimized = roll(8) == 0, a.here = roll(8);
            a.desktop = roll(2) ? nullptr : &VirtualDesktopManager::self()->desktops[roll(2)];
            b.frame = a.frame, b.client = a.client, b.focus = a.focus, b.minimized = a.minimized, b.here = a.here, b.desktop = a.desktop;
        }
        const int active = before.empty() || roll(50) == 0 ? -1 : roll(before.size());
        const Rect desk(0, 0, 1 + roll(5000), 1 + roll(3000));
        fill(Before::theWorkspace, before, active, desk);
        fill(After::theWorkspace, after, active, desk);
        const int direction = roll(4);
        Before::theWorkspace.switchWindow(Before::Workspace::Direction(direction));
        After::theWorkspace.switchWindow(After::Workspace::Direction(direction));
        const auto a = Before::theWorkspace.activated;
        const auto b = After::theWorkspace.activated;
        const ptrdiff_t first = a ? a - before.data() : -1, second = b ? b - after.data() : -1;
        if (first != second) {
            differs(QStringLiteral("direction %1: %2 instead of %3").arg(direction).arg(second).arg(first));
        }
        ++(a ? found : none);
        if (a) {
            const QPointF way = a->frame.center() - before[active].frame.center();
            turned += direction == 0 ? way.y() > 1 : direction == 1 ? way.x() < -1 : direction == 2 ? way.y() < -1 : way.x() > 1;
        }
    }
    printf("1000000 directions: %ld windows found, %ld of them from the other end, %ld times none\n", found, turned, none);
}

static QString shortcutText()
{
    static const QStringList parts{"Meta+", "Alt+", "Ctrl+", "Shift+", "A", "B", "F1", "X", "(", ")", "(ABC)", "(AB)", "+", " - ", " - ", "-", " ", ",", ", ", "\n", "\r", "é", "(é,x)", "nonsense", "Meta+(XYZ)", "Alt+F1", "Meta+X", "\U0001f600", "Meta+(\U0001f600)"};
    QString text;
    for (int i = roll(8); i > 0; --i) {
        text += parts[roll(parts.size())];
    }
    return text;
}

static void shortcuts()
{
    long given = 0, removed = 0, kept = 0, several = 0;
    for (int round = 0; round < 100000; ++round) {
        taken.clear();
        for (int i = roll(4); i > 0; --i) {
            taken << QKeySequence(QStringList{"Meta+A", "Meta+X", "Meta+B", "Alt+F1", "Alt+A", "Meta+Y"}[roll(6)]);
        }
        Before::Window before;
        After::Window after;
        before._shortcut = after._shortcut = QKeySequence(roll(2) ? QStringList{"Meta+A", "Meta+B", "Meta+X", "Alt+F1", "A", "B"}[roll(6)] : roll(2) ? QString() : shortcutText());
        const QString text = roll(20) ? shortcutText() : before._shortcut.toString();
        const QKeySequence had = before._shortcut;
        before.setShortcut(text), after.setShortcut(text);
        if (before._shortcut != after._shortcut || before.updates != after.updates) {
            differs(QStringLiteral("'%1' with '%2' before: '%3' instead of '%4'").arg(text, had.toString(), after._shortcut.toString(), before._shortcut.toString()));
        }
        ++(!before.updates ? kept : before._shortcut.isEmpty() ? removed : given);
        several += before.updates && text.contains(u'(');
    }
    printf("100000 shortcuts: %ld given, %ld taken away, %ld left as they were, %ld from a list\n", given, removed, kept, several);
}

int main()
{
    setvbuf(stdout, nullptr, _IOLBF, 0);
    directions();
    shortcuts();
    printf("%d differ\n\n", differences);

    printTimesHeader();
    std::vector<Before::Window> before(40);
    std::vector<After::Window> after(40);
    for (auto &&[a, b] : std::views::zip(before, after)) {
        a.frame = b.frame = RectF(roll(3000), roll(1500), 800, 600);
    }
    fill(Before::theWorkspace, before, 3, Rect(0, 0, 3840, 2160));
    fill(After::theWorkspace, after, 3, Rect(0, 0, 3840, 2160));
    printTimes("switch among 40 windows", nanoseconds([&] { Before::theWorkspace.switchWindow(Before::Workspace::DirectionEast); }), nanoseconds([&] { After::theWorkspace.switchWindow(After::Workspace::DirectionEast); }));
    Before::Window one;
    After::Window other;
    taken = {QKeySequence("Meta+A")};
    const QString text = QStringLiteral("Meta+(ABC) - Alt+F1");
    printTimes("a list of shortcuts", nanoseconds([&] { one._shortcut = QKeySequence(), one.setShortcut(text); }), nanoseconds([&] { other._shortcut = QKeySequence(), other.setShortcut(text); }));
    return differences != 0;
}
