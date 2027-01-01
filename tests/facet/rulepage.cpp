// Goes through KWin's page for window rules and through ours, with the same made-up files, windows and clicks, and compares
// everything that they show and write. Both are the whole page with KDE's libraries, see pages.sh.
//
// What the page says about a rule is now what the window manager makes of it. The original page
// - shows "Force" for a strength that a property can't have, and which the window manager ignores.
// - shows and writes the first thing in a list if it doesn't know the one in the file, for example a colour scheme that is
//   gone, as soon as somebody changes how strongly the rule wants it.
// - shows a rule for kinds of windows that it doesn't offer, like notifications, as one for all windows, and forgets such
//   kinds when somebody picks others.
// - loses entries that it doesn't know when rules are copied, exported and imported, and all but one of several rules with
//   the same description, or with none. With the entries, it loses groups inside of a rule's own.
// - takes every group in the file for a rule, and removes those that it doesn't take for one. Ours leaves what has nothing in
//   it that only rules have.
// judge() looks for these, and strictly comparing leaves them out.
//
// The original below has these mistakes mended: it goes by the address of a rule's settings to see whether they are new, so
// that the page can show a rule that was deleted, or one as it was before an import, and reads a pointer that was never set;
// and exporting the rule after the last one is a crash.
#include "pages.h"
#include "rulepage.h"

#include <QtWidgets/QApplication>

namespace Original
{
QStringList use(const QString &folder, const Script &script, bool words);
QPair<int, QStringList> judge(const QString &folder);
QStringList found(const QString &folder, const QList<QVariantMap> &windows);
struct Clock;
Clock *clock(const QString &folder);
void open(Clock *clock, int rule);
void find(Clock *clock, const QVariantMap &window);
void warn(Clock *clock);
}
namespace KWin
{
QStringList use(const QString &folder, const Script &script, bool words);
QPair<int, QStringList> judge(const QString &folder);
QStringList found(const QString &folder, const QList<QVariantMap> &windows);
struct Clock;
Clock *clock(const QString &folder);
void open(Clock *clock, int rule);
void find(Clock *clock, const QVariantMap &window);
void warn(Clock *clock);
}

static QString some(const QStringList &from) { return from[roll(from.size())]; }
static const uint offeredKinds = 0b1'0000'0011'1011'1111;

// One rule in a file. If it isn't strange, there is nothing in it that the page has no words for.
static QString someEntries(bool strange, const QString &name)
{
    static int number = 0;
    QStringList lines;
    const auto entry = [&](const QString &key, const QString &value) { lines << key + '=' + value; };
    const auto maybe = [&](const QString &key, const QString &value) { if (roll(3)) entry(key, value); };
    if (!name.isNull()) {
        entry("Description", name);
    }
    maybe("Enabled", some({"true", "false", "0", "what"}));
    for (const char *key : {"wmclass", "windowrole", "title", "clientmachine", "tag"}) {
        maybe(QString(key), some(theTexts)), maybe(QString(key) + "match", QString::number(roll(7) - 1));
    }
    maybe("wmclasscomplete", some({"true", "false"})), maybe("hastransientparent", some({"true", "false"})), maybe("hastransientparentmatch", QString::number(roll(4) - 1));
    if (roll(3) == 0) {
        uint kinds = dice() & dice() & offeredKinds;
        kinds = kinds ? kinds : 1;
        entry("types", QString::number(strange ? roll(3) ? kinds | dice() & 0x7ffff : roll(2) << 13 : roll(4) ? kinds : 0xffffffff));
    }
    if (strange) {
        entry("later", QString::number(++number));
    }
    if (roll(20) == 0) {
        entry("noborder", some({"true", "false"})), entry("noborderrule", QString::number(roll(7)));
    }
    if (roll(20) == 0) {
        entry("description", some(theTexts));
    }
    const int busy = 1 + roll(8);
    for (int i = 0; i < theSubjects.size(); ++i) {
        const QString key = theSubjects[i];
        if (roll(busy)) {
            continue;
        }
        const bool wanted = roll(4);
        if (wanted) {
            entry(key + "rule", QString::number(i >= 14 ? roll(11) - 2 : strange && roll(3) == 0 ? roll(300) - 5 : (int[]){1, 2, 6}[roll(3)]));
        }
        if (key == "placement") {
            entry(key, QString::number(strange || !wanted ? roll(14) - 2 : (int[]){0, 1, 3, 4, 5, 6, 7, 8, 9}[roll(9)]));
        } else if (key == "decocolor") {
            entry(key, some(strange || !wanted ? QStringList{"Gone", "", "Dark"} : QStringList{"Dark", "Light"}));
        } else if (key == "layer") {
            entry(key, some(QStringList{"desktop", "below", "normal", "above", "notification", "Fullscreen", "popup", "critical-notification", "osd", "overlay", "3", "0"} + (strange || !wanted ? QStringList{"77", "-1"} : QStringList{})));
        } else if (key == "decorationpolicy") {
            entry(key, some(QStringList{"none", "client-preference", "server", "shadow", "2"} + (strange || !wanted ? QStringList{"9"} : QStringList{})));
        } else if (key == "position" || key.endsWith("size")) {
            entry(key, some({"10,20", "-5,7", "0,0", "800,600", "-1,-1", "12", "a,b", "2147483647,2147483647", "99999999999,1"}));
        } else if (key == "desktops" || key == "activity") {
            entry(key, some({"", "one", "one,two", "00000000-0000-0000-0000-000000000000", "a\\,b,c"}));
        } else if (key == "shortcut" || key == "desktopfile") {
            entry(key, some(theTexts));
        } else if (key.startsWith("opacity") || key.endsWith("level") || key == "screen") {
            entry(key, QString::number(roll(130) - 10 + (key.endsWith("level") ? -roll(100) : 0)));
        } else {
            entry(key, some({"true", "false", "1", "no"}));
        }
    }
    // Without any of these it's no rule, see judge().
    if (std::ranges::none_of(lines, [](const QString &line) { return line.startsWith("Description=") || line.section('=', 0, 0).endsWith("match") || line.section('=', 0, 0).endsWith("rule"); })) {
        entry("titlematch", "0");
    }
    return lines.join('\n') + "\n\n";
}

