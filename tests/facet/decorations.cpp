// Reads the settings about the frames of windows and their colors, and changes them while frames are there, with KWin's
// original code and with ours. Both are cut out of the files in decorations and get simple settings and plugins.
// See tests/facet/compare.sh.
#include <QtCore>
#include <QtGui>
#include <array>
#include <kdecoration3/decorationdefines.h>

#include "compare.h"
#include "facet/decoration.h"

namespace Facet = KWin::Facet;
#undef qCDebug
#undef qCWarning
#define qCDebug(...) QNoDebug()
#define qCWarning(...) QNoDebug()

static QStringList calls; // what the code did
static void did(const QString &what) { calls << what; }

// All settings, as they are in the file
static QMap<QString, QVariant> entries;
struct KConfigGroup
{
    struct Config *config = nullptr;
    QString name;
    KConfigGroup(Config *config, const QString &name)
        : config(config)
        , name(name)
    {
    }
    template<typename T>
    T readEntry(const char *key, const T &without) const
    {
        const auto found = entries.constFind(name + u'/' + QLatin1StringView(key));
        return found == entries.constEnd() ? without : found->value<T>();
    }
    QString readEntry(const char *key) const { return readEntry(key, QString()); }
    void writeEntry(const char *key, const char *value) { entries[name + u'/' + QLatin1StringView(key)] = QString::fromLatin1(value); }
    bool exists() const { return entries.contains(name); }
};
struct Config
{
    KConfigGroup group(const QString &name) { return KConfigGroup(this, name); }
    void sync() { did("sync"); }
};
struct KSharedConfig
{
    using Ptr = Config *;
};
static Config theConfig;

// Everything around, once
struct Around
{
    QString recommended;
    QFont title;
    Config *config() { return &theConfig; }
    Around *decorationBridge() { return this; }
    Around *decorationManager() { return this; }
    Around *applicationMenu() { return this; }
    void setViewEnabled(bool on) { did(QStringLiteral("menu %1").arg(on)); }
    QString recommendedBorderSize() const { return recommended; }
    void setDefaultMode(int mode) { did(QStringLiteral("mode %1").arg(mode)); }
    void forEachWindow(auto what) { what(this); }
    void invalidateDecoration() { did("new frames"); }
    static Around *self();
};
static Around around;
Around *Around::self() { return &around; }
using Workspace = Around;
using Window = Around;
static Around *kwinApp() { return &around; }
static Around *waylandServer() { return &around; }
struct ServerSideDecorationManagerInterface
{
    enum Mode {
        None,
        Client,
        Server,
    };
};
#define QFontDatabase Fonts
struct Fonts
{
    enum { TitleFont };
    static QFont systemFont(int) { return around.title; }
};

namespace KDecoration3
{
struct DecorationSettings
{
    DecorationSettings() = default;
    DecorationSettings(void *) { did("settings"); }
    static QString text(const QList<DecorationButtonType> &list)
    {
        QStringList all;
        for (auto one : list) {
            all << QString::number(int(one));
        }
        return all.join(u' ');
    }
    void decorationButtonsLeftChanged(const QList<DecorationButtonType> &list) { did("left " + text(list)); }
    void decorationButtonsRightChanged(const QList<DecorationButtonType> &list) { did("right " + text(list)); }
    void closeOnDoubleClickOnMenuChanged(bool on) { did(QStringLiteral("double click %1").arg(on)); }
    void alwaysShowExcludeFromCaptureChanged(bool on) { did(QStringLiteral("capture %1").arg(on)); }
    void borderSizeChanged(KDecoration3::BorderSize size) { did(QStringLiteral("borders %1").arg(int(size))); }
    void fontChanged(const QFont &font) { did("font " + font.toString()); }
    void reconfigured() { did("done"); }
};
}
static KDecoration3::DecorationSettings theSignals;

