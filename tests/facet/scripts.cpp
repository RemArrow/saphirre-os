// Asks what scripts get with KWin's original code and with ours: which scripts run, which windows a list has, where the
// picture of a window goes, and what a scripted effect animates. Everything is cut out of the files in scripting and gets
// simple windows and settings, but real objects of a script. See tests/facet/compare.sh and scripts.sh.
//
// Four things differ on purpose, and scripts.sh repairs them in the original too:
// - An animation that leaves its type to the object around it got none at all, and nobody saw anything of it.
// - The object around the animations was one more animation if it said a type but no time, and that one took none.
// - An animation that takes no time, or less, divided by it. Now it takes a millisecond.
// - The picture of a window without a width or a height went to infinity. Now it is empty.
#include <QtCore>
#include <QtGui>
#include <QtQml>
#include <algorithm>
#include <array>
#include <cmath>
#include <optional>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/scripting.h"

namespace Facet = KWin::Facet;
using KWin::RectF;
using KWin::WindowType;
#undef qCDebug
#define qCDebug(...) QNoDebug()

static QStringList calls; // what the code did
static void did(const QString &what) { calls << what; }

struct Window
{
    WindowType type = WindowType::Normal;
    bool client = true, minimized = false;
    QObject *on = nullptr, *screen = nullptr;
    QString activity, names[4];
    RectF frame, visible;
    WindowType windowType() const { return type; }
    bool isClient() const { return client; }
    bool isMinimized() const { return minimized; }
    bool isOnActivity(const QString &which) const { return activity.isEmpty() || activity == which; }
    bool isOnDesktop(QObject *which) const { return !on || on == which; }
    QObject *output() const { return screen; }
    QString caption() const { return names[0]; }
    QString windowRole() const { return names[1]; }
    QString resourceName() const { return names[2]; }
    QString resourceClass() const { return names[3]; }
    RectF frameGeometry() const { return frame; }
    RectF visibleGeometry() const { return visible; }
    bool isDesktop() const, isDock() const, isDialog() const, isNormalWindow() const, isNotification() const, isCriticalNotification() const;
};
#include "scripts-window.inc"

struct Windows : QAbstractListModel
{
    QList<QVariant> all;
    int rowCount(const QModelIndex &) const override { return all.size(); }
    QVariant data(const QModelIndex &index, int) const override { return all[index.row()]; }
};

// The settings and the installed scripts
static QMap<QString, QString> entries;
struct Config
{
    void reparseConfiguration() { did("read again"); }
};
static Config theConfig;
struct KSharedConfig
{
    using Ptr = Config *;
};
struct KConfigGroup
{
    KConfigGroup(Config *, const QString &name) { did(name); }
    QMap<QString, QString> entryMap() const { return entries; }
};
struct KPluginMetaData
{
    QString id, kind;
    bool byDefault;
    QString pluginId() const { return id; }
    bool isEnabledByDefault() const { return byDefault; }
    QString value(const QString &) const { return kind; }
};
static QList<KPluginMetaData> installed;
namespace KPackage
{
struct PackageLoader
{
    static PackageLoader *self() { return nullptr; }
    QList<KPluginMetaData> listPackages(const QString &, const QString &) { return installed; }
};
}
struct Paths
{
    enum { GenericDataLocation };
    static QString locate(int, const QString &path) { return path.contains("gone") ? QString() : "/usr/share/" + path; }
};
#define QStandardPaths Paths
struct Application
{
    Config *config() { return &theConfig; }
};
static Application theApplication;
static Application *kwinApp() { return &theApplication; }
using LoadScriptList = QList<QPair<bool, QPair<QString, QString>>>;

// Any class of Qt's that isn't plain QObject does for the windows of effects.
using EffectWindow = QTimer;
struct GLShader
{
    int number;
    int uniformLocation(const char *name) { return did(QStringLiteral("place of %1").arg(name)), number * 100 + int(qstrlen(name)); }
};
struct ShaderBinder
{
    ShaderBinder(GLShader *shader) { did(QStringLiteral("shader %1").arg(shader->number)); }
    ~ShaderBinder() { did("no shader"); }
};
static struct
{
    bool works = true;
    bool makeOpenGLContextCurrent() { return works; }
} theEffects, *effects = &theEffects;

