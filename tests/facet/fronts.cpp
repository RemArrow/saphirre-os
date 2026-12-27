// Asks KWin's original code and ours in which layer a made-up window is, what somebody gets hold of at its frame, how the
// pointer looks then, and what keys do while somebody pulls the window. Both are cut out of window.cpp. See
// tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "cursor.h"
#include "effect/globals.h"
#include "facet/front.h"
#include "utils/gravity.h"

namespace KWin
{
// From utils/gravity.cpp, which needs more than this.
Gravity::Gravity(Kind kind)
    : m_kind(kind)
{
}
Gravity::operator Kind() const { return m_kind; }

static bool locked = false;
struct Server
{
    bool isScreenLocked() const { return locked; }
};
static Server *waylandServer()
{
    static Server server;
    return &server;
}

struct Decoration
{
    Qt::WindowFrameSection section;
    Qt::WindowFrameSection sectionUnderMouse() const { return section; }
};

// Where the pointer goes.
struct Pointer
{
    QStringList *said;
    Pointer *pointer() { return this; }
    void warp(const QPointF &to) { *said << QStringLiteral("to %1 %2").arg(to.x(), 0, 'g', 17).arg(to.y(), 0, 'g', 17); }
};

#define ANSWERS(X)                                                                                                           \
    X(isOutline) X(isUnmanaged) X(isInternal) X(isPictureInPicture) X(isInputMethod) X(isLockScreenOverlay) X(isDesktop)     \
    X(isSplash) X(isDock) X(isAppletPopup) X(isPopupWindow) X(isOnScreenDisplay) X(isNotification) X(isCriticalNotification) \
    X(keepBelow) X(isActiveFullScreen) X(keepAbove) X(isDecorated) X(isDeleted) X(isResizable) X(isInteractiveMove) X(isInteractiveResize)

// What a window is and where somebody has got hold of it, the same on both sides.
struct State
{
#define X(name) bool name = false;
    ANSWERS(X)
#undef X
    Decoration decoration{};
    Gravity::Kind gravity = Gravity::Center;
    QPointF anchor;
};

struct Common
{
    State state;
    QStringList said;
#define X(name) bool name() const { return state.name; }
    ANSWERS(X)
#undef X
    const Decoration *decoration() const { return &state.decoration; }
    bool isInteractiveMoveResize() const { return isInteractiveMove() || isInteractiveResize(); }
    Gravity interactiveMoveResizeGravity() const { return state.gravity; }
    QPointF interactiveMoveResizeAnchor() const { return state.anchor; }
    void setInteractiveMoveResizePointerButtonDown(bool down) { said << QStringLiteral("down %1").arg(down); }
    void finishInteractiveMoveResize(bool cancel)
    {
        said << QStringLiteral("finish %1").arg(cancel);
        state.isInteractiveMove = state.isInteractiveResize = false;
    }
    void moveResizeCursorChanged(CursorShape shape) { said << QStringLiteral("pointer %1").arg(int(shape)); }
    struct
    {
        CursorShape cursor = Qt::ArrowCursor;
    } m_interactiveMoveResize;
};
}

#define SIDE(FILE)                                           \
    using namespace KWin;                                    \
    static Pointer pointer;                                  \
    static Pointer *input() { return &pointer; }             \
    struct Window : Common                                   \
    {                                                        \
        Layer belongsToLayer() const;                        \
        Gravity mouseGravity() const;                        \
        void keyPressEvent(QKeyCombination key_combination); \
        void updateInteractiveMoveResizeCursor();            \
    };

namespace Original
{
SIDE()
#include "fronts-old.inc"
}
namespace Ours
{
namespace Facet = KWin::Facet;
SIDE()
#include "fronts-new.inc"
}

using namespace KWin;

static void same(const char *what, const auto &original, const auto &ours, int about)
{
    if (original != ours && ++differences <= 12) {
        qWarning() << what << about << "original" << original << "ours" << ours;
    }
}

static State someState()
{
    State state;
    // Often only one or two things are true, because otherwise the first ones always decide.
    const int often = roll(4) ? 12 : 2;
#define X(name) state.name = roll(often) == 0;
    ANSWERS(X)
#undef X
    state.isDecorated = roll(8), state.isResizable = roll(5), state.isInteractiveMove = roll(2), state.isInteractiveResize = !state.isInteractiveMove && roll(4);
    state.decoration.section = Qt::WindowFrameSection(roll(11));
    state.gravity = Gravity::Kind(roll(9));
    state.anchor = QPointF(roll(-3000., 3000.), roll(4) ? roll(-3000., 3000.) : roll(3000));
    return state;
}

int main()
{
    static const int keys[] = {Qt::Key_Left, Qt::Key_Right, Qt::Key_Up, Qt::Key_Down, Qt::Key_Space, Qt::Key_Return, Qt::Key_Enter, Qt::Key_Escape,
                               Qt::Key_Home, Qt::Key_Tab, Qt::Key_Backspace, Qt::Key_A, Qt::Key_End, Qt::Key_PageUp, Qt::Key_unknown, 0};
    long layers[10] = {}, moved = 0, looks = 0;
    for (int round = 0; round < 3000000; ++round) {
        Original::Window original;
        Ours::Window ours;
        original.state = ours.state = someState();
        locked = roll(2);
        const Layer layer = original.belongsToLayer();
        same("layer", int(layer), int(ours.belongsToLayer()), round);
        ++layers[layer];
        same("held", int(original.mouseGravity()), int(ours.mouseGravity()), ours.state.decoration.section);
        original.updateInteractiveMoveResizeCursor(), ours.updateInteractiveMoveResizeCursor();
        looks += !original.said.isEmpty();
        Original::pointer.said = &original.said, Ours::pointer.said = &ours.said;
        for (int i = 0; i < 2; ++i) {
            const Qt::KeyboardModifiers modifiers = Qt::KeyboardModifiers(roll(32) << 25) /* any of shift, control, alt, meta and the number pad */;
            const QKeyCombination key(modifiers, Qt::Key(keys[roll(std::size(keys))]));
            original.keyPressEvent(key), ours.keyPressEvent(key);
        }
        moved += original.said.size() && original.said.last().startsWith(QLatin1String("to"));
        same("what happens", original.said, ours.said, round);
    }
    printf("3000000 windows, from back to front");
    for (const long count : layers) {
        printf(" %ld", count);
    }
    printf("; %ld times keys do something, %ld times the pointer looks different\n%d differences\n", moved, looks, differences);

    printTimesHeader();
    Original::Window original;
    Ours::Window ours;
    locked = false;
    printTimes("layer of a normal window", nanoseconds([&] { keep(original.belongsToLayer()); }), nanoseconds([&] { keep(ours.belongsToLayer()); }));
    original.state.isDecorated = ours.state.isDecorated = true;
    original.state.decoration.section = ours.state.decoration.section = Qt::BottomRightSection;
    printTimes("what one gets hold of", nanoseconds([&] { keep(original.mouseGravity()); }), nanoseconds([&] { keep(ours.mouseGravity()); }));
    return differences != 0;
}
