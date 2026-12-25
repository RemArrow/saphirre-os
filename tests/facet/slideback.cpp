// Compare the original manager, destinations and elevation chains. The return trip
// used to remove entries while iterating the same list. Rust decides from a snapshot.
// Malformed modal cycles are now visited once, and deleted destinations are forgotten.
#include <QtGui>
#include "compare.h"
#include "facet/slideback.h"
using namespace KWin;

namespace KWin {
struct WindowPaintData
{
    QPointF by;
    QVector2D scale;
    void operator+=(QPointF p) { by = p; }
    void operator*=(QVector2D s) { scale = s; }
};
struct EffectWindow
{
    RectF frame;
    int flags;
    RectF frameGeometry() const { return frame; }
    double x() const { return frame.left(); }
    double y() const { return frame.top(); }
    double width() const { return frame.width(); }
    double height() const { return frame.height(); }
    QPointF pos() const { return frame.topLeft(); }
    bool isDialog() const { return flags & 1; }
    bool isNormalWindow() const { return !isDock() && !isDialog(); }
    bool isDock() const { return flags & 2; }
    bool keepAbove() const { return flags & 4; }
    bool isDeleted() const { return flags & 8; }
    bool isMinimized() const { return flags & 16; }
    bool isOnCurrentDesktop() const { return !(flags & 32); }
    bool isOnCurrentActivity() const { return !(flags & 64); }
    EffectWindow *parent = nullptr;
    bool isModal() const { return parent; }
    QList<EffectWindow *> mainWindows() const { return {parent}; }
};
struct Effects
{
    double speed;
    double animationTimeFactor() const { return speed; }
    void setElevatedWindow(EffectWindow *, bool) {}
};
static Effects state, *effects = &state;
#define STACK \
    struct SlideBackEffect { \
        WindowMotionManager motionManager; \
        QList<EffectWindow *> oldStackingOrder, elevatedList, coveringWindows; \
        QHash<EffectWindow *, QRect> destinationList; \
        void windowRaised(EffectWindow *); \
        QRect getSlideDestination(const QRect &, const QRect &); \
        bool isWindowUsable(EffectWindow *); \
        bool intersects(EffectWindow *, const QRect &); \
        QRect getModalGroupGeometry(EffectWindow *); \
    };
namespace Before {
#include "motion-old.inc"
STACK
#include "slideback-old.inc"
}
#include "motion-new.inc"
STACK
#include "slideback-new.inc"
}

int main()
{
    auto check = [](bool ok, const char *what) {
        if (!ok && ++differences < 10) printf("differs: %s\n", what);
    };
    EffectWindow windows[10];
    EffectWindow *w = windows;
    for (int round = 0; round < 30000; ++round) {
        state.speed = roll(4) ? 1.0 : roll(3) ? roll(0.4, 3.0) : 0.0;
        Before::SlideBackEffect a;
        SlideBackEffect b;
        for (auto &window : windows) {
            window = {RectF(roll(-900.0, 800.0), roll(-500.0, 500.0), roll(1.0, 950.0), roll(1.0, 750.0)), roll(3) ? 0 : roll(128)};
            a.oldStackingOrder << &window;
        }
        if (roll(5) == 0) w->parent = &windows[8];
        b.oldStackingOrder = a.oldStackingOrder;
        a.windowRaised(w);
        b.windowRaised(w);
        check(a.elevatedList == b.elevatedList && a.coveringWindows == b.coveringWindows && a.destinationList == b.destinationList, "cover");
        auto &one = a.motionManager;
        auto &two = b.motionManager;
        one.manage(w);
        two.manage(w);
        for (int i = 0; i < 60; ++i) {
            if (!i || roll(30) == 0) {
                QPoint target(roll(1500), roll(1000));
                double scale = roll(2) ? roll(0.3, 2.0) : 1.0, y = roll(2) ? 0.0 : roll(0.3, 2.0);
                one.moveWindow(w, target, scale, y);
                two.moveWindow(w, target, scale, y);
                check(one.targetGeometry(w) == two.targetGeometry(w), "target");
            }
            if (roll(40) == 0) { // someone turns animations on, off, or changes their speed
                state.speed = roll(3) ? roll(0.4, 3.0) : 0.0;
            }
            int time = roll(30);
            one.calculate(time);
            two.calculate(time);
            WindowPaintData first, second;
            one.apply(w, first);
            two.apply(w, second);
            check(first.by.x() == second.by.x() && first.by.y() == second.by.y() && first.scale == second.scale, "motion");
            check(one.transformedGeometry(w) == two.transformedGeometry(w) && one.isWindowMoving(w) == two.isWindowMoving(w), "geometry");
        }
    }
    printf("30000 stacks and 1800000 frames: %d differ\n", differences);
    printTimesHeader();
    state.speed = 1;
    Before::WindowMotionManager before;
    WindowMotionManager after;
    auto time = [&](auto &manager) {
        manager.manage(w);
        int x = 0;
        return nanoseconds([&] { manager.moveWindow(w, QPoint(++x, 10)); manager.calculate(16); keep(manager.transformedGeometry(w)); });
    };
    printTimes("move and advance", time(before), time(after));
    return differences != 0;
}
