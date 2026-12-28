// Reads layouts of tiles from the settings and writes them again, with KWin's original code and with ours, and with files
// that are fine, odd or broken. Both are cut out of tilemanager.cpp and work on the tiles in tiles.inc, whose own code comes
// from tile.cpp and customtile.cpp as in tiles.cpp. See tests/facet/compare.sh.
//
// These things differ on purpose, and compare.sh repairs them in the original too:
// - The space between tiles that older versions kept for all desktops went away with the first desktop that was read. Now it
//   stays for the others, it also counts where there is no layout, and a layout under the old name of the screen has its own.
// - The last tile of a column didn't get what the others leave.
//
// The three columns that everybody starts with come in one go now, not by splitting tiles. So these say less often that they
// change, which nobody can hear yet.
#include <QtCore>
#include <span>

#include "compare.h"
#include "effect/globals.h"
#include "facet/savedtiles.h"
#include "facet/tiles.h"
#include "tilewindow.h"

using namespace KWin;

struct Output
{
    RectF geometryF() const { return RectF(0, 0, 1920, 1080); }
    Rect geometry() const { return Rect(0, 0, 1920, 1080); }
    QString uuid() const { return QStringLiteral("this-screen"); }
    QString name() const { return QStringLiteral("DP-1"); }
    QString model() const { return QStringLiteral("model"); }
    QString serialNumber() const { return QStringLiteral("17"); }
    const Output *backendOutput() const { return this; }
    QString eisaId() const { return QStringLiteral("ABC"); }
};
static Output screen;
static RectF workArea(const Output *output) { return output->geometryF(); }
struct VirtualDesktop
{
    QString id() const { return QStringLiteral("this-desktop"); }
};
static VirtualDesktop theDesktop;

// The settings are one table for each side.
struct Config
{
    QMap<QString, QByteArray> entries;
    struct KConfigGroup group(const QString &name);
};
static Config *theConfig;
struct KConfigGroup
{
    QString path;
    explicit KConfigGroup(const QString &path)
        : path(path)
    {
    }
    KConfigGroup(const KConfigGroup *parent, const QString &name)
        : path(parent->path + u'/' + name)
    {
    }
    QString at(const char *key) const { return path + u'/' + QLatin1StringView(key); }
    QByteArray readEntry(const char *key, const QByteArray &without) const { return theConfig->entries.value(at(key), without); }
    int readEntry(const char *key, int without) const
    {
        bool fine;
        const int value = theConfig->entries.value(at(key)).toInt(&fine);
        return fine ? value : without;
    }
    double readEntry(const char *key, double without) const
    {
        bool fine;
        const double value = theConfig->entries.value(at(key)).toDouble(&fine);
        return fine ? value : without;
    }
    void writeEntry(const char *key, const QByteArray &value) { theConfig->entries[at(key)] = value; }
    void writeEntry(const char *key, double value) { theConfig->entries[at(key)] = QByteArray::number(value, 'g', 17); }
    void deleteEntry(const char *key) { theConfig->entries.remove(at(key)); }
    void sync() { }
};
KConfigGroup Config::group(const QString &name) { return KConfigGroup(name); }
struct Application
{
    Config *config() const { return theConfig; }
};
static Application *kwinApp()
{
    static Application app;
    return &app;
}

#undef qCDebug
#undef qCWarning
#define qCDebug(...) QNoDebug()
#define qCWarning(...) QNoDebug()

namespace Original
{
#include "tiles.inc"
#include "tiles-old.inc"
struct Settings
{
    void readSettings(RootTile *rootTile);
    void saveSettings();
    QJsonObject tileToJSon(CustomTile *parentTile);
    CustomTile *parseTilingJSon(const QJsonValue &val, const RectF &availableArea, CustomTile *parentTile);
    Output *m_output = &screen;
    QHash<VirtualDesktop *, RootTile *> m_rootTiles;
};
#include "layouts-old.inc"
}
namespace Ours
{
#include "tiles.inc"
#include "tiles-new.inc"
struct Settings
{
    void readSettings(RootTile *rootTile);
    void saveSettings();
    Output *m_output = &screen;
    QHash<VirtualDesktop *, RootTile *> m_rootTiles;
};
#include "layouts-new.inc"
}

