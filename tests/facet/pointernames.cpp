// Asks KWin's original table of names for mouse pointers and ours the same. Both are cut out of cursor.cpp. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/cursornames.h"
#include "kwin_export.h"

#include <array>

namespace Original
{
namespace KWin
{
#include "pointernames-types.inc"
#include "pointernames-old.inc"
}
}
namespace KWin
{
#include "pointernames-types.inc"
#include "pointernames-new.inc"
}

int main()
{
    int names = 0;
    size_t longest = 0;
    QSet<QByteArray> known{"", "nothing", "Default", "default ", "\xff\xfe"};
    for (int shape = -300; shape < 1000; ++shape) {
        const auto before = Original::KWin::CursorShape(Qt::CursorShape(shape)).name(), after = KWin::CursorShape(Qt::CursorShape(shape)).name();
        differences += before != after || before.isNull() != after.isNull();
        known.insert(before);
    }
    // Every name leads to others, which are asked for as well.
    QList<QByteArray> open(known.begin(), known.end());
    for (const QByteArray &also : {"dnd-ask", "all-resize", "copy", "ns-resize", "wait"}) {
        open.append(also);
    }
    while (!open.isEmpty()) {
        const QByteArray name = open.takeLast();
        ++names;
        const auto before = Original::KWin::CursorShape::alternatives(name), after = KWin::CursorShape::alternatives(name);
        longest = std::max<size_t>(longest, before.size());
        if (before != after) {
            ++differences;
            printf("differ: %s\n", name.constData());
        }
        for (const QByteArray &other : before) {
            if (!known.contains(other)) {
                known.insert(other);
                open.append(other);
            }
        }
    }
    printf("1300 shapes and %d names (up to %d others), %d differ\n", names, int(longest), differences);

    printTimesHeader();
    printTimes("name", nanoseconds([] {
        keep(Original::KWin::CursorShape(Qt::PointingHandCursor).name());
    }), nanoseconds([] {
        keep(KWin::CursorShape(Qt::PointingHandCursor).name());
    }));
    printTimes("other names", nanoseconds([] {
        keep(Original::KWin::CursorShape::alternatives("ns-resize"));
    }), nanoseconds([] {
        keep(KWin::CursorShape::alternatives("ns-resize"));
    }));
    return differences != 0;
}