// Which plugins there are, and whether they work
struct KPluginMetaData
{
    QString id;
    static KPluginMetaData findPluginById(const QString &place, const QString &id) { return did(place + " has " + id), KPluginMetaData{id}; }
    bool isValid() const { return !id.contains("missing") && !id.isEmpty() && !entries.contains("no " + id); }
    QString fileName() const { return id; }
    QJsonObject rawData() const { return entries.value("metadata " + id).toJsonObject(); }
};
struct KPluginFactory
{
    QString id;
    struct Result
    {
        KPluginFactory *plugin;
        QString errorText;
        explicit operator bool() const { return plugin; }
    };
    static Result loadFactory(const KPluginMetaData &data) { return {data.id.contains("broken") ? nullptr : new KPluginFactory{data.id}, QString()}; }
};
namespace KDecoration3
{
enum class Style {
    Titled,
    Shadow,
};
}

struct KColorScheme
{
    enum ColorSet {
        View,
        Window,
        Header,
    };
    enum ForegroundRole {
        NormalText,
        NegativeText,
    };
    int number = 0;
    KColorScheme() = default;
    KColorScheme(QPalette::ColorGroup group, ColorSet set, Config *) : number(int(group) * 16 + int(set) * 4) {}
    struct Brush
    {
        int number;
        QColor color() const { return QColor(number, entries.value("palette").toInt(), 1); }
    };
    Brush background() const { return {number}; }
    Brush foreground(ForegroundRole role = NormalText) const { return {number + 1 + int(role)}; }
    static bool isColorSetSupported(Config *, ColorSet set) { return entries.value("header").toBool() && set == Header; }
    static QPalette createApplicationPalette(Config *)
    {
        QPalette palette;
        const int seed = entries.value("palette").toInt();
        palette.setColor(QPalette::Active, QPalette::Window, QColor(seed, 1, 0));
        palette.setColor(QPalette::Active, QPalette::Highlight, QColor(seed, 2, 0));
        palette.setColor(QPalette::Active, QPalette::HighlightedText, QColor(seed, 3, 0));
        return palette;
    }
};

#define CLASSES                                                                                                          \
    struct SettingsImpl                                                                                                  \
    {                                                                                                                    \
        QList<KDecoration3::DecorationButtonType> m_leftButtons, m_rightButtons;                                         \
        KDecoration3::BorderSize m_borderSize = KDecoration3::BorderSize::Normal;                                        \
        bool m_autoBorderSize = true, m_closeDoubleClickMenu = false, m_alwaysShowExcludeFromCapture = false;            \
        QFont m_font;                                                                                                    \
        KDecoration3::DecorationSettings *decorationSettings() { return &theSignals; }                                   \
        void readSettings();                                                                                             \
        QList<KDecoration3::DecorationButtonType> readDecorationButtons(const KConfigGroup &config, const char *key,     \
                                                                        const QList<KDecoration3::DecorationButtonType> &defaultValue) const; \
    };                                                                                                                   \
    struct DecorationBridge                                                                                              \
    {                                                                                                                    \
        std::unique_ptr<KPluginFactory> m_factory;                                                                       \
        bool m_showToolTips = false, m_noPlugin = false;                                                                 \
        QString m_recommendedBorderSize, m_plugin, m_defaultTheme, m_theme;                                              \
        QSet<KDecoration3::Style> m_supportedStyles;                                                                     \
        std::shared_ptr<KDecoration3::DecorationSettings> m_settings;                                                    \
        void metaDataLoaded() { did("metadata"); }                                                                       \
        QString readPlugin();                                                                                            \
        QString readTheme() const;                                                                                       \
        void readDecorationOptions();                                                                                    \
        void init();                                                                                                     \
        bool initPlugin(const QString &pluginId);                                                                        \
        void reconfigure();                                                                                              \
        void loadMetaData(const QJsonObject &object);                                                                    \
        void findTheme(const QVariantMap &map);                                                                          \
        QString now() const                                                                                              \
        {                                                                                                                \
            return QStringList{m_factory ? m_factory->id : QString(), m_plugin, m_theme, m_defaultTheme, m_recommendedBorderSize, QString::number(m_noPlugin), \
                               QString::number(m_showToolTips), QString::number(m_supportedStyles.contains(KDecoration3::Style::Shadow)), QString::number(bool(m_settings))} \
                .join(u'|');                                                                                             \
        }                                                                                                                \
    };