// One side: a screen whose layout comes from the settings
template<typename TileManager, typename RootTile, typename Settings>
struct Side
{
    Side(const Config &config)
        : config(config)
        , root(&manager)
    {
        manager.root = &root;
        settings.m_rootTiles[&theDesktop] = &root;
        theConfig = &this->config;
        settings.readSettings(&root);
    }
    void save()
    {
        theConfig = &config;
        settings.saveSettings();
    }
    Config config;
    TileManager manager;
    RootTile root;
    Settings settings;
};
using Before = Side<Original::TileManager, Original::RootTile, Original::Settings>;
using After = Side<Ours::TileManager, Ours::RootTile, Ours::Settings>;

static QMap<QByteArray, int> found; // differences of each kind
static bool check(const char *what, bool same, const QByteArray &file)
{
    if (!same && ++differences && ++found[what] <= 5) {
        printf("%s differs for %s\n", what, file.left(300).constData());
    }
    return same;
}

template<typename A, typename B, typename CustomA, typename CustomB>
static bool sameTrees(A *a, B *b, bool isStart)
{
    const RectF one = a->relativeGeometry(), other = b->relativeGeometry();
    const auto customA = static_cast<CustomA *>(a);
    const auto customB = static_cast<CustomB *>(b);
    if (memcmp(&one, &other, sizeof(one)) != 0 || a->childCount() != b->childCount() || a->padding() != b->padding() || int(customA->layoutDirection()) != int(customB->layoutDirection())
        || customA->m_geometryLock != customB->m_geometryLock || (isStart ? (a->layouts != 0) != (b->layouts != 0) : a->changes != b->changes || a->layouts != b->layouts || a->heard != b->heard)) {
        return false;
    }
    for (int i = 0; i < a->childCount(); ++i) {
        if (!sameTrees<A, B, CustomA, CustomB>(a->childTile(i), b->childTile(i), isStart)) {
            return false;
        }
    }
    return true;
}
static bool sameTrees(Before &a, After &b, bool isStart) { return sameTrees<Original::Tile, Ours::Tile, Original::CustomTile, Ours::CustomTile>(&a.root, &b.root, isStart); }

static QByteArray someNumber()
{
    static const char *const odd[] = {"0", "1", "-0.0", "0.5", "2", "-0.25", "1e-3", "0.15", "\"0.5\"", "null", "true", "{}", "[0.5]", "1e300", "33333333333333333333", "0.1499999", "1e17", "0e-400"};
    if (roll(400) == 0) {
        return "1e-400"; // too small for a number, so that the file is broken
    }
    if (roll(4) == 0) {
        return QByteArray::number(roll(1 << 20) / double(1 << roll(21)), 'g', 17); // often right between two shorter numbers
    }
    return roll(3) ? QByteArray::number(roll(0.0, roll(4) ? 0.7 : 1.3), 'g', roll(2) ? 17 : 3) : QByteArray(odd[roll(std::size(odd))]);
}
static QByteArray someLayout(int deep);
static QByteArray someTile(int deep)
{
    static const char *const others[] = {"1", "null", "[]", "\"tiles\"", "[{\"width\":0.5}]", "{}"};
    return roll(12) ? someLayout(deep) : QByteArray(others[roll(std::size(others))]);
}
static QByteArray someLayout(int deep)
{
    static const char *const directions[] = {"\"horizontal\"", "\"vertical\"", "\"floating\"", "\"horizontal\"", "\"vertical\"", "\"Vertical\"", "1", "null"};
    QByteArrayList fields;
    for (const char *name : {"width", "height", "x", "y"}) {
        for (int times = roll(6) ? 1 : roll(3); times > 0; --times) {
            fields << '"' + QByteArray(name) + "\":" + someNumber();
        }
    }
    if (deep > 0 && roll(3)) {
        for (int times = roll(20) ? 1 : 2; times > 0; --times) {
            QByteArrayList tiles;
            for (int i = roll(5); i > 0; --i) {
                tiles << someTile(deep - 1);
            }
            fields << (roll(30) ? "\"tiles\":[" + tiles.join(roll(2) ? "," : " , ") + ']' : QByteArray("\"tiles\":{}"));
        }
        if (roll(8)) {
            fields << "\"layoutDirection\":" + QByteArray(directions[roll(std::size(directions))]);
        }
    }
    std::shuffle(fields.begin(), fields.end(), dice);
    return '{' + fields.join(',') + '}';
}

