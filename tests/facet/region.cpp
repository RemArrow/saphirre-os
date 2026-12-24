// Runs KWin's original regions and ours on the same random input. Every result has to be the same, to the last
// rectangle. Then it times both. tests/facet/compare.sh builds it, with the original code from this repository's history.
#include <QtCore>
#include <QtGui>

#define KWin Original
#include "original/core/region.h"
#undef KWin
#include "core/region.h"

#include "compare.h"

struct Old
{
    using R = Original::Rect;
    using RF = Original::RectF;
    using Region = Original::Region;
    using RegionF = Original::RegionF;
};
struct New
{
    using R = KWin::Rect;
    using RF = KWin::RectF;
    using Region = KWin::Region;
    using RegionF = KWin::RegionF;
};

using Numbers = std::array<double, 4>;
struct Input
{
    QList<Numbers> rects;
    bool sorted; // already bands, perhaps with rectangles that touch
};

template<typename R, typename P>
static QList<R> rects(const Input &input)
{
    QList<R> list;
    for (const Numbers &n : input.rects) {
        list.append(R(P(n[0], n[1]), P(n[2], n[3])));
    }
    return list;
}
template<typename Side>
static auto region(const Input &input)
{
    const auto list = rects<typename Side::R, QPoint>(input);
    return input.sorted ? Side::Region::fromSortedRects(list) : Side::Region::fromUnsortedRects(list);
}
template<typename Side>
static auto regionF(const Input &input)
{
    const auto list = rects<typename Side::RF, QPointF>(input);
    return input.sorted ? Side::RegionF::fromSortedRects(list) : Side::RegionF::fromUnsortedRects(list);
}

static Input makeInput(int most, int size, bool decimals)
{
    Input input;
    input.sorted = roll(4) == 0;
    const double unit = decimals ? 0.3 : 1;
    if (input.sorted) {
        int y = roll(4);
        for (int band = roll(5); band > 0; --band) {
            const int bottom = y + 1 + roll(5);
            int x = roll(4);
            for (int i = 1 + roll(4); i > 0; --i) {
                const int right = x + 1 + roll(6);
                input.rects.append({x * unit, y * unit, right * unit, bottom * unit});
                x = right + roll(3);
            }
            y = bottom + roll(3);
        }
    } else {
        for (int i = roll(most + 1); i > 0; --i) {
            const int x = roll(size) - size / 3, y = roll(size) - size / 3;
            input.rects.append({x * unit, y * unit, (x + 1 + roll(size / 2)) * unit, (y + 1 + roll(size / 2)) * unit});
        }
    }
    return input;
}

template<typename A, typename B>
static void same(const char *what, const A &a, const B &b, const Input &left, const Input &right)
{
    const auto numbers = [](const auto &region) {
        QList<Numbers> list;
        const auto bounds = region.boundingRect();
        list.append({double(bounds.left()), double(bounds.top()), double(bounds.right()), double(bounds.bottom())});
        for (const auto &r : region.rects()) {
            list.append({double(r.left()), double(r.top()), double(r.right()), double(r.bottom())});
        }
        return list;
    };
    if (numbers(a) != numbers(b) && ++differences <= 5) {
        qWarning() << what << "differs\n original" << a << "\n ours    " << b << "\n of" << left.rects << left.sorted << "\n and" << right.rects << right.sorted;
    }
}
static void same(const char *what, bool a, bool b, const Input &left, const Input &right)
{
    if (a != b && ++differences <= 5) {
        qWarning() << what << "differs, original" << a << "ours" << b << "of" << left.rects << left.sorted << "and" << right.rects << right.sorted;
    }
}

#define SAME(expression) same(#expression, [&] { using Side = Old; return expression; }(), [&] { using Side = New; return expression; }(), a, b)

