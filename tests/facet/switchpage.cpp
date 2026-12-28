// Gives KWin's page for the window switcher and ours the same made-up settings and clicks, and compares what they show and
// write. Both are the two forms with their settings and KDE's libraries, see pages.sh. What is around them in main.cpp is
// the same as before.
#include "pages.h"
#include "switchpage.h"

#include <QtWidgets/QApplication>

namespace Original
{
QStringList use(const QString &file, const Script &script);
void quick(const QString &file, int count);
}
namespace KWin
{
QStringList use(const QString &file, const Script &script);
void quick(const QString &file, int count);
}

static QByteArray someFile()
{
    QByteArray text = "[Else]\nmine=1\n";
    for (const char *group : {"TabBox", "TabBoxAlternative"}) {
        text += QByteArray("\n[") + group + "]\nBorderActivate=3,strange\n";
        for (const char *key : {"DesktopMode", "ActivitiesMode", "ApplicationsMode", "OrderMinimizedMode", "MinimizedMode", "ShowDesktopMode", "MultiScreenMode", "SwitchingMode", "ShowScreenMode"}) {
            if (roll(2)) {
                text += QByteArray(key) + (roll(10) ? "=" : "[$i]=") + (roll(8) ? QByteArray::number(roll(3)) : std::array{QByteArray("-1"), QByteArray("7"), QByteArray("strange"), QByteArray("99999999999")}[roll(4)]) + '\n';
            }
        }
        if (roll(2)) {
            text += QByteArray("LayoutName=") + std::array{"compact", "gone", "", "big_icons"}[roll(4)] + '\n';
        }
        if (roll(2)) {
            text += QByteArray("ShowTabBox=") + (roll(2) ? "true" : "false") + '\n';
        }
        if (roll(2)) {
            text += QByteArray("HighlightWindows=") + (roll(2) ? "true" : "false") + '\n';
        }
    }
    return text;
}

int main(int argc, char **argv)
{
    const Home home;
    QApplication app(argc, argv);
    const QString path = home.config("kwinrc");
    const int rounds = argc > 1 ? atoi(argv[1]) : 1000;
    long lines = 0;
    for (int round = 0; round < rounds; ++round) {
        const QByteArray file = someFile();
        Script script{{Deed::Load, 0, 0, 0}};
        for (int i = roll(25); i > 0; --i) {
            script << Step{roll(3) ? Deed(roll(3)) : Deed(roll(int(Deed::Count))), roll(2), roll(1000), roll(1000)};
        }
        script << Step{Deed::Save, 0, 0, 0};
        write(path, file);
        const QStringList original = Original::use(path, script);
        write(path, file);
        const QStringList ours = KWin::use(path, script);
        lines += ours.size();
        if (!same(original, ours) && differences == 1) {
            printf("in round %d\n%s\n", round, file.constData());
        }
        if (const QByteArray now = read(path); now.count("BorderActivate=3,strange") != 2 || !now.contains("mine=1")) {
            ++differences;
            printf("round %d lost what isn't on the page\n", round);
        }
        if (round == 0) {
            printf("%s\n", qPrintable(ours.mid(0, 4).join('\n')));
        }
    }
    printf("%d rounds: %ld lines. %d differences\n", rounds, lines, differences);
    printTimesHeader();
    printTimes("fill both forms", nanoseconds([&] { Original::quick(path, 20); }) / 20, nanoseconds([&] { KWin::quick(path, 20); }) / 20);
    return differences != 0;
}
