// Goes through KWin's page for the edges of the screen and through ours, with the same made-up settings, effects, scripts and
// clicks, and compares everything that they show and write. Both are the whole page with KDE's libraries, see pages.sh.
// touchpage.cpp does the same with the page for fingers.
//
// The original page
// - writes outside its lists when the settings name an edge that there is not.
// - writes every list anew when anything on the page is saved. So it forgets such numbers, and if several things have the
//   same edge, all but one of them lose it.
// - takes everything in a list that isn't a number for the edge at the top, and forgets what an edge is for if it doesn't
//   know it.
// The first two are mended in the original, see pages.sh. judge() looks for the last.
#include "pages.h"
#include "edgepage.h"

#include <QtWidgets/QApplication>

namespace Original
{
QStringList use(const QString &file, const Script &script, bool words);
int judge(const QString &file);
struct Clock;
Clock *clock(const QString &file);
void load(Clock *clock);
}
namespace KWin
{
QStringList use(const QString &file, const Script &script, bool words);
int judge(const QString &file);
struct Clock;
Clock *clock(const QString &file);
void load(Clock *clock);
}

#ifndef TOUCH
#define TOUCH false
#endif
static const QStringList theEdges{"Top", "TopRight", "Right", "BottomRight", "Bottom", "BottomLeft", "Left", "TopLeft"};

static QString some(const QStringList &from) { return from[roll(from.size())]; }

static QString someEdges(bool strange)
{
    QStringList edges;
    for (int i = roll(4); i > 0; --i) {
        edges << QString::number(roll(10));
    }
    if (strange && roll(2)) {
        edges.insert(roll(edges.size() + 1), some({"42", "Future", "-3", "future edge"}));
    }
    return edges.join(',');
}

static QByteArray someFile(bool strange)
{
    QStringList lines;
    const auto group = [&](const QString &name) { lines << "" << '[' + name + ']' + (!strange && roll(12) == 0 ? "[$i]" : ""); };
    const auto maybe = [&](const QString &key, const QString &value) { if (roll(3) == 0) lines << key + (!strange && roll(12) == 0 ? "[$i]=" : "=") + value; };
    group("Plugins");
    for (const char *name : {"windowview", "overview", "one", "two", "three", "four", "five"}) {
        maybe(QString(name) + "Enabled", some({"true", "false"}));
    }
    group("Windows");
    maybe("FocusPolicy", some({"FocusUnderMouse", "FocusStrictlyUnderMouse", "ClickToFocus", ""}));
    maybe("ElectricBorders", QString::number(roll(4))), maybe("ElectricBorderDelay", QString::number(roll(1200))), maybe("ElectricBorderCooldown", QString::number(roll(1200)));
    maybe("ElectricBorderMaximize", some({"true", "false"})), maybe("ElectricBorderTiling", some({"true", "false"})), maybe("ElectricBorderCornerRatio", QString::number(roll(60) / 100.));
    lines << "later=1";
    group(TOUCH ? "TouchEdges" : "ElectricBorders");
    for (const QString &edge : theEdges) {
        maybe(edge, strange && roll(3) == 0 ? QString("Dance") : some({"None", "ShowDesktop", "LockScreen", "KRunner", "ActivityManager", "ApplicationLauncher", "krunner", "NONE", ""}));
    }
    const QString touch = TOUCH ? "Touch" : "";
    group("Effect-windowview");
    maybe(touch + "BorderActivateAll", someEdges(strange)), maybe(touch + "BorderActivate", someEdges(strange)), maybe(touch + "BorderActivateClass", someEdges(strange));
    lines << "later=2";
    group("Effect-overview");
    maybe(touch + "BorderActivate", someEdges(strange)), maybe((TOUCH ? "GridTouchBorderActivate" : "GridBorderActivate"), someEdges(strange));
    group("TabBox");
    maybe(touch + "BorderActivate", someEdges(strange)), maybe(touch + "BorderAlternativeActivate", someEdges(strange));
    for (const char *name : {"Effect-one", "Effect-two", "Effect-three", "Script-four", "Script-five"}) {
        group(name);
        maybe(touch + "BorderActivate", someEdges(strange));
    }
    group("EdgeBarrier");
    maybe("EdgeBarrier", QString::number(roll(200))), maybe("CornerBarrier", some({"true", "false"}));
    return (lines.join('\n') + '\n').toUtf8();
}

static Script someScript()
{
    Script script{{Deed::Load, 0, 0}};
    for (int i = 3 + roll(10); i > 0; --i) {
        script << Step{roll(3) ? Deed::Choose : Deed(roll(int(Deed::Count))), roll(1000), roll(1000)};
    }
    script << Step{Deed::Save, 0, 0};
    return script;
}

int main(int argc, char **argv)
{
    const Home home;
    const auto plugin = [&](const QString &path, const QString &name, const QString &type, bool edges, bool usual) {
        const QString file = home.folder.filePath("data/kwin/" + path);
        QDir().mkpath(QFileInfo(file).path());
        write(file, QStringLiteral(R"({"KPackageStructure": "%1", "KPlugin": {"Id": "%2", "Name": "The %2", "EnabledByDefault": %3}, "X-KWin-Border-Activate": %4})").arg(type, name, usual ? "true" : "false", edges ? "true" : "false").toUtf8());
    };
    plugin("builtin-effects/one.json", "one", "", true, true);
    plugin("builtin-effects/six.json", "six", "", false, true);
    plugin("effects/two/metadata.json", "two", "KWin/Effect", true, false);
    plugin("effects/three/metadata.json", "three", TOUCH ? "KWin/Script" : "KWin/Effect", true, true);
    plugin("scripts/four/metadata.json", "four", "KWin/Script", true, true);
    plugin("scripts/five/metadata.json", "five", "KWin/Script", true, false);
    plugin("scripts/seven/metadata.json", "seven", "KWin/Script", false, true);
    QApplication app(argc, argv);
    KLocalizedString::setLanguages({"de"});
    const QString path = home.config("kwinrc");

    const int rounds = argc > 1 ? atoi(argv[1]) : 400;
    long lines = 0, lost = 0, lostBefore = 0;
    for (int round = 0; round < rounds; ++round) {
        const QByteArray file = someFile(false);
        const Script script = someScript();
        write(path, file);
        const QStringList original = Original::use(path, script, true);
        const QByteArray written = read(path);
        write(path, file);
        const QStringList ours = KWin::use(path, script, true);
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
            printf("lost %d in\n%s\nnow\n%s\n", loses, strange.constData(), read(path).constData());
        }
        if (round == 0) {
            printf("%s\n", qPrintable(ours.mid(0, 24).join('\n')));
        }
    }
    printf("%d rounds: %ld lines. The original loses something %ld times, ours %ld times. %d differences\n", rounds, lines, lostBefore, lost, differences);
    printTimesHeader();
    write(path, someFile(false));
    const auto before = Original::clock(path);
    const auto after = KWin::clock(path);
    printTimes("load the page", nanoseconds([&] { Original::load(before); }), nanoseconds([&] { KWin::load(after); }));
    if (lostBefore == 0) {
        printf("The original loses nothing, so nothing is read here.\n");
    }
    return differences != 0 || lostBefore == 0;
}