static void compare(int rounds)
{
    const double scales[] = {1, 0.5, 1.25, 1.5, 2, 1.7};
    for (int i = 0; i < rounds; ++i) {
        const bool large = i % 50 == 0;
        const bool decimals = i % 2;
        const Input a = makeInput(large ? 60 : 6, large ? 200 : 16, decimals);
        const Input b = makeInput(large ? 60 : 6, large ? 200 : 16, decimals);
        const int x = roll(20) - 5, y = roll(20) - 5;
        const QMargins margins(roll(6) - 1, roll(6) - 1, roll(6) - 1, roll(6) - 1);
        const double sx = scales[roll(6)], sy = roll(3) ? sx : scales[roll(6)];

        if (decimals) {
#define LEFT regionF<Side>(a)
#define RIGHT regionF<Side>(b)
            SAME(LEFT);
            SAME(LEFT | RIGHT);
            SAME(LEFT - RIGHT);
            SAME(LEFT ^ RIGHT);
            SAME(LEFT & RIGHT);
            SAME(LEFT.intersects(RIGHT));
            SAME(LEFT == RIGHT);
            SAME(LEFT.contains(QPointF(x * 0.3, y * 0.3)));
            SAME(LEFT.contains(typename Side::RF(x * 0.3, y * 0.3, margins.left() + 1, margins.top() + 1)));
            SAME(LEFT.intersects(typename Side::RF(x * 0.3, y * 0.3, margins.left() + 1, margins.top() + 1)));
            SAME(LEFT.grownBy(QMarginsF(margins) * 0.7));
            SAME(LEFT.translated(x * 0.7, y * 0.7));
            SAME(LEFT.scaled(sx, sy));
            SAME(LEFT.rounded());
            SAME(LEFT.roundedIn());
            SAME(LEFT.roundedOut());
            // What comes out goes in again.
            SAME((LEFT.rounded() | RIGHT.roundedIn()) - RIGHT.scaled(sx).roundedOut());
#undef LEFT
#undef RIGHT
        } else {
#define LEFT region<Side>(a)
#define RIGHT region<Side>(b)
            SAME(LEFT);
            SAME(LEFT | RIGHT);
            SAME(LEFT - RIGHT);
            SAME(LEFT ^ RIGHT);
            SAME(LEFT & RIGHT);
            SAME(LEFT.intersects(RIGHT));
            SAME(LEFT == RIGHT);
            SAME(LEFT.contains(QPoint(x, y)));
            SAME(LEFT.contains(typename Side::R(x, y, margins.left() + 1, margins.top() + 1)));
            SAME(LEFT.intersects(typename Side::R(x, y, margins.left() + 1, margins.top() + 1)));
            SAME(LEFT.grownBy(margins));
            SAME(LEFT.translated(x, y));
            SAME(LEFT.scaled(sx, sy));
            SAME(LEFT.scaledAndRoundedOut(sx, sy));
            SAME(typename Side::RegionF(LEFT));
            SAME(typename Side::Region(QRegion(LEFT)));
            SAME(((LEFT | RIGHT).translated(x, y) - LEFT).grownBy(margins) & RIGHT);
#undef LEFT
#undef RIGHT
        }
    }
    const Input a{}, b{};
    SAME(Side::Region::infinite());
    SAME(Side::Region::infinite() & typename Side::R(1, 2, 3, 4));
    SAME(Side::Region::infinite() - typename Side::R(1, 2, 3, 4));
    SAME(Side::Region::infinite().translated(5, 5));
    SAME(Side::Region::infinite().scaled(1.5));
    SAME(Side::Region::infinite().scaledAndRoundedOut(1.5));
    SAME(typename Side::RegionF(Side::Region::infinite()));
    SAME(Side::RegionF::infinite().scaled(1.5));
    SAME(Side::Region().grownBy(QMargins(1, 1, 1, 1)));
}

// Windows on a screen: n of them, in the pattern that desktops tend to have.
template<typename Side>
static typename Side::Region windows(int n, int shift)
{
    typename Side::Region all;
    for (int i = 0; i < n; ++i) {
        all |= typename Side::R((i * 137 + shift) % 1700, (i * 89 + shift) % 900, 200 + i % 7 * 10, 100 + i % 5 * 10);
    }
    return all;
}

#define TIME(name, expression) \
    { \
        const auto measure = [&]<typename Side>() { \
            const auto a = windows<Side>(n, 0); \
            const auto b = windows<Side>(n, 60); \
            keep(a); \
            keep(b); \
            return nanoseconds([&] { keep(expression); }); \
        }; \
        const double before = measure.template operator()<Old>(); \
        const double after = measure.template operator()<New>(); \
        printTimes(qPrintable(QString("%1 windows, %2").arg(n).arg(name)), before, after); \
    }

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 200000;
    compare(rounds);
    printf("%d rounds, %d differences\n", rounds, differences);
    printTimesHeader();
    for (int n : {1, 3, 20, 200}) {
        TIME("unite", a | b);
        TIME("subtract", a - b);
        TIME("intersect", a & b);
        TIME("xor", a ^ b);
        TIME("translate", a.translated(3, 3));
        TIME("scale out", a.scaledAndRoundedOut(1.25));
        TIME("grow", a.grownBy(QMargins(4, 4, 4, 4)));
        TIME("contains", a.contains(QPoint(900, 500)));
    }
    return differences != 0;
}
