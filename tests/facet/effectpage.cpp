// Shows KWin's models of effects and ours the same made-up effects, settings and clicks, and compares everything that they
// show, tell and write: the one of the pages for effects and animations, and the one of the page for virtual desktops. Both
// are the whole files with KDE's libraries, see pages.sh. Only the window manager is made up, see effectpage-bus.h.
//
// Mended in the original, see pages.sh: if somebody goes back to the defaults, an effect that finds out by itself whether it
// should be on is turned off if that is what it does already, and one that the system has turned on or off never has its
// default. Kept as it was: if the window manager answers for fewer effects than there are, the page stays as it was.
#include "pages.h"
#include "effectpage.h"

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

static const Home *home;
static const QStringList theGroups{"", "", "maximize", "minimize", "desktop-animations", "desktop-animations"};
static const QStringList theCategories{"Accessibility", "Tools", "Virtual Desktop Switching Animation", "virtual desktop switching animation", "Something Else", "", "Window Management"};

// Always the same for the same number: both sides see the same files.
static QByteArray someEffect(const QString &id, QRandomGenerator dice, bool script)
{
    const auto roll = [&](int count) { return int(dice.bounded(count)); };
    const QString category = theCategories[roll(theCategories.size())], group = theGroups[roll(theGroups.size())];
    QJsonObject about{{"Id", id}, {"Name", QStringLiteral("Effect %1").arg(roll(script ? 1000 : 4000))}, {"Category", category}, {"Icon", "icon"}, {"License", roll(2) ? "GPL" : "strange"}, {"Version", QString::number(roll(9))}, {"Website", "https://example.org/%1"}};
    if (roll(2)) {
        about["EnabledByDefault"] = roll(2) == 0;
    }
    if (roll(3)) {
        about["Description"] = "What it does";
    }
    QJsonArray authors;
    for (int i = roll(3); i > 0; --i) {
        authors << QJsonObject{{"Name", QStringLiteral("Author %1").arg(i)}, {"Email", QStringLiteral("a%1@example.org").arg(i)}};
    }
    about["Authors"] = authors;
    QJsonObject all{{"KPlugin", about}, {"KPackageStructure", "KWin/Effect"}};
    if (roll(3)) {
        QJsonObject own{{"exclusiveGroup", group}, {"enabledByDefaultMethod", roll(3) == 0}};
        if (roll(6) == 0) {
            own["internal"] = true;
        }
        all["org.kde.kwin.effect"] = own;
    }
    if (script) {
        all["X-KWin-Exclusive-Category"] = group;
        all["X-KWin-Internal"] = roll(8) == 0;
    }
    if (roll(2)) {
        all["X-KDE-ConfigModule"] = script && roll(3) ? "kcm_kwin4_genericscripted" : "some_page";
    }
    return QJsonDocument(all).toJson();
}

void install(int round)
{
    QRandomGenerator dice(round);
    const QDir folder(home->folder.filePath("data/kwin/builtin-effects"));
    for (int i = 0; i < 9; ++i) {
        const QString file = folder.filePath(QStringLiteral("builtin%1.json").arg(i));
        if (dice.bounded(5) == 0) {
            QFile::remove(file);
        } else if (dice.bounded(12) == 0) {
            write(file, "{ broken");
        } else {
            write(file, someEffect(dice.bounded(20) ? QStringLiteral("builtin%1").arg(i) : QStringLiteral("script1"), QRandomGenerator(dice.generate()), false));
        }
    }
}

static QByteArray someSettings()
{
    QByteArray text = "[Else]\nmine=1\n\n[Plugins]\nunknownEnabled=maybe\n";
    for (const char *name : {"builtin", "script"}) {
        for (int i = 0; i < 9; ++i) {
            if (roll(3) == 0) {
                text += name + QByteArray::number(i) + "Enabled" + (roll(12) == 0 ? "[$d]\n" : QByteArray("=") + std::array{"true", "false", "true", "false", "", "strange", "1"}[roll(7)] + '\n');
            }
        }
    }
    return text;
}

int main(int argc, char **argv)
{
    const Home made;
    home = &made;
    QDir(made.folder.path()).mkpath("system"), QDir(made.folder.path()).mkpath("data/kwin/builtin-effects");
    qputenv("XDG_CONFIG_DIRS", made.folder.filePath("system").toUtf8());
    qputenv("XDG_DATA_DIRS", made.folder.filePath("system").toUtf8());
    // KDE remembers for a while which packages there are, so these stay the same.
    for (int i = 0; i < 9; ++i) {
        const QString folder = made.folder.filePath(QStringLiteral("data/kwin/effects/script%1").arg(i));
        QDir().mkpath(folder + "/contents/config"), QDir().mkpath(folder + "/contents/ui");
        write(folder + "/metadata.json", someEffect(QStringLiteral("script%1").arg(i), QRandomGenerator(i + 40), true));
        if (i % 4 != 1) {
            write(folder + "/contents/config/main.xml", "<kcfg/>");
        }
        if (i % 4 != 2) {
            write(folder + "/contents/ui/config.ui", "<ui/>");
        }
    }
    QApplication app(argc, argv);
    const QString path = made.config("kwinrc");

    const int rounds = argc > 1 ? atoi(argv[1]) : 1000;
    long lines = 0, changes = 0;
    for (int round = 0; round < rounds; ++round) {
        const QByteArray file = someSettings();
        write(made.folder.filePath("system/kwinrc"), roll(2) ? someSettings() : QByteArray());
        const int first = dice() & 0xffffff;
        Script script{{Deed::Load, 1, roll(100), {}, roll(4)}, {Deed::AnimationLoad, 0, 0, {}, roll(4)}};
        for (int i = roll(30); i > 0; --i) {
            const Deed deed = roll(2) ? Deed::Set : Deed(roll(int(Deed::Count)));
            script << Step{deed, int(dice() & 0xffffff), int(dice() & 0xffffff), deed == Deed::Settings ? someSettings() : QByteArray(), roll(4)};
        }
        script << Step{Deed::Save, 0, 0, {}, 0};
        const auto run = [&](auto use) {
            install(first);
            write(path, file);
            return use(path, script);
        };
        const QStringList original = run(Original::use);
        const QByteArray written = read(path);
        const QStringList ours = run(KWin::use);
        lines += ours.size();
        changes += std::ranges::count_if(ours, [](const QString &line) { return line.contains("changed "); });
        same(original, ours);
        differences += original == ours && written != read(path);
        if (!written.contains("mine=1") || !written.contains("unknownEnabled=maybe")) {
            ++differences;
            printf("round %d lost what isn't an effect's\n", round);
        }
        if (round == 0) {
            printf("%s\n", qPrintable(ours.mid(0, 12).join('\n').left(3000)));
        }
    }
    printf("%d rounds: %ld lines, %ld changes. %d differences\n", rounds, lines, changes, differences);
    install(1);
    printTimesHeader();
    printTimes("turn an effect on", nanoseconds([&] { Original::quick(path, 100); }) / 100, nanoseconds([&] { KWin::quick(path, 100); }) / 100);
    return differences != 0;
}
