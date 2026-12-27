// Adds, removes, moves, shows, saves and loads virtual desktops, with KWin's original code and with ours. Both are cut out of
// virtualdesktops.cpp and get simple desktops, screens and settings. Everything they say is written down in order. The way
// from one desktop to the next is in policy.cpp. See tests/facet/compare.sh.
//
// The original crashes if the file wants more desktops than there can be, or less than one: it goes on with the number from
// the file. Ours goes on with the number of desktops that there are. The original isn't asked then.
#define QT_NO_DEBUG // as KWin is built for use, without Q_ASSERT
#include <QtCore>

#include "compare.h"
#include "facet/policy.h"

struct LogicalOutput
{
};
static LogicalOutput screens[3];
static struct Space
{
    int count = 1, active = 0;
    LogicalOutput *activeOutput() const { return &screens[active]; }
    QList<LogicalOutput *> outputs() const
    {
        QList<LogicalOutput *> list;
        for (int i = 0; i < count; ++i) {
            list << &screens[i];
        }
        return list;
    }
} theSpace;
static Space *workspace() { return &theSpace; }

struct Config
{
    QMap<QString, QString> entries;
};
struct KConfigGroup
{
    Config *config;
    KConfigGroup(Config *config, const QString &) : config(config) { }
    bool hasKey(const QString &key) const { return config->entries.contains(key); }
    QString readEntry(const QString &key, const QString &other) const { return config->entries.value(key, other); }
    template<typename T = int>
    int readEntry(const char *key, int other) const { return hasKey(key) ? config->entries.value(key).toInt() : other; }
    void writeEntry(const QString &key, const QString &value) { config->entries[key] = value; }
    void writeEntry(const char *key, uint value) { config->entries[key] = QString::number(value); }
    void deleteEntry(const QString &key) { config->entries.remove(key); }
    void sync() { }
};
static QString i18n(const char *text, int number) { return QString::fromLatin1(text).arg(number); }

