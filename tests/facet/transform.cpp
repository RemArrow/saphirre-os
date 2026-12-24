// Turns displays with KWin's original code and with ours. Both are cut out of output.cpp. See tests/facet/compare.sh.
#include <QtCore>
#include <QtGui>

#include "compare.h"

#define KWin Original
#include "original/core/region.h"
#undef KWin
#include "core/regionbridge.h"
#include "facet/transform.h"

namespace Original
{
#include "OutputTransform.h"
#include "OutputTransform-old.inc"
}
namespace KWin
{
#include "OutputTransform-new.inc"
}

template<typename A, typename B>
static bool same(const A &a, const B &b)
{
    return a.left() == b.left() && a.top() == b.top() && a.right() == b.right() && a.bottom() == b.bottom();
}

int main()
{
    int checks = 0;
    const auto check = [&](bool good) {
        ++checks;
        differences += !good;
    };
    for (int i = 0; i < 8; ++i) {
        const Original::OutputTransform a{Original::OutputTransform::Kind(i)};
        const KWin::OutputTransform b{KWin::OutputTransform::Kind(i)};
        check(int(a.inverted().kind()) == int(b.inverted().kind()));
        check(a.toMatrix() == b.toMatrix());
        for (int j = 0; j < 8; ++j) {
            check(int(a.combine(Original::OutputTransform::Kind(j)).kind()) == int(b.combine(KWin::OutputTransform::Kind(j)).kind()));
        }
        for (int round = 0; round < 5000; ++round) {
            const QSize size(1 + roll(4000), 1 + roll(4000));
            const QSizeF sizeF = size.toSizeF() / 1.7;
            const QPoint p(roll(5000) - 500, roll(5000) - 500), q = p + QPoint(roll(300), roll(300));
            check(a.map(size) == b.map(size) && a.map(sizeF) == b.map(sizeF));
            check(a.map(p, size) == b.map(p, size));
            const QPointF x = a.map(p / 1.3, sizeF), y = b.map(p / 1.3, sizeF);
            check(x.x() == y.x() && x.y() == y.y());
            check(same(a.map(Original::Rect(p, q), size), b.map(KWin::Rect(p, q), size)));
            check(same(a.map(Original::RectF(p / 1.3, q / 1.3), sizeF), b.map(KWin::RectF(p / 1.3, q / 1.3), sizeF)));
            Original::Region before;
            KWin::Region after;
            for (int n = roll(6); n > 0; --n) {
                const QPoint corner(roll(50), roll(50)), other = corner + QPoint(1 + roll(30), 1 + roll(30));
                before |= Original::Rect(corner, other);
                after |= KWin::Rect(corner, other);
            }
            const Original::Region turnedBefore = a.map(before, size);
            const KWin::Region turnedAfter = b.map(after, size);
            check(std::ranges::equal(turnedBefore.rects(), turnedAfter.rects(), [](const auto &a, const auto &b) { return same(a, b); }));
            check(same(turnedBefore.boundingRect(), turnedAfter.boundingRect()));
        }
    }
    printf("%d checks, %d differences\n", checks, differences);
    return differences != 0;
}