namespace Before
{
CLASSES
struct DecorationPalette
{
    QColor color(KDecoration3::ColorGroup group, KDecoration3::ColorRole role) const;
    void update();
    void changed() { did("changed"); }
#include "palette-old.inc"
};
#include "decorations-old.inc"
}
namespace After
{
CLASSES
struct DecorationPalette
{
    QColor color(KDecoration3::ColorGroup group, KDecoration3::ColorRole role) const;
    void update();
    void changed() { did("changed"); }
#include "palette-new.inc"
};
#include "decorations-new.inc"
}

static QMap<QString, int> found; // differences of each kind
static void compare(const char *what, auto &before, auto &after, auto work)
{
    calls.clear(), work(before);
    const auto was = calls;
    calls.clear(), work(after);
    if (was != calls && ++differences && ++found[what] <= 3) {
        printf("%s: '%s' instead of '%s'\n", what, qPrintable(calls.join(", ")), qPrintable(was.join(", ")));
    }
}

static QString one(std::initializer_list<const char *> of) { return QString::fromLatin1(of.begin()[roll(of.size())]); }
// Sets it, or takes it out of the file.
static void maybe(const QString &name, const QVariant &value)
{
    roll(4) ? void(entries[name] = value) : void(entries.remove(name));
}

static void settings()
{
    QMap<QString, int> what;
    for (int round = 0; round < 20000; ++round) {
        entries.clear();
        Before::SettingsImpl before;
        After::SettingsImpl after;
        for (int again = 0; again < 10; ++again) {
            const QString group = QStringLiteral("org.kde.kdecoration2/");
            for (const char *side : {"ButtonsOnLeft", "ButtonsOnRight"}) {
                QString letters;
                for (int i = roll(9); i > 0; --i) {
                    letters += roll(8) ? QChar(u"MNSHIAXFBE_"[roll(11)]) : QChar(std::array{0x20, 0x4c, 0x6d, 0xc4, 0, 0xd83d}[roll(6)]);
                }
                maybe(group + QLatin1StringView(side), letters);
            }
            maybe(group + "CloseOnDoubleClickOnMenu", bool(roll(2)));
            maybe(group + "AlwaysShowExcludeFromCapture", bool(roll(2)));
            maybe(group + "BorderSizeAuto", bool(roll(2)));
            const auto size = [] { return one({"None", "NoSides", "Tiny", "Normal", "Large", "VeryLarge", "Huge", "VeryHuge", "Oversized", "", "tiny", "Tiny ", "5"}); };
            maybe(group + "BorderSize", size());
            around.recommended = roll(3) ? size() : QString();
            around.title = QFont(one({"Noto Sans", "Hack"}), 9 + roll(2));
            compare("settings", before, after, [](auto &side) { side.readSettings(); });
            for (const QString &call : std::as_const(calls)) {
                ++what[call.section(u' ', 0, 0)];
            }
        }
    }
    printf("200000 times new settings:");
    for (const auto &[name, times] : what.asKeyValueRange()) {
        printf(" %d %s,", times, qPrintable(name));
    }
    printf("\n");
}

static void plugins()
{
    int frames = 0, off = 0;
    for (int round = 0; round < 100000; ++round) {
        entries.clear();
        for (const char *id : {"one", "two", "org.kde.breeze", "org.kde.kwin.aurorae", "org.kde.kwin.aurorae.v2"}) {
            QJsonObject about;
            if (roll(2)) {
                about["themes"] = roll(4) ? QJsonValue(bool(roll(3))) : QJsonValue("yes");
            }
            if (roll(2)) {
                about["defaultTheme"] = one({"first", "second", ""});
            }
            if (roll(2)) {
                about["recommendedBorderSize"] = one({"None", "Tiny"});
            }
            if (roll(2)) {
                about["styles"] = QJsonArray{one({"titled", "shadow", "round"}), one({"titled", "shadow"})};
            }
            if (roll(6) == 0) {
                entries["no " + QLatin1StringView(id)] = true; // it isn't installed
            }
            entries["metadata " + QLatin1StringView(id)] = roll(6) ? QJsonObject{{"org.kde.kdecoration3", about}} : QJsonObject();
        }
        const auto change = [] {
            const QString group = QStringLiteral("org.kde.kdecoration2/");
            if (roll(2)) {
                maybe(group + "library", one({"one", "two", "missing", "broken", "org.kde.breeze", "org.kde.kwin.aurorae"}));
            }
            if (roll(2)) {
                maybe(group + "theme", one({"first", "second", "third", "", "__aurorae__svg__x"}));
            }
            maybe(group + "NoPlugin", roll(3) == 0);
            maybe(group + "ShowToolTips", bool(roll(2)));
        };
        change();
        const auto file = entries;
        Before::DecorationBridge before;
        After::DecorationBridge after;
        const auto start = [&](auto &side) { side.readDecorationOptions(), side.init(), did(side.now()); };
        compare("start", before, after, start);
        for (int again = 0; again < 8; ++again) {
            change();
            compare("other settings", before, after, [](auto &side) { side.reconfigure(), did(side.now()); });
            frames += calls.contains("new frames"), off += after.m_noPlugin;
        }
    }
    printf("800000 times other frames: %d times new ones, %d times none at all\n", frames, off);
}