// One side: everything around the functions, without Qt's signals.
#define CLASSES                                                                                                                             \
    static QStringList said;                                                                                                                \
    static int ids = 0;                                                                                                                     \
    static QString generateDesktopId() { return QStringLiteral("id %1").arg(++ids); }                                                       \
    struct VirtualDesktopManager;                                                                                                           \
    struct VirtualDesktop                                                                                                                   \
    {                                                                                                                                       \
        int serial = 0;                                                                                                                     \
        QString m_id, m_name;                                                                                                               \
        int m_x11DesktopNumber = 0;                                                                                                         \
        std::function<void()> renamed;                                                                                                      \
        inline static int serials = 0;                                                                                                      \
        VirtualDesktop(void * = nullptr) { serial = ++serials; }                                                                            \
        QString id() const { return m_id; }                                                                                                 \
        QString name() const { return m_name; }                                                                                             \
        uint x11DesktopNumber() const { return m_x11DesktopNumber; }                                                                        \
        void setId(const QString &id);                                                                                                      \
        void setName(const QString &name);                                                                                                  \
        void setX11DesktopNumber(uint number);                                                                                              \
        void deleteLater() { said << QStringLiteral("%1 goes").arg(serial); }                                                               \
        void nameChanged() { if (renamed) { said << QStringLiteral("%1 is called %2").arg(serial).arg(m_name); renamed(); } }               \
        void x11DesktopNumberChanged() { if (renamed) { said << QStringLiteral("%1 has number %2").arg(serial).arg(m_x11DesktopNumber); } } \
    };                                                                                                                                      \
    static int number(const VirtualDesktop *desktop) { return desktop ? desktop->serial : 0; }                                              \
    struct VirtualDesktopGrid                                                                                                               \
    {                                                                                                                                       \
        QSize m_size;                                                                                                                       \
        QList<QList<VirtualDesktop *>> m_grid;                                                                                              \
        VirtualDesktopGrid();                                                                                                               \
        void update(const QSize &size, const QList<VirtualDesktop *> &desktops);                                                            \
        QPoint gridCoords(uint id) const;                                                                                                   \
        QPoint gridCoords(VirtualDesktop *vd) const;                                                                                        \
        VirtualDesktop *at(const QPoint &coords) const;                                                                                     \
    };                                                                                                                                      \
    struct VirtualDesktopManager                                                                                                            \
    {                                                                                                                                       \
        QList<VirtualDesktop *> m_desktops;                                                                                                 \
        QHash<LogicalOutput *, VirtualDesktop *> m_currentDesktops;                                                                         \
        quint32 m_rows = 2;                                                                                                                 \
        bool m_perOutputVirtualDesktops = false;                                                                                            \
        VirtualDesktopGrid m_grid;                                                                                                          \
        Config *m_config = nullptr;                                                                                                         \
        static VirtualDesktopManager *self() { static VirtualDesktopManager manager; return &manager; }                                     \
        static uint maximum() { return 25; }                                                                                                \
        uint count() const { return m_desktops.count(); }                                                                                   \
        void connect(VirtualDesktop *desktop, auto, auto, auto) { desktop->renamed = [this] { save(); }; }                                  \
        QString defaultName(int desktop) const;                                                                                             \
        VirtualDesktop *desktopForX11Id(uint id) const;                                                                                     \
        VirtualDesktop *desktopForId(const QString &id) const;                                                                              \
        VirtualDesktop *insertDesktop(uint position, const QString &name, const QString &id);                                               \
        void renumber();                                                                                                                    \
        void replaceCurrent(const QList<VirtualDesktop *> &gone, VirtualDesktop *next);                                                     \
        VirtualDesktop *createVirtualDesktop(uint position, const QString &name);                                                           \
        void removeVirtualDesktop(const QString &id);                                                                                       \
        void removeVirtualDesktop(VirtualDesktop *desktop);                                                                                 \
        void moveVirtualDesktop(VirtualDesktop *desktop, int position);                                                                     \
        VirtualDesktop *currentDesktop(LogicalOutput *output = nullptr) const;                                                              \
        bool setCurrent(uint current, LogicalOutput *output = nullptr);                                                                     \
        bool setCurrent(VirtualDesktop *current, LogicalOutput *output = nullptr);                                                          \
        void setCount(uint count);                                                                                                          \
        void setRows(uint rows);                                                                                                            \
        void updateLayout();                                                                                                                \
        void load();                                                                                                                        \
        void save();                                                                                                                        \
        void setPerOutputVirtualDesktops(bool enabled);                                                                                     \
        VirtualDesktop *initCurrentDesktopForOutput(LogicalOutput *output);                                                                 \
        VirtualDesktop *initialDesktopForNewOutput(LogicalOutput *output) const;                                                            \
        void currentChanged(VirtualDesktop *from, VirtualDesktop *to, LogicalOutput *screen)                                                \
        {                                                                                                                                   \
            said << QStringLiteral("screen %1 from %2 to %3").arg(screen - screens).arg(number(from)).arg(number(to));                      \
        }                                                                                                                                   \
        void desktopAdded(VirtualDesktop *desktop) { said << QStringLiteral("%1 is new").arg(desktop->serial); }                            \
        void desktopRemoved(VirtualDesktop *desktop) { said << QStringLiteral("%1 is gone").arg(desktop->serial); }                         \
        void desktopMoved(VirtualDesktop *desktop, int to) { said << QStringLiteral("%1 moved to %2").arg(desktop->serial).arg(to); }       \
        void countChanged(uint from, uint to) { said << QStringLiteral("%1 desktops, not %2").arg(to).arg(from); }                          \
        void layoutChanged(int columns, int rows) { said << QStringLiteral("%1 by %2").arg(columns).arg(rows); }                            \
        void rowsChanged(uint rows) { said << QStringLiteral("%1 rows").arg(rows); }                                                        \
        void perOutputVirtualDesktopsChanged() { said << QStringLiteral("per screen or not"); }                                             \
    };

namespace Original
{
CLASSES
#include "desktops-old.inc"
}
namespace Ours
{
using namespace KWin;
CLASSES
#include "desktops-new.inc"
}

static void same(const QString &what, const auto &original, const auto &ours)
{
    if (original != ours && ++differences <= 12) {
        qWarning() << what << "original" << original << "ours" << ours;
    }
}

// The same happens on both sides, with the same random values.
#define BOTH(ACTION)                                     \
    {                                                    \
        const auto act = [&](auto &manager) { ACTION; }; \
        act(original), act(ours);                        \
    }

static QString someName() { return QStringList{"", "Desktop 1", "Desktop 2", "Desktop 3", "Mail", "Работа"}[roll(6)]; }

static Config someFile()
{
    Config file;
    const int count = 1 + roll(roll(4) ? 6 : 25);
    file.entries["Number"] = QString::number(count);
    file.entries["Rows"] = QString::number(roll(8) - 1);
    for (int i = count + roll(3); i > 0; --i) {
        if (roll(4)) {
            file.entries[QStringLiteral("Name_%1").arg(i)] = someName();
        }
        if (roll(8)) {
            file.entries[QStringLiteral("Id_%1").arg(i)] = QStringLiteral("old %1").arg(i);
        }
    }
    return file;
}