static QByteArray someFile(bool strange)
{
    QStringList order, all;
    QString text;
    const int count = roll(5);
    for (int i = 0; i < count; ++i) {
        const QString group = roll(3) ? QStringLiteral("0a%1").arg(i) : QString::number(i);
        text += '[' + group + "]\n" + someEntries(strange, roll(6) ? strange ? some(theTexts) : some(theTexts) + QString::number(i) : QString());
        if (roll(5)) {
            order.insert(roll(order.size() + 1), group);
        }
        all << group;
        // Newer versions could have something for a rule that doesn't fit into one entry.
        if (strange && roll(3) == 0) {
            text += '[' + group + "][Extension]\nlater=" + QString::number(10000 + i) + "\n\n[" + group + "][Extension][More]\nlater=" + QString::number(20000 + i) + "\n\n";
        }
    }
    // Or something that isn't about a rule
    if (strange && roll(2)) {
        text += "[Feature]\nFuture=hello\nEnabled=true\n\n";
    }
    if (roll(8) == 0) {
        order << "gone";
    }
    QString head = "[$Version]\nupdate_info=something\n\n[General]\nmine=1\n" + (order.isEmpty() ? QString() : "Order=" + order.join(',') + '\n');
    if (!strange && roll(12) == 0) {
        head += "count=3\nrules=" + order.mid(0, 2).join(',') + '\n';
    }
    if (strange && !all.isEmpty() && roll(4) == 0) {
        head += "count=" + QString::number(all.size()) + "\nrules=" + all.join(',') + '\n';
    }
    return (head + '\n' + text).toUtf8();
}

// What a program could hand out: each rule under its name
static QString someImport()
{
    QString text = roll(5) ? QString() : "[General]\ncount=1\n\n";
    QSet<QString> names;
    for (int i = roll(4); i >= 0; --i) {
        const QString name = roll(4) ? some(theTexts) + QString::number(roll(5)) : roll(2) ? QStringLiteral("Copy of mail1") : QString("");
        if (!names.contains(name)) {
            names << name;
            text += "[rule " + QString::number(i) + "]\n" + (roll(6) ? QString() : "deleteRule=true\n") + someEntries(false, name);
        }
    }
    return text;
}

static QVariantMap someWindow()
{
    QVariantMap window{
        {"x", roll(3000) - 500}, {"y", roll(3000) - 500}, {"width", roll(3000)}, {"height", roll(2000)}, {"type", (int[]){-1, 0, 0, 1, 2, 3, 4, 5, 7, 8, 9, 16}[roll(12)]},
        {"resourceClass", some(theTexts)}, {"resourceName", some(theTexts)}, {"caption", some(theTexts)}, {"role", some(theTexts)}, {"clientMachine", some(theTexts)},
        {"localhost", roll(2) == 0}, {"tag", some(theTexts)}, {"desktops", QStringList{"one", "two"}.mid(0, roll(3))}, {"activities", QStringList{"work"}.mid(0, roll(2))},
        {"maximizeHorizontal", roll(3)}, {"maximizeVertical", roll(3)}, {"minimized", roll(2) == 0}, {"fullscreen", roll(2) == 0}, {"keepAbove", roll(2) == 0}, {"keepBelow", roll(2) == 0},
        {"decorationPolicy", roll(4)}, {"skipTaskbar", roll(2) == 0}, {"skipPager", roll(2) == 0}, {"skipSwitcher", roll(2) == 0}, {"desktopFile", some(theTexts)}, {"layer", roll(10)},
        {"excludeFromCapture", roll(2) == 0}, {"hasTransientParent", roll(2) == 0}, {"uuid", "x"}, {"pid", 5}};
    if (roll(2)) {
        window["resourceName"] = window["resourceClass"];
    }
    while (roll(3) == 0) {
        window.remove(window.keys()[roll(window.size())]);
    }
    return window;
}