static void support()
{
    for (int round = 0; round < 20000; ++round) {
        QList<KDecoration3::DecorationButtonType> buttons;
        for (int i = roll(6); i > 0; --i) {
            buttons << KDecoration3::DecorationButtonType(roll(13));
        }
        for (const QVariant &value : {QVariant::fromValue(buttons), QVariant::fromValue(KDecoration3::BorderSize(roll(9))), QVariant(roll(100)), QVariant(bool(roll(2))), QVariant(QStringLiteral("text"))}) {
            compare("support information", Before::settingsProperty, After::settingsProperty, [&](auto &text) { did(text(value)); });
        }
    }
}

static void colors()
{
    int old = 0, quiet = 0;
    for (int round = 0; round < 20000; ++round) {
        Before::DecorationPalette before;
        After::DecorationPalette after;
        for (int again = 0; again < 10; ++again) {
            entries.clear();
            entries["palette"] = roll(256), entries["header"] = roll(3) == 0;
            if (roll(3)) {
                entries["WM"] = true;
            }
            for (const char *key : {"WM/frame", "WM/inactiveFrame", "WM/activeBackground", "WM/inactiveBackground", "WM/activeForeground", "WM/inactiveForeground", "Colors:Window/ForegroundNegative"}) {
                if (roll(2)) {
                    entries[QLatin1StringView(key)] = roll(10) ? QColor(roll(256), roll(256), roll(256), roll(256)) : QColor();
                }
            }
            compare("colors", before, after, [](auto &side) {
                side.m_colorSchemeConfig = &theConfig;
                side.update();
                for (int group = 0; group < 4; ++group) {
                    for (int role = 0; role < 4; ++role) {
                        const QColor color = side.color(KDecoration3::ColorGroup(group), KDecoration3::ColorRole(role));
                        did(color.isValid() ? color.name(QColor::HexArgb) : "none");
                    }
                }
            });
            old += !entries["header"].toBool() && entries.contains("WM"), quiet += !calls.contains("changed");
        }
    }
    printf("200000 color schemes: %d with old names, %d nobody hears about\n", old, quiet);
}

int main()
{
    settings();
    plugins();
    support();
    colors();
    for (const auto &[what, times] : found.asKeyValueRange()) {
        printf("%d %s differ\n", times, qPrintable(what));
    }
    printf("%d differ\n\n", differences);

    printTimesHeader();
    entries.clear();
    entries["header"] = true;
    Before::SettingsImpl before;
    After::SettingsImpl after;
    printTimes("reading the settings", nanoseconds([&] { calls.clear(), before.readSettings(); }), nanoseconds([&] { calls.clear(), after.readSettings(); }));
    Before::DecorationPalette oldColors;
    After::DecorationPalette newColors;
    oldColors.m_colorSchemeConfig = newColors.m_colorSchemeConfig = &theConfig;
    oldColors.update(), newColors.update();
    int i = 0;
    const auto ask = [&](auto &side) { keep(side.color(KDecoration3::ColorGroup(i % 3), KDecoration3::ColorRole(i / 3 % 3))), ++i; };
    printTimes("a color", nanoseconds([&] { ask(oldColors); }), nanoseconds([&] { ask(newColors); }));
    return differences != 0;
}
