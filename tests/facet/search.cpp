// Compares what KWin's original finds for a text in the search field with what ours finds, and what happens to a window or a
// desktop that somebody chooses. Windows, desktops and translations are made up. The answers have to be the same down to their
// order. In the language here, some words are parts of others, and one of them has no letters at all. Some windows have no title.
// Ours corrects one mistake, and it isn't compared: the number in a choice became one of the enum's before anybody had looked.
#include <QtCore>
#include <QtGui>

#include "compare.h"
#include "facet/search.h"
// Not used here: all three have to fit into one file, and two of them once had names that the third has too.
#include "facet/sight.h"
#include "facet/target.h"

#include <ranges>
#include <string>

const qreal HighestCategoryRelevance = 100;
const qreal LowCategoryRelevance = 30;
struct RemoteMatch
{
    QString id, text, iconName;
    int categoryRelevance = HighestCategoryRelevance;
    qreal relevance = 0;
    QVariantMap properties;
    bool operator==(const RemoteMatch &) const = default;
};
using RemoteMatches = QList<RemoteMatch>;
struct RemoteImage
{
    int width, height, rowStride;
    bool hasAlpha;
    int bitsPerSample, channels;
    QByteArray data;
};
Q_DECLARE_METATYPE(RemoteImage)
struct RemoteAction { };
using RemoteActions = QList<RemoteAction>;

static QHash<QString, QString> dictionary;
static QString i18nc(const char *, const char *text) { return dictionary.value(QString::fromLatin1(text), QString::fromLatin1(text)); }
static QString i18n(const char *text, const QString &name) { return QString::fromLatin1(text).arg(name); }

static QStringList log_;
static void did(const QString &what) { log_ << what; }

enum MaximizeMode { MaximizeRestore, MaximizeVertical, MaximizeHorizontal, MaximizeFull };
struct VirtualDesktop
{
    QString m_name, m_id;
    uint number;
    QString name() const { return m_name; }
    QString id() const { return m_id; }
    uint x11DesktopNumber() const { return number; }
};
struct Output { };
struct VirtualDesktopManager
{
    QList<VirtualDesktop *> all;
    VirtualDesktop *current = nullptr;
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    QList<VirtualDesktop *> desktops() const { return all; }
    VirtualDesktop *currentDesktop(Output * = nullptr) const { return current; }
    VirtualDesktop *desktopForId(const QString &id) const
    {
        const auto found = std::ranges::find(all, id, &VirtualDesktop::m_id);
        return found == all.end() ? nullptr : *found;
    }
    void setCurrent(VirtualDesktop *desktop) { did(QStringLiteral("go to ") + desktop->m_id); }
};
struct Window
{
    QUuid uuid = QUuid::createUuidV5(QUuid(), QByteArray::number(dice()));
    QString title, app;
    QList<VirtualDesktop *> on;
    uint can = 0;
    bool special = false, unmanaged = false;
    MaximizeMode mode = MaximizeRestore;
    bool flag[4] = {};

    bool isUnmanaged() const { return unmanaged; }
    bool isClient() const { return !unmanaged; }
    bool isNormalWindow() const { return !special; }
    QString caption() const { return title; }
    QString resourceClass() const { return app; }
    QList<VirtualDesktop *> desktops() const { return on; }
    bool isOnAllDesktops() const { return on.isEmpty(); }
    bool isOnCurrentDesktop() const { return isOnAllDesktops() || on.contains(VirtualDesktopManager::self()->current); }
    Output *output() const { return nullptr; }
    QUuid internalId() const { return uuid; }
    QIcon icon() const { return {}; }
    bool isCloseable() const { return can & 1; }
    bool isMinimizable() const { return can & 2; }
    bool isMaximizable() const { return can & 4; }
    bool isFullScreenable() const { return can & 8; }
    bool isMinimized() const { return flag[0]; }
    bool isFullScreen() const { return flag[1]; }
    bool keepAbove() const { return flag[2]; }
    bool keepBelow() const { return flag[3]; }
    MaximizeMode maximizeMode() const { return mode; }
    void closeWindow() { did(QStringLiteral("close")); }
    void setMinimized(bool on) { did(QStringLiteral("minimize %1").arg(on)); }
    void setMaximize(bool vertically, bool horizontally) { did(QStringLiteral("maximize %1 %2").arg(vertically).arg(horizontally)); }
    void setFullScreen(bool on) { did(QStringLiteral("full screen %1").arg(on)); }
    void setKeepAbove(bool on) { did(QStringLiteral("above %1").arg(on)); }
    void setKeepBelow(bool on) { did(QStringLiteral("below %1").arg(on)); }
};
struct Workspace
{
    QList<Window *> all;
    static Workspace *self()
    {
        static Workspace workspace;
        return &workspace;
    }
    QList<Window *> windows() const { return all; }
    Window *findWindow(const QUuid &id) const
    {
        const auto found = std::ranges::find(all, id, &Window::uuid);
        return found == all.end() ? nullptr : *found;
    }
    void activateWindow(Window *window) { did(QStringLiteral("activate ") + window->title); }
};
static Workspace *workspace() { return Workspace::self(); }