// The piece cut out of ours packs its numbers in Rust. Its header wants all of KWin, so only this line of it.
namespace KWin::Facet { extern "C" void facet_animation_set_meta(uint32_t &meta, uint32_t kind, uint32_t value); }
#include "scripts-animations.inc"
struct AnimationEffect : QObject, Animations
{
    static QString text(const FPx2 &value) { return value.isValid() ? QStringLiteral("%1 %2").arg(value[0]).arg(value[1]) : QStringLiteral("none"); }
    quint64 begin(const char *what, EffectWindow *window, int attribute, uint meta, std::chrono::milliseconds time, const FPx2 &to, const QEasingCurve &curve, int delay, const FPx2 &from,
                  bool fullScreen, bool keepAlive, GLShader *shader)
    {
        did(QStringLiteral("%1 %2 %3 %4 %5 to %6 curve %7 %8 delay %9").arg(what).arg(window != nullptr).arg(attribute).arg(meta).arg(time.count()).arg(text(to)).arg(int(curve.type())).arg(curve.valueForProgress(0.3)).arg(delay)
            + QStringLiteral(" from %1 %2 %3 %4").arg(text(from)).arg(fullScreen).arg(keepAlive).arg(shader ? shader->number : 0));
        return 0x7ffffffd + calls.size(); // more than fits, sometimes
    }
    quint64 animate(auto... options) { return begin("animate", options...); }
    quint64 set(auto... options) { return begin("set", options...); }
};

#define CLASSES                                                                                                                  \
    struct ScriptedEffect : AnimationEffect                                                                                      \
    {                                                                                                                            \
        enum EasingCurve {                                                                                                       \
            GaussianCurve = 128,                                                                                                 \
        };                                                                                                                       \
        enum class AnimationType {                                                                                               \
            Animate,                                                                                                             \
            Set,                                                                                                                 \
        };                                                                                                                       \
        QJSEngine *m_engine;                                                                                                     \
        bool isThere(EffectWindow *window) const;                                                                                \
        GLShader shaders[2] = {{1}, {2}};                                                                                        \
        GLShader *findShader(uint id) const { return id == 1 || id == 2 ? const_cast<GLShader *>(&shaders[id - 1]) : nullptr; }  \
        bool freezeInTime(quint64 id, qint64 time) { return did(QStringLiteral("freeze %1 at %2").arg(id).arg(time)), true; }    \
        QJSValue animate_helper(const QJSValue &object, AnimationType animationType);                                            \
        quint64 animate(EffectWindow *window, Attribute attribute, int ms, const QJSValue &to, const QJSValue &from = QJSValue(), \
                        uint metaData = 0, int curve = QEasingCurve::Linear, int delay = 0, bool fullScreen = false,             \
                        bool keepAlive = true, uint shaderId = 0);                                                               \
        QJSValue animate(const QJSValue &object);                                                                                \
        quint64 set(EffectWindow *window, Attribute attribute, int ms, const QJSValue &to, const QJSValue &from = QJSValue(),    \
                    uint metaData = 0, int curve = QEasingCurve::Linear, int delay = 0, bool fullScreen = false,                 \
                    bool keepAlive = true, uint shaderId = 0);                                                                   \
        QJSValue set(const QJSValue &object);                                                                                    \
    };                                                                                                                           \
    struct WindowThumbnailItem                                                                                                   \
    {                                                                                                                            \
        Window *m_client = nullptr;                                                                                              \
        QSizeF size;                                                                                                             \
        QRectF boundingRect() const { return QRectF(QPointF(), size); }                                                          \
        RectF paintedRect() const;                                                                                               \
    };                                                                                                                           \
    struct Scripting                                                                                                             \
    {                                                                                                                            \
        QStringList loaded;                                                                                                      \
        bool isScriptLoaded(const QString &name) const { return loaded.contains(name); }                                         \
        bool unloadScript(const QString &name) { return did("unload " + name), loaded.removeOne(name); }                         \
        LoadScriptList queryScriptsToLoad();                                                                                     \
    };

