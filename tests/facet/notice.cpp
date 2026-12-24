// Lets notifications slide out with KWin's original code and with ours, cut out of the effect. See tests/facet/compare.sh.
#include <QtCore>
#include <variant>

#include "compare.h"
#include "facet/motion.h"

using namespace KWin;

struct Screen
{
    RectF area;
    RectF geometryF() const { return area; }
};
struct EffectWindow
{
    RectF frame;
    enum { Normal, Notice, Critical, Dock } kind;
    bool hidden;
    const Screen *on;
    RectF frameGeometry() const { return frame; }
    const Screen *screen() const { return on; }
    bool isDock() const { return kind == Dock; }
    bool isNotification() const { return kind == Notice; }
    bool isCriticalNotification() const { return kind == Critical; }
    bool isHidden() const { return hidden; }
};
struct Effects
{
    QList<EffectWindow *> windows;
    QList<EffectWindow *> stackingOrder() const { return windows; }
};
static Effects theEffects, *effects = &theEffects;
static RectF panelGeometry(const EffectWindow *window) { return window->frame; }
namespace Before
{
#include "notice-old.inc"
}
namespace After
{
#include "notice-new.inc"
}

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(from, to); }

int main()
{
    int away[4]{}, behind = 0;
    Screen screen;
    for (int round = 0; round < 2000000; ++round) {
        screen.area = roll(2) ? RectF(0, 0, 2560, 1440) : RectF(2560, 200, 1536, 864);
        const RectF &s = screen.area;
        const double width = number(100, 500), height = number(40, 300), gap = roll(3) ? 16 : number(0, 700);
        // Where Plasma lets people put them, or anywhere
        const double xs[]{s.left() + gap, s.horizontalCenter() - width / 2, s.right() - gap - width, number(s.left() - 50, s.right() - width + 50)};
        const double ys[]{s.top() + gap, s.bottom() - gap - height, number(s.top() - 50, s.bottom() - height + 50)};
        EffectWindow notice{RectF(xs[roll(4)], ys[roll(3)], width, height), EffectWindow::Notice, false, &screen};
        std::vector<EffectWindow> others;
        for (int i = roll(5); i > 0; --i) {
            const RectF &n = notice.frame;
            const double thick = number(20, 60);
            const RectF places[]{
                RectF(s.left(), s.top(), s.width(), thick), RectF(s.left(), s.bottom() - thick, s.width(), thick), RectF(s.left(), s.top(), thick, s.height()), RectF(s.right() - thick, s.top(), thick, s.height()),
                n.translated(0, n.height() + 8), n.translated(0, -n.height() - 8), n.translated(number(-400, 400), number(-400, 400))};
            const int place = roll(7);
            others.push_back({places[place], place < 4 ? EffectWindow::Dock : decltype(notice.kind)(roll(4)), roll(8) == 0, &screen});
        }
        others.insert(others.begin() + roll(others.size() + 1), notice);
        theEffects.windows.clear();
        for (EffectWindow &window : others) {
            theEffects.windows << &window;
        }
        const QPointF before = Before::slideOffset(&notice), after = After::slideOffset(&notice);
        ++away[before.x() < 0 ? 0 : before.x() > 0 ? 1 : before.y() < 0 ? 2 : 3];
        behind += before.isNull();
        if ((before.x() != after.x() || before.y() != after.y()) && ++differences <= 10) {
            printf("differs: %g %g, ours %g %g\n", before.x(), before.y(), after.x(), after.y());
        }
    }
    printf("2000000 notifications: %d to the left, %d to the right, %d up, %d down, %d behind others: %d differ\n\n", away[0], away[1], away[2], away[3] - behind, behind, differences);

    printTimesHeader();
    EffectWindow notice{RectF(2100, 1100, 400, 200), EffectWindow::Notice, false, &screen}, panel{RectF(0, 1396, 2560, 44), EffectWindow::Dock, false, &screen}, window{RectF(0, 0, 900, 900), EffectWindow::Normal, false, &screen};
    screen.area = RectF(0, 0, 2560, 1440);
    theEffects.windows = {&window, &window, &window, &window, &panel, &notice};
    printTimes("way out", nanoseconds([&] { keep(Before::slideOffset(&notice)); }), nanoseconds([&] { keep(After::slideOffset(&notice)); }));
    return differences != 0;
}