static void wholeLives()
{
    long added = 0, removed = 0, elsewhere = 0, saved = 0;
    for (int round = 0; round < 40000; ++round) {
        Original::VirtualDesktopManager original;
        Ours::VirtualDesktopManager ours;
        Original::said.clear(), Ours::said.clear();
        Original::s_loadingDesktopSettings = Ours::s_loadingDesktopSettings = false;
        Original::ids = Ours::ids = 0;
        theSpace = {1 + roll(3), 0};
        Config before = roll(5) ? someFile() : Config(), after = before;
        if (roll(10)) {
            original.m_config = &before, ours.m_config = &after;
        }
        if (roll(4)) {
            BOTH(manager.load());
        }
        BOTH(if (manager.m_desktops.isEmpty()) { manager.setCount(2); }
             for (auto screen : workspace()->outputs()) { manager.initCurrentDesktopForOutput(screen); });
        for (int step = 0; step < 25; ++step) {
            const int count = original.m_desktops.size(), one = roll(count), number = roll(30) - 1, what = roll(9);
            LogicalOutput *const screen = roll(3) ? &screens[roll(theSpace.count)] : nullptr;
            const QString name = someName();
            const size_t said = Original::said.size();
            theSpace.active = roll(theSpace.count);
            switch (what) {
            case 0:
                BOTH(manager.createVirtualDesktop(number, name));
                added += original.m_desktops.size() > count;
                break;
            case 1:
                BOTH(manager.removeVirtualDesktop(manager.m_desktops[one]->id()));
                removed += count > 1;
                break;
            case 2:
                BOTH(manager.moveVirtualDesktop(one == number + 3 ? nullptr : manager.m_desktops[one], number));
                break;
            case 3:
                BOTH(manager.setCount(number + 1));
                break;
            case 4:
                BOTH(manager.setRows(number + 1));
                break;
            case 5:
                BOTH(manager.setPerOutputVirtualDesktops(number % 3));
                break;
            case 6:
                BOTH(manager.m_desktops[one]->setName(name));
                break;
            default:
                BOTH(manager.setCurrent(uint(number + 1), screen));
            }
            elsewhere += what < 4 && Original::said.mid(said).join(u' ').contains(QLatin1String("screen"));
            for (auto screen : workspace()->outputs()) {
                same("on a screen", Original::number(original.currentDesktop(screen)), Ours::number(ours.currentDesktop(screen)));
            }
            const auto list = [](const auto &manager) {
                QStringList list;
                for (auto desktop : manager.m_desktops) {
                    list << desktop->id() << desktop->name() << QString::number(desktop->x11DesktopNumber()) << QString::number(desktop->serial);
                }
                return list;
            };
            same("the list", list(original), list(ours));
            for (int y = 0; y < 6; ++y) {
                for (int x = 0; x < 6; ++x) {
                    same("in the grid", Original::number(original.m_grid.at({x, y})), Ours::number(ours.m_grid.at({x, y})));
                }
            }
            same("place in the grid", original.m_grid.gridCoords(original.m_desktops[one % original.m_desktops.size()]), ours.m_grid.gridCoords(ours.m_desktops[one % ours.m_desktops.size()]));
        }
        same("what they say", Original::said, Ours::said);
        same("what is saved", before.entries, after.entries);
        saved += before.entries.size();
        qDeleteAll(original.m_desktops), qDeleteAll(ours.m_desktops);
        Original::VirtualDesktop::serials = Ours::VirtualDesktop::serials = 0;
    }
    printf("%ld desktops added, %ld removed, %ld times a screen had to show another one, %ld settings saved\n", added, removed, elsewhere, saved);
}

int main()
{
    wholeLives();
    // What the original can't do.
    for (const int count : {-3, 0, 26, 1000}) {
        Ours::VirtualDesktopManager ours;
        Config file;
        file.entries = {{"Number", QString::number(count)}, {"Name_1", "Mail"}};
        ours.m_config = &file;
        ours.load();
        printf("a file with %d desktops makes %d, and %d rows\n", count, int(ours.count()), int(ours.m_rows));
        differences += ours.count() != (count ? 25 : 1) || ours.m_desktops[0]->name() != "Mail" || ours.m_desktops.last()->id().isEmpty();
    }
    printf("%d differences\n", differences);

    printTimesHeader();
    Original::VirtualDesktopManager original;
    Ours::VirtualDesktopManager ours;
    BOTH(manager.setCount(12); manager.initCurrentDesktopForOutput(&screens[0]));
    const auto a = original.m_desktops[7];
    const auto b = ours.m_desktops[7];
    printTimes("where a desktop is", nanoseconds([&] { keep(original.m_grid.gridCoords(a)); }), nanoseconds([&] { keep(ours.m_grid.gridCoords(b)); }));
    printTimes("what is at a place", nanoseconds([&] { keep(original.m_grid.at({1, 1})); }), nanoseconds([&] { keep(ours.m_grid.at({1, 1})); }));
    int i = 0, j = 0;
    printTimes("move one and count again", nanoseconds([&] { Original::said.clear(), original.moveVirtualDesktop(a, i++ % 12); }), nanoseconds([&] { Ours::said.clear(), ours.moveVirtualDesktop(b, j++ % 12); }));
    return differences != 0;
}
