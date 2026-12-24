// Draws windows into their icons with KWin's original magic lamp and with ours, which are both cut out of the effect.
// See tests/facet/compare.sh.
//
// The original throws corners far to the side when they are already behind the edge of the panel. That is corrected in it
// for this comparison. Left out is what it does when the pointer is exactly at the lower or right border of a window
// without an icon (the lamp goes up), and corners that become "not a number" at the very start.
#include <QtCore>
#include <cmath>

#include "compare.h"
#include "facet/lamp.h"

using namespace KWin;

struct EffectWindow
{
    RectF frame, icon;
    bool dock = false, hidden = false;
    RectF frameGeometry() const { return frame; }
    RectF iconGeometry() const { return icon; }
    bool isDock() const { return dock; }
    bool isHidden() const { return hidden; }
    qreal width() const { return frame.width(); }
    qreal height() const { return frame.height(); }
};
enum clientAreaOption {
    ScreenArea,
};
struct Effects
{
    QList<EffectWindow *> windows;
    RectF screens[2]{RectF(0, 0, 2560, 1440), RectF(2560, 200, 1536, 864)};
    QList<EffectWindow *> stackingOrder() const { return windows; }
    RectF clientArea(clientAreaOption, const QPointF &at) const { return screens[at.x() >= 2560]; }
    RectF clientArea(clientAreaOption option, const EffectWindow *window) const { return clientArea(option, window->frame.center()); }
};
static Effects theEffects, *effects = &theEffects;
static QPointF thePointer;
struct WindowPaintData
{
};
struct Animation
{
    struct
    {
        double at;
        double value() const { return at; }
    } timeLine;
};
#define LAMP                                                                               \
    struct MagicLampEffect                                                                 \
    {                                                                                      \
        enum IconPosition {                                                                \
            Top,                                                                           \
            Bottom,                                                                        \
            Left,                                                                          \
            Right,                                                                         \
        };                                                                                 \
        QHash<EffectWindow *, Animation> m_animations;                                     \
        static QPointF cursorPos() { return thePointer; }                                  \
        void apply(EffectWindow *w, int mask, WindowPaintData &data, WindowQuadList &quads); \
    };
namespace Before
{
LAMP
#include "lamp-old.inc"
}
namespace After
{
LAMP
#include "lamp-new.inc"
}

static double number(double from, double to) { return roll(2) ? std::round(roll(from, to)) : roll(from, to); }

static WindowQuadList whole(const EffectWindow &window)
{
    // With its shadow
    const double left = -roll(3) * 20, top = -roll(3) * 20, right = window.width() - left, bottom = window.height() - top;
    WindowQuad quad;
    quad[0] = WindowVertex(left, top, 0, 0);
    quad[1] = WindowVertex(right, top, 1, 0);
    quad[2] = WindowVertex(right, bottom, 1, 1);
    quad[3] = WindowVertex(left, bottom, 0, 1);
    WindowQuadList quads;
    quads.append(quad);
    return quads;
}

int main()
{
    int corners = 0, skipped = 0, pointers = 0, panels = 0, none = 0;
    double largest = 0;
    for (int round = 0; round < 100000; ++round) {
        const RectF screen = theEffects.screens[roll(2)];
        EffectWindow window;
        window.frame = RectF(number(screen.left() - 100, screen.right() - 200), number(screen.top(), screen.bottom() - 200), number(80, 1400), number(60, 900));
        // An icon in a panel at one of the edges
        EffectWindow panel;
        panel.dock = true;
        panel.hidden = roll(5) == 0;
        const double thick = number(24, 90), along = roll(0.0, 0.9);
        switch (roll(4)) {
        case 0: panel.frame = RectF(screen.left(), screen.top(), screen.width(), thick); break;
        case 1: panel.frame = RectF(screen.left(), screen.bottom() - thick, screen.width(), thick); break;
        case 2: panel.frame = RectF(screen.left(), screen.top(), thick, screen.height()); break;
        case 3: panel.frame = RectF(screen.right() - thick, screen.top(), thick, screen.height()); break;
        }
        const RectF &p = panel.frame;
        window.icon = p.width() > p.height() ? RectF(p.left() + along * p.width(), p.top(), number(20, 200), thick) : RectF(p.left(), p.top() + along * p.height(), thick, number(20, 90));
        theEffects.windows = {&window};
        if (roll(4)) {
            theEffects.windows << &panel;
        }
        thePointer = roll(2) ? QPointF(number(screen.left(), screen.right()), number(screen.top(), screen.bottom())) : window.frame.center() + QPointF(number(-700, 700), number(-450, 450));
        const Rect frame = window.frame.toRect();
        if (roll(3) == 0 && thePointer.toPoint().x() != frame.right() && thePointer.toPoint().y() != frame.bottom()) {
            window.icon = RectF();
            ++pointers;
        } else {
            ++(theEffects.windows.size() == 2 ? panels : none);
        }

        const Animation animation{{roll(8) ? roll(0.0, 1.0) : roll(2)}};
        Before::MagicLampEffect before{{{&window, animation}}};
        After::MagicLampEffect after{{{&window, animation}}};
        WindowQuadList one = whole(window), two = one;
        WindowPaintData data;
        before.apply(&window, 0, data, one);
        after.apply(&window, 0, data, two);
        if (one.size() != two.size() || one.size() < 4) {
            ++differences;
            continue;
        }
        for (int i = 0; i < one.size(); ++i) {
            for (int k = 0; k < 4; ++k) {
                const double x = one[i][k].x(), y = one[i][k].y();
                if (std::isnan(x) || std::isnan(y)) {
                    ++skipped;
                    continue;
                }
                const double away = std::max(std::abs(two[i][k].x() - x), std::abs(two[i][k].y() - y));
                largest = std::max(largest, away);
                ++corners;
                if (!(away < 0.01) && ++differences <= 10) {
                    printf("differs: %g %g, ours %g %g\n", x, y, two[i][k].x(), two[i][k].y());
                }
            }
        }
    }
    printf("100000 windows, %d into a panel, %d without one, %d to the pointer: %d corners, %d not a number, largest distance %g, %d differ\n\n", panels, none, pointers, corners, skipped, largest, differences);

    printTimesHeader();
    EffectWindow window{RectF(300, 200, 1200, 800), RectF(900, 1396, 60, 44)}, panel{RectF(0, 1396, 2560, 44), RectF(), true};
    theEffects.windows = {&window, &panel};
    const Animation animation{{0.4}};
    Before::MagicLampEffect before{{{&window, animation}}};
    After::MagicLampEffect after{{{&window, animation}}};
    const WindowQuadList quads = whole(window);
    const auto drawn = [&](auto &effect) {
        WindowPaintData data;
        WindowQuadList list = quads;
        effect.apply(&window, 0, data, list);
        keep(list);
    };
    printTimes("window bent", nanoseconds([&] { drawn(before); }), nanoseconds([&] { drawn(after); }));
    return differences != 0;
}