static void files()
{
    static const char *const odd[] = {"", " ", "[]", "{}", "null", "5", "\"tiles\"", "[{\"tiles\":[{}]}]", "{\"tiles\":[]}", "{\"tiles\":[1]}", "{\"tiles\":[{}],}", "\xef\xbb\xbf{\"tiles\":[{}]}"};
    int withoutTiles = 0, broken = 0;
    qint64 tiles = 0;
    for (int round = 0; round < 300000; ++round) {
        QByteArray file = round < int(std::size(odd)) ? QByteArray(odd[round]) : someLayout(1 + roll(4));
        if (round >= 1000 && round % 500 == 0) {
            // Qt reads up to 1024 levels.
            const int deep = 508 + roll(8);
            file = QByteArray("{\"tiles\":[").repeated(deep) + "{\"x\":0,\"y\":0,\"width\":1,\"height\":1}" + QByteArray("],\"width\":1,\"height\":1}").repeated(deep);
        } else if (round > 100 && roll(8) == 0) {
            const int at = roll(file.size());
            switch (roll(3)) {
            case 0:
                file.truncate(at);
                break;
            case 1:
                file.remove(at, 1);
                break;
            case 2:
                file[at] = "{}[],:\"0-e.\\x"[roll(13)];
                break;
            }
        }
        Config config;
        // An older version has kept it under another name.
        const QString place = QStringLiteral("Tiling/this-desktop/") + (roll(5) ? screen.uuid() : roll(5) ? Original::generateOutputId(&screen) : Ours::generateOutputId(&screen));
        config.entries[place + QStringLiteral("/tiles")] = file;
        if (roll(2)) {
            config.entries[place + QStringLiteral("/padding")] = QByteArray::number(roll(0.0, 20.0));
        }
        for (const QString &name : {screen.uuid(), Original::generateOutputId(&screen)}) {
            if (roll(8) == 0) {
                config.entries[QStringLiteral("Tiling/this-desktop/") + name + QStringLiteral("/padding")] = QByteArray::number(roll(20));
            }
        }
        if (roll(2)) {
            config.entries[QStringLiteral("Tiling/padding")] = QByteArray::number(roll(30));
        }
        QJsonParseError error;
        QJsonDocument::fromJson(file, &error);
        const bool isBroken = error.error != QJsonParseError::NoError;
        Before a(config);
        After b(config);
        if (!check("what is read", sameTrees(a, b, isBroken), file)) {
            continue; // the same tile can't be split in both
        }
        tiles += b.root.descendants().size();
        withoutTiles += b.root.childCount() == 0;
        broken += isBroken;
        if (roll(2)) {
            const int which = roll(b.root.descendants().size() + 1) - 1, direction = roll(3);
            (which < 0 ? static_cast<Original::CustomTile *>(&a.root) : static_cast<Original::CustomTile *>(a.root.descendants()[which]))->split(Original::Tile::LayoutDirection(direction));
            (which < 0 ? static_cast<Ours::CustomTile *>(&b.root) : static_cast<Ours::CustomTile *>(b.root.descendants()[which]))->split(Ours::Tile::LayoutDirection(direction));
        }
        a.save();
        b.save();
        check("what is written", a.config.entries == b.config.entries, file);
        check("what is read again", [&] { Before c(a.config); After d(b.config); return sameTrees(c, d, false); }(), file);
    }
    printf("300000 files with %lld tiles, %d broken, %d without any tile\n", tiles, broken, withoutTiles);
    for (const auto &[what, times] : found.asKeyValueRange()) {
        printf("%d times %s differs\n", times, what.constData());
    }
}

int main()
{
    files();
    printf("layouts: %d differences\n", differences);
    Config config;
    config.entries[QStringLiteral("Tiling/this-desktop/this-screen/tiles")] =
        R"({"layoutDirection":"horizontal","tiles":[{"width":0.25},{"layoutDirection":"vertical","tiles":[{"height":0.5},{"height":0.5}],"width":0.5},{"width":0.25}]})";
    Before a(config);
    After b(config);
    printTimesHeader();
    printTimes("a layout of six tiles, read", nanoseconds([&] { Before side(config); }), nanoseconds([&] { After side(config); }));
    printTimes("the same, written", nanoseconds([&] { a.save(); }), nanoseconds([&] { b.save(); }));
    return differences != 0;
}