#define FILTER                                                                                       \
    WindowTypes windowType() const;                                                                  \
    WindowTypes windowTypeMask(Window *window) const;                                                \
    bool filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const;                     \
    Windows *m_windowModel = nullptr;                                                                \
    std::optional<QString> m_activity;                                                               \
    QObject *m_output = nullptr, *m_desktop = nullptr;                                               \
    QString m_filter;                                                                                \
    std::optional<WindowTypes> m_windowType;                                                         \
    bool m_showMinimizedWindows = true;

namespace Before
{
CLASSES
struct WindowFilterModel
{
#include "scripts-kinds.inc"
    FILTER
};
#include "scripts-old.inc"
}
namespace After
{
CLASSES
struct WindowFilterModel
{
#include "scripts-kinds.inc"
    FILTER
};
#include "scripts-new.inc"
}

static QMap<QString, int> found; // differences of each kind
static void differ(const char *what, const QString &now, const QString &was)
{
    if (now != was && ++differences && ++found[what] <= 3) {
        printf("%s: '%s' instead of '%s'\n", what, qPrintable(now), qPrintable(was));
    }
}

template<size_t N>
static QString one(const char *const (&of)[N]) { return QString::fromUtf8(of[roll(N)]); }

static void scripts()
{
    int run = 0, unloaded = 0;
    for (int round = 0; round < 100000; ++round) {
        Before::Scripting before;
        After::Scripting after;
        for (int again = 0; again < 3; ++again) {
            installed.clear(), entries.clear();
            for (int i = roll(6); i > 0; --i) {
                installed << KPluginMetaData{one({"tiler", "corners", "gone", "minimize", "Ünsichtbar"}), one({"javascript", "declarativescript", "javascript", "declarativescript", "JavaScript", "python", ""}), bool(roll(2))};
            }
            for (const char *name : {"tiler", "corners", "gone", "minimize", "Ünsichtbar"}) {
                if (roll(3)) {
                    entries[QString::fromUtf8(name) + "Enabled"] = one({"true", "false", "False", "FALSE", "0", "1", "00", "no", "", " false", "falsé", "false\u017f"});
                }
                if (roll(6) == 0) {
                    entries[QString::fromUtf8(name) + "Enabled"] = QString();
                }
            }
            const auto ask = [](auto &scripting) {
                calls.clear();
                for (const auto &[javaScript, script] : scripting.queryScriptsToLoad()) {
                    did(QStringLiteral("load %1 %2 %3").arg(javaScript).arg(script.first, script.second));
                    if (!scripting.loaded.contains(script.second)) {
                        scripting.loaded << script.second;
                    }
                }
                return calls.join(", ");
            };
            const QString was = ask(before), now = ask(after);
            differ("scripts", now, was);
            run += now.count("load /") + now.count("load 0") + now.count("load 1"), unloaded += now.count("unload ");
        }
    }
    printf("300000 times other settings: %d scripts to load, %d to unload\n", run, unloaded);
}

static void windows()
{
    QObject desktops[2], screens[2];
    int seen = 0, asked = 0;
    for (int round = 0; round < 30000; ++round) {
        Windows all;
        QList<Window> windows(12);
        for (Window &window : windows) {
            window.type = WindowType(roll(21) - 2);
            if (roll(2)) {
                window.type = WindowType(std::array{0, 5, 2, 1, 13, 17}[roll(6)]);
            }
            window.client = roll(8), window.minimized = roll(3) == 0;
            window.on = roll(3) ? &desktops[roll(2)] : nullptr, window.screen = roll(8) ? &screens[roll(2)] : nullptr;
            window.activity = one({"", "work", "play"});
            for (QString &name : window.names) {
                name = one({"", "Konsole", "KONSOLE - straße", "dolphin", "Straße", "ΣΊΣΥΦΟΣ"});
            }
            all.all << QVariant::fromValue(&window);
        }
        all.all << QVariant() << QVariant(5) << QVariant::fromValue<Window *>(nullptr);
        Before::WindowFilterModel before;
        After::WindowFilterModel after;
        const auto activity = roll(2) ? std::optional(one({"work", "play", "", "sleep"})) : std::nullopt;
        const auto kinds = roll(2) ? std::optional(roll(64)) : std::nullopt;
        QObject *const desktop = roll(2) ? &desktops[roll(2)] : nullptr, *const screen = roll(3) == 0 ? &screens[roll(2)] : nullptr;
        const QString text = roll(3) == 0 ? one({"kons", "SS", "ß", "σίσυφος", "phin", "x"}) : QString();
        const bool minimized = roll(2), hasModel = roll(50);
        const auto ask = [&](auto &filter) {
            filter.m_windowModel = hasModel ? &all : nullptr, filter.m_activity = activity, filter.m_desktop = desktop, filter.m_output = screen;
            filter.m_filter = text, filter.m_showMinimizedWindows = minimized;
            if (kinds) {
                filter.m_windowType = decltype(filter.windowType())::fromInt(*kinds);
            }
            QString rows;
            for (int row = -1; row <= all.all.size(); ++row) {
                rows += filter.filterAcceptsRow(row, QModelIndex()) ? u'1' : u'0';
            }
            return rows;
        };
        const QString was = ask(before), now = ask(after);
        differ("windows", now, was);
        seen += now.count(u'1'), asked += now.size();
    }
    printf("%d rows of windows, %d of them in the list\n", asked, seen);
}

