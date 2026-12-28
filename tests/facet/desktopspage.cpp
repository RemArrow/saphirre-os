// Gives KWin's model of virtual desktops in System Settings and ours the same clicks, answers and changes by others, and
// compares what they tell, what they show and what they call. Both are the whole file, with a D-Bus that is made up (see
// desktopspage-world.h). What it asks for one after the other is right if both get to the same end, which judge() looks at.
//
// Mended in the original, see desktopspage.sh: it uses the place of a desktop that it doesn't know (-1) in its lists, and the
// first argument of an answer that has none. It also falls over if somebody has removed desktops on the page and not saved
// that, and then another program creates one behind the end of what is left. So that never happens here; ours takes note of
// it, see the test in desktops.rs. Which name is told first was up to a QHash; now they go by the ids of the desktops, on
// both sides.
#include <QtCore>

#include "compare.h"
#include "desktopspage.h"

namespace Original
{
QStringList use(uint a, uint b, const Script &script);
int judge(const Script &script);
void quick(int count);
}
namespace KWin
{
QStringList use(uint a, uint b, const Script &script);
int judge(const Script &script);
void quick(int count);
}

int uuids = 0;
QUuid QUuid::createUuid() { return QUuid(QStringLiteral("00000000-0000-4000-8000-%1").arg(++uuids, 12, 16, QLatin1Char('0'))); }

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const QStringList texts{"", "Mail", "Desktop 1", "Desktop 2", "Desktop 3", "Рабочий", "Work"};
    const int rounds = argc > 1 ? atoi(argv[1]) : 30000;
    long lines = 0, calls = 0, wrong = 0, wrongBefore = 0;
    for (int round = 0; round < rounds; ++round) {
        Script script{{Deed::Back, 1, 1, {}}};
        for (int i = roll(40); i > 0; --i) {
            const Deed deed = roll(4) == 0 ? Deed::Serve : Deed(roll(int(Deed::Count)));
            script << Step{deed, uint(dice()), uint(dice()), texts[roll(texts.size())]};
        }
        if (roll(10) == 0) {
            script.removeFirst(); // an answer that comes late
        }
        const uint a = dice(), b = dice();
        uuids = 0;
        const QStringList original = Original::use(a, b, script);
        uuids = 0;
        const QStringList ours = KWin::use(a, b, script);
        lines += ours.size();
        calls += std::ranges::count_if(ours, [](const QString &line) { return line.startsWith("  waits"); });
        if (original != ours && ++differences <= 4) {
            int line = 0;
            while (original.value(line) == ours.value(line)) {
                ++line;
            }
            int step = line;
            while (step > 0 && !original.value(step).startsWith('#')) {
                --step;
            }
            printf("round %d after %s\n  original: %s\n  ours:     %s\n", round, qPrintable(original.value(step)), qPrintable(original.value(line)), qPrintable(ours.value(line)));
        }
        wrongBefore += Original::judge(script);
        const int now = KWin::judge(script);
        wrong += now;
    }
    printf("%d rounds: %ld lines, %ld calls that wait. At the end something isn't as it was wanted: original %ld times, ours %ld times. %d differences\n", rounds, lines, calls, wrongBefore, wrong, differences);
    printTimesHeader();
    printTimes("20 desktops come and go", nanoseconds([] { Original::quick(20); }), nanoseconds([] { KWin::quick(20); }));
    return differences != 0 || wrong != wrongBefore;
}