namespace Facet = KWin::Facet;
namespace Old
{
#include "search-old.inc"
}
namespace New
{
#include "search-new.inc"
}

// Letters with several forms, and halves of pairs
static const QStringList pieces{"a", "B", "ab", "AB", "1", "2", "01", " ", " ", " ", "=", "-", "ß", "ẞ", "SS", "ſ", "s", "İ", "i", "ı", "Σ", "ς", "σ", "é", "É", "𐐀", "𐐨", "Ǆ", "ǅ", QString(QChar(0xD801)), QString(QChar(0xDC28)), QString(QChar(0))};
static const QStringList words{"activate", "close", "min", "minimize", "max", "maximize", "fullscreen", "shade", "keep above", "keep below", "window", "name", "appname", "desktop"};

static QString randomText(int most)
{
    QString text;
    for (int count = roll(most + 1); count > 0; --count) {
        text += pieces[roll(pieces.size())];
    }
    return text;
}
static QString word(const QString &name)
{
    const QString text = dictionary.value(name, name);
    return roll(5) == 0 ? text.toUpper() : text;
}
static QString randomTerm()
{
    const auto &windows = Workspace::self()->all;
    const auto &desktops = VirtualDesktopManager::self()->all;
    // A part of something that is there, or anything
    const auto part = [&] {
        const QString whole = roll(4) == 0 || windows.isEmpty() ? randomText(3) : roll(3) == 0 ? desktops[roll(desktops.size())]->m_name : roll(2) ? windows[roll(windows.size())]->title : windows[roll(windows.size())]->app;
        const QString some = roll(2) ? whole : whole.mid(roll(whole.size() + 1), 1 + roll(3));
        return roll(4) ? some : roll(2) ? some.toUpper() : some.toLower();
    };
    QStringList parts;
    if (roll(2)) {
        parts << word(roll(4) ? QStringLiteral("window") : QStringLiteral("desktop"));
    }
    for (int count = roll(4); count > 0; --count) {
        switch (roll(6)) {
        case 0:
            parts << word("name") + "=" + part();
            break;
        case 1:
            parts << word("appname") + "=" + part();
            break;
        case 2:
            // Also numbers that are too large to be any.
            parts << word("desktop") + "=" + (roll(2) ? part() : QString::number(roll(8) ? roll(6) : Q_UINT64_C(4294967296) + roll(6)));
            break;
        case 3:
            parts << word(words[10 + roll(4)]) + "=" + (roll(2) ? "" : "=" + part());
            break;
        default:
            parts << part();
        }
    }
    if (roll(3) == 0) {
        parts << word(words[roll(10)]);
    }
    return parts.join(roll(20) ? " " : "");
}