static bool same(double a, double b) { return std::isnan(a) ? std::isnan(b) : a == b && std::signbit(a) == std::signbit(b); }

static void pictures()
{
    int high = 0;
    for (int round = 0; round < 1000000; ++round) {
        const auto number = [](double most) { return roll(20) == 0 ? 0 : roll(2) ? roll(int(most)) : roll(0.0, most); };
        Window window;
        window.frame = RectF(number(4000) - 1000, number(3000) - 1000, number(3000), number(2000));
        window.visible = roll(4) ? window.frame.adjusted(-number(60), -number(60), number(60), number(60)) : window.frame;
        const QSizeF size(number(1000), number(1000));
        Before::WindowThumbnailItem before{roll(100) ? &window : nullptr, size};
        After::WindowThumbnailItem after{before.m_client, size};
        const RectF was = before.paintedRect(), now = after.paintedRect();
        if (!(same(was.left(), now.left()) && same(was.top(), now.top()) && same(was.right(), now.right()) && same(was.bottom(), now.bottom()))) {
            differ("picture", QStringLiteral("%1 %2 %3 %4").arg(now.left(), 0, 'g', 17).arg(now.top(), 0, 'g', 17).arg(now.right(), 0, 'g', 17).arg(now.bottom(), 0, 'g', 17),
                   QStringLiteral("%1 %2 %3 %4 ").arg(was.left(), 0, 'g', 17).arg(was.top(), 0, 'g', 17).arg(was.right(), 0, 'g', 17).arg(was.bottom(), 0, 'g', 17));
        }
        high += now.top() == 0;
    }
    printf("1000000 pictures of windows, %d as high as their item\n", high);
}

// What a script may write for a property, sometimes with something that isn't meant for it
static QString property(const char *name, const QString &value)
{
    return QStringLiteral("%1: %2, ").arg(QLatin1StringView(name), roll(12) ? value : one({"null", "undefined", "'5'", "NaN", "-1", "1e20", "4294967295", "2.7", "true", "{}", "[]"}));
}
static QString target() { return roll(2) ? QString::number(roll(-2.0, 2.0)) : QStringLiteral("{%1%2}").arg(property("value1", QString::number(roll(500))), property("value2", QString::number(roll(5))));  }
static QString animation(int often)
{
    QString text;
    const auto maybe = [&](const char *name, const QString &value) { text += roll(10) < often ? property(name, value) : QString(); };
    maybe("duration", QString::number(roll(1000)));
    maybe("type", QString::number(roll(4) ? roll(13) : 12));
    maybe("to", target()), maybe("from", target());
    maybe("delay", QString::number(roll(300)));
    maybe("curve", QString::number(roll(4) ? roll(50) : 128));
    maybe("fullScreen", roll(2) ? "true" : "false"), maybe("keepAlive", roll(2) ? "true" : "false");
    maybe("frozenTime", QString::number(roll(100) - 10));
    maybe("fragmentShader", QString::number(roll(4)));
    maybe("uniform", "'amount'");
    if (roll(2)) {
        for (const char *name : {"sourceAnchor", "targetAnchor", "relativeSourceX", "relativeSourceY", "relativeTargetX", "relativeTargetY", "axis"}) {
            maybe(name, QString::number(roll(roll(2) ? 2 : 32)));
        }
    }
    return text;
}

