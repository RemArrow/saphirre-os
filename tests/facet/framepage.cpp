// Goes through KWin's page for the frames of windows and through ours, with the same made-up settings, themes and clicks, and
// compares everything that they show and write. Both are the whole page with KDE's libraries, see pages.sh.
//
// The original page
// - forgets letters in the lists of buttons that it doesn't know, and changes a width that it doesn't know to "Normal", when
//   anything on the page is saved. Ours keeps them until somebody changes the buttons or the width; letters stay even then.
// - reads and writes outside the list if a button is moved from or to where none is. Its own page never asks for that.
// judge() looks for the first. Both show the buttons of before when nothing is left in the settings and somebody resets the
// page.
#include "pages.h"
#include "framepage.h"

#include <QtWidgets/QApplication>

namespace Original
{
QStringList use(const QString &file, const Script &script, bool words);
int judge(const QString &file);
void drag(int times);
}
namespace KWin
{
QStringList use(const QString &file, const Script &script, bool words);
int judge(const QString &file);
void drag(int times);
}

static QString some(const QStringList &from) { return from[roll(from.size())]; }
static const QStringList theWidths{"None", "NoSides", "Tiny", "Normal", "Large", "VeryLarge", "Huge", "VeryHuge", "Oversized"};

static QString someButtons(bool strange)
{
    const QString letters = strange ? "MNSIAXHFBE_LQ m?Ж" : "MNSIAXHFBE_";
    QString text;
    for (int i = roll(8); i > 0; --i) {
        text += letters[roll(letters.size())];
    }
    return text.trimmed();
}

static QByteArray someFile(bool strange)
{
    QStringList lines{"[Else]", "mine=1", "", "[org.kde.kdecoration2]"};
    const auto maybe = [&](const char *key, const QString &value) { if (roll(3)) lines << key + ('=' + value); };
    maybe("library", some({"org.kde.breeze", "org.kde.kwin.aurorae", "org.kde.kwin.aurorae.v2", "gone", ""}));
    maybe("theme", some({"Breeze", "__aurorae__svg__One", "__aurorae__svg__Two", "gone", ""}));
    maybe("BorderSize", strange && roll(2) ? some({"Weird", "normal", "", "Immense"}) : some(theWidths));
    maybe("BorderSizeAuto", some({"true", "false", "false"}));
    maybe("ButtonsOnLeft", someButtons(strange)), maybe("ButtonsOnRight", someButtons(strange));
    maybe("ShowToolTips", some({"true", "false"})), maybe("CloseOnDoubleClickOnMenu", some({"true", "false"}));
    maybe("later", "7");
    return (lines.join('\n') + '\n').toUtf8();
}

static Script someScript()
{
    Script script{{Deed::Load, 0, 0, 0}};
    for (int i = 5 + roll(20); i > 0; --i) {
        script << Step{Deed(roll(4) ? int(Deed::Theme) + roll(int(Deed::Clear) - int(Deed::Theme)) : roll(int(Deed::Count))), roll(2), roll(1000), roll(1000)};
    }
    script << Step{Deed::Save, 0, 0, 0};
    return script;
}

int main(int argc, char **argv)
{
    const Home home;
    for (const char *name : {"One", "Two"}) {
        const QString folder = QStringLiteral("data/aurorae/themes/%1").arg(name);
        QDir(home.folder.path()).mkpath(folder);
        write(home.folder.filePath(folder + "/metadata.desktop"), QStringLiteral("[Desktop Entry]\nName=Number %1\nX-KDE-PluginInfo-Name=%1\n").arg(name).toUtf8());
        write(home.folder.filePath(folder + "/decoration.svg"), "<svg/>");
        write(home.folder.filePath(folder + "/%1rc").arg(name), QByteArray("[General]\nBorderSize=") + (name[0] == 'O' ? "4" : "0") + "\n");
    }
    QApplication app(argc, argv);
    KLocalizedString::setLanguages({"de"});
    const QString path = home.config("kwinrc");

    const int rounds = argc > 1 ? atoi(argv[1]) : 500;
    long lines = 0, lost = 0, lostBefore = 0;
    for (int round = 0; round < rounds; ++round) {
        const QByteArray file = someFile(false);
        const Script script = someScript();
        write(path, file);
        const QStringList original = Original::use(path, script, round % 50 == 0);
        const QByteArray written = read(path);
        write(path, file);
        const QStringList ours = KWin::use(path, script, round % 50 == 0);
        lines += ours.size();
        if (!same(original, ours) && differences == 1) {
            printf("in round %d\n%s\n", round, file.constData());
        }
        differences += original == ours && written != read(path);

        const QByteArray strange = someFile(true);
        write(path, strange);
        lostBefore += Original::judge(path);
        write(path, strange);
        if (const int loses = KWin::judge(path); loses && (lost += loses, differences++ < 3)) {
            printf("lost %d in\n%s\n", loses, strange.constData());
        }
        if (round == 0) {
            printf("%s\n", qPrintable(ours.mid(0, 24).join('\n')));
        }
    }
    printf("%d rounds: %ld lines. The original loses something %ld times, ours %ld times. %d differences\n", rounds, lines, lostBefore, lost, differences);
    printTimesHeader();
    printTimes("move a button", nanoseconds([] { Original::drag(100); }) / 100, nanoseconds([] { KWin::drag(100); }) / 100);
    if (lostBefore == 0) {
        printf("The original loses nothing, so nothing is read here.\n");
    }
    return differences != 0 || lostBefore == 0;
}