int main(int argc, char **argv)
{
    qputenv("QT_QPA_PLATFORM", "offscreen");
    QGuiApplication application(argc, argv);
    const int rounds = argc > 1 ? atoi(argv[1]) : 40000;
    auto &windows = Workspace::self()->all;
    auto *const manager = VirtualDesktopManager::self();
    Old::WindowsRunner before;
    New::WindowsRunner after;
    long found = 0, empty = 0, done = 0, actions[9] = {};
    for (int round = 0; round < rounds; ++round) {
        dictionary.clear();
        if (roll(3) == 0) {
            for (int count = roll(4); count >= 0; --count) {
                dictionary[words[roll(words.size())]] = roll(40) ? randomText(2) + QChar('a' + roll(3)) : QString();
            }
        }
        std::vector<std::unique_ptr<VirtualDesktop>> desktops;
        std::vector<std::unique_ptr<Window>> all;
        manager->all.clear(), windows.clear();
        for (int i = roll(8) ? roll(4) : 19; i >= 0; --i) {
            manager->all << desktops.emplace_back(std::make_unique<VirtualDesktop>(randomText(4), QStringLiteral("d%1").arg(i), uint(manager->all.size() + 1))).get();
        }
        manager->current = manager->all[roll(manager->all.size())];
        for (int i = roll(7); i > 0; --i) {
            Window *const window = windows.emplaceBack(all.emplace_back(std::make_unique<Window>()).get());
            window->title = randomText(5), window->app = randomText(2);
            window->can = dice(), window->special = roll(8) == 0, window->unmanaged = roll(8) == 0;
            window->mode = MaximizeMode(roll(4));
            std::ranges::generate(window->flag, [] { return roll(2); });
            for (VirtualDesktop *desktop : manager->all) {
                if (roll(3) == 0) {
                    window->on << desktop;
                }
            }
        }
        for (int i = 0; i < 8; ++i) {
            const QString term = randomTerm();
            const RemoteMatches old = before.Match(term), now = after.Match(term);
            found += old.size(), empty += old.isEmpty();
            const auto same = [](const RemoteMatch &a, const RemoteMatch &b) {
                return a.id == b.id && a.text == b.text && a.iconName == b.iconName && a.categoryRelevance == b.categoryRelevance && a.relevance == b.relevance
                    && a.properties.keys() == b.properties.keys() && a.properties["subtext"] == b.properties["subtext"];
            };
            if (!std::ranges::equal(old, now, same)) {
                if (++differences < 5) {
                    qDebug() << "search" << term << old.size() << now.size();
                }
            }
            for (const RemoteMatch &match : old) {
                actions[match.id.section('_', 0, 0).toInt()]++;
            }
            // One of the answers, with another number at times. Those that aren't there do nothing in ours.
            QString id = old.isEmpty() || roll(4) == 0 ? QString::number(roll(9)) + "_" + (roll(2) || windows.isEmpty() ? QStringLiteral("d1") : windows[0]->uuid.toString()) : old[roll(old.size())].id;
            id += roll(20) ? "" : roll(2) ? "_" : "x";
            log_.clear();
            before.Run(id, {});
            const QStringList was = std::exchange(log_, {});
            after.Run(id, {});
            done += !was.isEmpty();
            if (was != log_ && ++differences < 5) {
                qDebug() << "run" << id << was << log_;
            }
        }
    }
    for (const char *strange : {"9_", "-1_", "4294967295_", "x_"}) {
        log_.clear();
        after.Run(QLatin1StringView(strange) + QUuid::createUuid().toString(), {});
        differences += !log_.isEmpty();
    }
    printf("%d rounds, %ld answers to %d texts, %ld without any, %ld choices that did something, for each action", rounds, found, rounds * 8, empty, done);
    std::ranges::for_each(actions, [](long count) { printf(" %ld", count); });
    printf("\n%d differ\n", differences);

    printTimesHeader();
    dictionary.clear(), windows.clear();
    VirtualDesktop desktops[] = {{"Desktop 1", "d1", 1}, {"Desktop 2", "d2", 2}};
    manager->all = {&desktops[0], &desktops[1]}, manager->current = &desktops[0];
    std::vector<Window> open(8);
    for (Window &window : open) {
        window.title = "A window ab " + randomText(5), window.app = "org.program.a", window.on = {&desktops[roll(2)]};
        windows << &window;
    }
    for (const QString &term : {QStringLiteral("ab"), QStringLiteral("window name=a desktop=1"), QStringLiteral("nothing like this")}) {
        printTimes(qPrintable(term), nanoseconds([&] { keep(before.Match(term)); }), nanoseconds([&] { keep(after.Match(term)); }));
    }
    return differences != 0;
}