static void animations()
{
    QJSEngine engine;
    EffectWindow window;
    QObject other;
    for (QObject *object : std::initializer_list<QObject *>{&window, &other}) {
        QJSEngine::setObjectOwnership(object, QJSEngine::CppOwnership);
    }
    engine.globalObject().setProperty("w", engine.newQObject(&window));
    engine.globalObject().setProperty("other", engine.newQObject(&other));
    Before::ScriptedEffect before;
    After::ScriptedEffect after;
    before.m_engine = after.m_engine = &engine;
    int begun = 0;
    QMap<QString, int> errors;
    for (int round = 0; round < 200000; ++round) {
        QString text = "({" + (roll(30) ? QStringLiteral("window: w, ") : one({"window: other, ", "window: 5, ", ""})) + animation(roll(11));
        if (roll(4)) {
            text += "animations: ";
            if (roll(30)) {
                const int often = 3 + roll(8);
                text += u'[';
                for (int i = roll(4); i > 0; --i) {
                    text += roll(20) ? "{" + animation(often) + "}, " : one({"5, ", "null, ", "'x', "});
                }
                text += u']';
            } else {
                text += one({"5", "{}", "null", "undefined"});
            }
        }
        const QJSValue object = engine.evaluate(text + "})");
        if (object.isError()) {
            printf("not a script: %s\n", qPrintable(text)), ++differences;
            return;
        }
        effects->works = roll(10);
        const bool set = roll(2);
        const auto ask = [&](auto &effect) {
            calls.clear();
            const QJSValue result = set ? effect.set(object) : effect.animate(object);
            const QString error = engine.hasError() ? engine.catchError().toString() : QString();
            return QStringList{result.isUndefined() ? "nothing" : "[" + result.toString() + "]", error, calls.join("\n  ")};
        };
        const QStringList was = ask(before), now = ask(after);
        differ("animations", now.join("\n  "), was.join("\n  "));
        begun += calls.filter(QRegularExpression("^(set|animate) ")).size(), ++errors[now[1]];
    }
    printf("200000 objects of scripts: %d animations\n", begun);
    for (const auto &[error, times] : errors.asKeyValueRange()) {
        printf("  %6d %s\n", times, error.isEmpty() ? "fine" : qPrintable(error));
    }

    const QJSValue object = engine.evaluate("({window: w, duration: 200, animations: [{type: 0, from: 0, to: 1}, {type: 3, curve: 5, to: {value1: 1, value2: 2}}]})");
    printTimesHeader();
    printTimes("two animations", nanoseconds([&] { calls.clear(), before.animate(object); }), nanoseconds([&] { calls.clear(), after.animate(object); }));
}

static void times()
{
    Window window;
    window.names[0] = "Konsole", window.names[3] = "org.kde.konsole";
    window.frame = RectF(100, 100, 800, 600), window.visible = RectF(80, 90, 840, 640);
    Windows all;
    all.all << QVariant::fromValue(&window);
    Before::WindowFilterModel before;
    After::WindowFilterModel after;
    before.m_windowModel = after.m_windowModel = &all;
    const auto accepts = [](auto &filter) { return nanoseconds([&] { keep(filter.filterAcceptsRow(0, QModelIndex())); }); };
    printTimes("a window in a list", accepts(before), accepts(after));
    before.m_filter = after.m_filter = "kde";
    printTimes("a window with a name", accepts(before), accepts(after));
    Before::WindowThumbnailItem oldItem{&window, QSizeF(300, 200)};
    After::WindowThumbnailItem newItem{&window, QSizeF(300, 200)};
    printTimes("a picture", nanoseconds([&] { keep(oldItem.paintedRect()); }), nanoseconds([&] { keep(newItem.paintedRect()); }));
}

int main(int argc, char **argv)
{
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &) { }); // about curves that need more than a number
    QCoreApplication application(argc, argv);
    scripts();
    windows();
    pictures();
    animations();
    times();
    for (const auto &[what, times] : found.asKeyValueRange()) {
        printf("%d %s differ\n", times, qPrintable(what));
    }
    printf("%d differ\n", differences);
    return differences != 0;
}