static Script someScript()
{
    Script script{{Deed::Load, 0, 0, 0, {}, {}}};
    for (int i = 10 + roll(20); i > 0; --i) {
        // Mostly the editor
        const Deed deed = roll(2) ? Deed(int(Deed::Accept) + roll(4)) : Deed(roll(int(Deed::Count)));
        script << Step{deed, uint(dice()), uint(dice()), uint(dice()), deed == Deed::Import ? someImport() : some(theTexts), deed == Deed::Point || deed == Deed::Configure ? someWindow() : QVariantMap()};
    }
    script << Step{Deed::Save, 0, 0, 0, {}, {}};
    return script;
}

int main(int argc, char **argv)
{
    const Home home;
    QDir(home.folder.path()).mkpath("data/color-schemes");
    for (const char *name : {"Dark", "Light"}) {
        write(home.folder.filePath(QStringLiteral("data/color-schemes/%1.colors").arg(name)), QStringLiteral("[General]\nName=%1 colours\n").arg(name).toUtf8());
    }
    QApplication app(argc, argv);
    KLocalizedString::setLanguages({"de"});
    const QString folder = home.folder.filePath("config"), path = folder + "/kwinrulesrc";
    const auto clean = [&](const QByteArray &file) {
        for (const QString &old : QDir(folder).entryList(QDir::Files)) {
            QFile::remove(folder + '/' + old);
        }
        write(path, file), uuids = 0;
    };

    const int rounds = argc > 1 ? atoi(argv[1]) : 500;
    long lines = 0, found = 0, wrong = 0, wrongBefore = 0, lost = 0, lostBefore = 0;
    for (int round = 0; round < rounds; ++round) {
        const QByteArray file = someFile(false);
        const Script script = someScript();
        clean(file);
        const QStringList original = Original::use(folder, script, round % 50 == 0);
        const QByteArray written = read(path);
        clean(file);
        const QStringList ours = KWin::use(folder, script, round % 50 == 0);
        lines += ours.size();
        if (!same(original, ours) && differences == 1) {
            printf("in round %d\n%s\n", round, file.constData());
        }
        differences += written != read(path) && original == ours;

        // Often about few programs, so that several rules are just as good.
        QByteArray alike = file;
        if (roll(4)) {
            alike.replace("\nwmclass", "\nnothing").replace("\nEnabled=", "\nwmclass=mail\nwmclassmatch=1\nEnabled=");
        }
        QList<QVariantMap> windows;
        for (int i = 0; i < 20; ++i) {
            windows << someWindow();
            if (roll(2)) {
                windows.last()["resourceClass"] = "mail";
            }
        }
        clean(alike);
        const QStringList foundBefore = Original::found(folder, windows);
        clean(alike);
        const QStringList foundNow = KWin::found(folder, windows);
        same(foundBefore, foundNow);
        found += foundNow.size() - foundNow.count("rule -1");

        const QByteArray strange = someFile(true);
        clean(strange);
        const auto [saysBefore, losesBefore] = Original::judge(folder);
        clean(strange);
        const auto [says, loses] = KWin::judge(folder);
        if ((says || !loses.isEmpty()) && differences++ < 3) {
            printf("wrong %d, lost: %s in\n%s\n", says, qPrintable(loses.join(", ")), strange.constData());
        }
        wrongBefore += saysBefore, lostBefore += losesBefore.size(), wrong += says, lost += loses.size();
    }
    printf("%d rounds: %ld lines, %ld windows with a rule\nThe original's page disagrees %ld times with the window manager and loses something %ld times, ours %ld and %ld times\n%d differences\n",
           rounds, lines, found, wrongBefore, lostBefore, wrong, lost, differences);

    printTimesHeader();
    clean(someFile(false) + "[a]\nDescription=a\nwmclass=mail\nwmclassmatch=1\n[b]\nDescription=b\nwmclass=mail\nwmclassmatch=1\ntitle=box\ntitlematch=1\n");
    const auto before = Original::clock(folder);
    const auto after = KWin::clock(folder);
    const QVariantMap window = someWindow();
    int turn = 0;
    printTimes("open a rule", nanoseconds([&] { Original::open(before, ++turn); }), nanoseconds([&] { KWin::open(after, ++turn); }));
    printTimes("find the rule for a window", nanoseconds([&] { Original::find(before, window); }), nanoseconds([&] { KWin::find(after, window); }));
    // The same rule on both sides again
    Original::open(before, 0), KWin::open(after, 0);
    printTimes("what to warn about", nanoseconds([&] { Original::warn(before); }), nanoseconds([&] { KWin::warn(after); }));
    return differences != 0;
}
