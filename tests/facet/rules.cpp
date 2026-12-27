// Lets KWin's original rules and ours decide about the same made-up windows. Both are cut out of rules.h and rules.cpp, once
// as the compositor uses them and once as the settings module does. See tests/facet/compare.sh.
//
// The original never writes what a rule says about tearing and about being left out of pictures, so that a rule that ends
// takes them along. Ours writes both, and so does the original here.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/rules.h"
#include "utils/common.h"

namespace KWin
{
#include "rules-types.inc"
struct NET
{
    static constexpr uint AllTypesMask = 0xffffffff;
};

// Everything that a rule can decide, with its kind of value and its names in the settings.
#define DECISIONS(X)                                                                                                                    \
    X(PlacementPolicy, placement, Placement) X(QSize, minsize, Minsize) X(QSize, maxsize, Maxsize) X(int, opacityactive, Opacityactive) \
    X(int, opacityinactive, Opacityinactive) X(QString, decocolor, Decocolor) X(int, fsplevel, Fsplevel) X(int, fpplevel, Fpplevel)     \
    X(bool, acceptfocus, Acceptfocus) X(bool, closeable, Closeable) X(bool, disableglobalshortcuts, Disableglobalshortcuts)             \
    X(Layer, layer, Layer) X(bool, adaptivesync, Adaptivesync) X(bool, tearing, Tearing) X(QPoint, position, Position)                  \
    X(QSize, size, Size) X(bool, ignoregeometry, Ignoregeometry) X(QStringList, desktops, Desktops) X(int, screen, Screen)              \
    X(QStringList, activity, Activity) X(bool, maximizevert, Maximizevert) X(bool, maximizehoriz, Maximizehoriz)                        \
    X(bool, minimize, Minimize) X(bool, skiptaskbar, Skiptaskbar) X(bool, skippager, Skippager) X(bool, skipswitcher, Skipswitcher)     \
    X(bool, above, Above) X(bool, below, Below) X(bool, fullscreen, Fullscreen) X(DecorationPolicy, decorationpolicy, Decorationpolicy) \
    X(QString, shortcut, Shortcut) X(QString, desktopfile, Desktopfile) X(bool, excludefromcapture, Excludefromcapture)
#define TEXTS_OF_RULES(X) X(wmclass, Wmclass) X(windowrole, Windowrole) X(title, Title) X(clientmachine, Clientmachine) X(tag, Tag)

// The settings of one rule. They remember what somebody has set, because only that gets into the file.
struct RuleSettings
{
#define VALUE(type, var, Name)             \
    type the_##var = {};                   \
    type var() const { return the_##var; } \
    void set##Name(const type &value) { the_##var = value, written[QStringLiteral(#Name)] = true; }
    VALUE(QString, description, Description)
    VALUE(QString, descriptionLegacy, DescriptionLegacy)
    VALUE(bool, enabled, Enabled)
    VALUE(bool, wmclasscomplete, Wmclasscomplete)
    VALUE(bool, hastransientparent, Hastransientparent)
    VALUE(int, hastransientparentmatch, Hastransientparentmatch)
    VALUE(uint, types, Types)
#define X(var, Name) VALUE(QString, var, Name) VALUE(int, var##match, Name##match)
    TEXTS_OF_RULES(X)
#undef X
#define X(type, var, Name) VALUE(type, var, Name) VALUE(int, var##rule, Name##rule)
    DECISIONS(X)
#undef X
    QString group;
    QString currentGroup() const { return group; }
    void setDefaults() { *this = RuleSettings(), written["Defaults"] = true; }
    QMap<QString, bool> written;
    bool operator==(const RuleSettings &) const = default;
};

struct LogicalOutput
{
    RectF geometry;
    RectF geometryF() const { return geometry; }
};
static LogicalOutput screens[3]{{RectF(0, 0, 100, 100)}, {RectF(100, 0, 100, 100)}, {RectF(0, 100, 50, 50)}};

struct VirtualDesktop
{
};
struct VirtualDesktopManager
{
    VirtualDesktop desktops[3];
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager manager;
        return &manager;
    }
    VirtualDesktop *desktopForId(const QString &id) { return id == "one" ? &desktops[0] : id == "two" ? &desktops[1] : id == "three" ? &desktops[2] : nullptr; }
};

struct Workspace
{
    int saves = 0;
    QList<LogicalOutput *> order{&screens[1], &screens[0], &screens[2]};
    QList<LogicalOutput *> outputs() const { return order; }
    QList<LogicalOutput *> outputOrder() const { return order; }
    Workspace *rulebook() { return this; }
    void requestDiskStorage() { ++saves; }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }

struct ClientMachine
{
    QString name;
    bool local;
    QString hostName() const { return name; }
    bool isLocal() const { return local; }
};

struct Window
{
#define VALUE_OF_WINDOW(type, var) \
    type the_##var = {};           \
    type var() const { return the_##var; }
    VALUE_OF_WINDOW(bool, isFullScreen)
    VALUE_OF_WINDOW(QPointF, pos)
    VALUE_OF_WINDOW(QSizeF, size)
    VALUE_OF_WINDOW(MaximizeMode, maximizeMode)
    VALUE_OF_WINDOW(QStringList, desktopIds)
    VALUE_OF_WINDOW(LogicalOutput *, output)
    VALUE_OF_WINDOW(QStringList, activities)
    VALUE_OF_WINDOW(bool, isMinimized)
    VALUE_OF_WINDOW(bool, skipTaskbar)
    VALUE_OF_WINDOW(bool, skipPager)
    VALUE_OF_WINDOW(bool, skipSwitcher)
    VALUE_OF_WINDOW(bool, keepAbove)
    VALUE_OF_WINDOW(bool, keepBelow)
    VALUE_OF_WINDOW(DecorationPolicy, decorationPolicy)
    VALUE_OF_WINDOW(QString, desktopFileName)
    VALUE_OF_WINDOW(WindowType, windowType)
    VALUE_OF_WINDOW(QString, resourceName)
    VALUE_OF_WINDOW(QString, resourceClass)
    VALUE_OF_WINDOW(QString, windowRole)
    VALUE_OF_WINDOW(QString, captionNormal)
    VALUE_OF_WINDOW(QString, tag)
    VALUE_OF_WINDOW(const Window *, transientFor)
    ClientMachine machine;
    const ClientMachine *clientMachine() const { return &machine; }
    void captionNormalChanged() { }
    void evaluateWindowRules() { }
    mutable bool watched = false;
};
}

using namespace KWin;

// Somebody wants to know when the title changes.
struct Watching
{
    static void connect(const Window *window, auto, const Window *, auto, Qt::ConnectionType type) { window->watched = type == Qt::UniqueConnection; }
};
#define QObject Watching
namespace Original
{
class Rules;
#include "rules-old.inc"
}
namespace Ours
{
namespace Facet = KWin::Facet;
class Rules;
#include "rules-new.inc"
}
#define KCMRULES
namespace OriginalSettings
{
class Rules;
#include "rules-old.inc"
}
#undef TEXTS
#undef SUBJECTS
namespace OurSettings
{
namespace Facet = KWin::Facet;
class Rules;
#include "rules-new.inc"
}
#undef QObject

// Some value, mostly one that makes sense.
template<typename T>
static T some()
{
    static const QStringList texts{"", "mail", "org.kde.mail", "mail org.kde.mail", "MAIL", "il or", "localhost", "LocalHost", "box", "Inbox (3)", "^mail$", "m.*l$", "[", "Почта", "\u0130box", "one"};
    if constexpr (std::is_same_v<T, bool>) {
        return roll(2);
    } else if constexpr (std::is_same_v<T, QString>) {
        return texts[roll(texts.size())];
    } else if constexpr (std::is_same_v<T, QStringList>) {
        return QStringList{"one", "two", "three", "gone"}.mid(roll(4), roll(4));
    } else if constexpr (std::is_same_v<T, QSize>) {
        return roll(3) ? QSize(roll(500), 1 + roll(500)) : QSize(roll(3) - 1, roll(3) - 1);
    } else if constexpr (std::is_same_v<T, QPoint>) {
        return roll(8) ? QPoint(roll(300) - 50, roll(200) - 50) : invalidPoint;
    } else if constexpr (std::is_same_v<T, int>) {
        return roll(110) - 5;
    } else {
        return T(roll(4)); // some enum
    }
}
static int someStrength() { return roll(3) ? roll(7) : roll(20) ? 0 : (int[]){7, 99, 256, -1}[roll(4)]; }

static RuleSettings someRule(int id)
{
    RuleSettings rule;
    rule.group = QString::number(id);
    rule.the_enabled = roll(12);
    rule.the_description = some<QString>(), rule.the_descriptionLegacy = some<QString>();
    rule.the_wmclasscomplete = roll(2), rule.the_hastransientparent = roll(2), rule.the_hastransientparentmatch = roll(8) ? 0 : roll(4) - 1;
    rule.the_types = roll(3) ? 0xffffffff : dice() | dice();
#define X(var, Name) rule.the_##var = some<QString>(), rule.the_##var##match = roll(3) ? 0 : roll(20) ? roll(4) : (int[]){4, -1}[roll(2)];
    TEXTS_OF_RULES(X)
#undef X
    const bool busy = roll(4);
#define X(type, var, Name) rule.the_##var = some<type>(), rule.the_##var##rule = busy || roll(20) == 0 ? someStrength() : 0;
    DECISIONS(X)
#undef X
    rule.the_decocolor = QStringList{"", "Dark", "Light", "Gone"}[roll(4)];
    rule.the_fsplevel = roll(7) - 1, rule.the_fpplevel = roll(7) - 1, rule.the_layer = Layer(roll(11) - 1), rule.the_screen = roll(5) - 1;
    return rule;
}

static Window someWindow()
{
    static const Window parent{};
    Window window;
    window.the_isFullScreen = roll(6) == 0;
    window.the_pos = QPointF(roll(-300., 300.), roll(-300., 300.)), window.the_size = QSizeF(roll(0., 900.), roll(0., 900.));
    window.the_maximizeMode = MaximizeMode(roll(4)), window.the_desktopIds = some<QStringList>(), window.the_activities = some<QStringList>();
    window.the_output = roll(5) ? &screens[roll(3)] : nullptr;
    window.the_isMinimized = roll(2), window.the_skipTaskbar = roll(2), window.the_skipPager = roll(2), window.the_skipSwitcher = roll(2);
    window.the_keepAbove = roll(2), window.the_keepBelow = roll(2), window.the_decorationPolicy = DecorationPolicy(roll(3)), window.the_desktopFileName = some<QString>();
    window.the_windowType = WindowType(roll(3) ? 0 : roll(23) - 2);
    window.the_resourceName = some<QString>(), window.the_resourceClass = some<QString>(), window.the_windowRole = some<QString>();
    window.the_captionNormal = some<QString>(), window.the_tag = some<QString>(), window.the_transientFor = roll(2) ? &parent : nullptr;
    window.machine = {some<QString>(), roll(2) == 0};
    return window;
}

static void same(const char *what, const auto &original, const auto &ours)
{
    if (!(original == ours) && ++differences <= 12) {
        if constexpr (std::is_enum_v<std::remove_cvref_t<decltype(ours)>>) {
            qWarning() << what << int(original) << int(ours);
        } else {
            qWarning() << what << original << ours;
        }
    }
}
static void same(const char *what, const RuleSettings &original, const RuleSettings &ours)
{
    if (original == ours) {
        return;
    }
#define X(type, var, Name) if (original.the_##var != ours.the_##var || original.the_##var##rule != ours.the_##var##rule) { same(what, QStringLiteral(#var), QStringLiteral("something else")); }
    DECISIONS(X)
#undef X
    same(what, original.written.keys(), ours.written.keys());
    ++differences;
}

template<typename Rules>
static RuleSettings saved(const Rules &rule)
{
    RuleSettings settings;
    rule.write(&settings);
    return settings;
}

static long applied = 0;
template<typename T>
static void sameDecision(const char *what, const T &before, const T &original, const T &ours)
{
    same(what, original, ours);
    applied += !(before == original);
}

static void decide(const Original::WindowRules &original, const Ours::WindowRules &ours)
{
#define X(Function, type, ...)                                                                                                                         \
    {                                                                                                                                                  \
        const auto before = static_cast<type>(__VA_ARGS__);                                                                                            \
        sameDecision(#Function, before, static_cast<type>(original.check##Function(before, isNew)), static_cast<type>(ours.check##Function(before, isNew))); \
    }
#define FORCED(Function, type, ...)                                                                                                            \
    {                                                                                                                                          \
        const auto before = static_cast<type>(__VA_ARGS__);                                                                                    \
        sameDecision(#Function, before, static_cast<type>(original.check##Function(before)), static_cast<type>(ours.check##Function(before))); \
    }
    const bool isNew = roll(2);
    FORCED(Placement, PlacementPolicy, PlacementPolicy(roll(10)))
    FORCED(MinSize, QSizeF, QSizeF(some<QSize>()))
    FORCED(MaxSize, QSizeF, QSizeF(some<QSize>()))
    FORCED(OpacityActive, qreal, roll(0., 1.))
    FORCED(OpacityInactive, qreal, roll(0., 1.))
    FORCED(DecoColor, QString, some<QString>())
    FORCED(FSP, FocusStealingPreventionLevel, FocusStealingPreventionLevel(roll(5)))
    FORCED(FPP, FocusStealingPreventionLevel, FocusStealingPreventionLevel(roll(5)))
    FORCED(AcceptFocus, bool, some<bool>())
    FORCED(Closeable, bool, some<bool>())
    FORCED(DisableGlobalShortcuts, bool, some<bool>())
    FORCED(Layer, KWin::Layer, KWin::Layer(roll(10)))
    FORCED(AdaptiveSync, bool, some<bool>())
    FORCED(Tearing, bool, some<bool>())
    X(Position, QPointF, QPointF(some<QPoint>()))
    X(Size, QSizeF, QSizeF(some<QSize>()))
    X(Geometry, RectF, RectF(QPointF(some<QPoint>()), QSizeF(some<QSize>())))
    X(GeometrySafe, RectF, RectF(QPointF(some<QPoint>()), QSizeF(some<QSize>())))
    X(IgnoreGeometry, bool, some<bool>())
    X(Desktops, QList<VirtualDesktop *>, QList<VirtualDesktop *>(roll(3), VirtualDesktopManager::self()->desktopForId("two")))
    X(Output, LogicalOutput *, roll(5) ? &screens[roll(3)] : nullptr)
    X(Activity, QStringList, some<QStringList>())
    X(Maximize, MaximizeMode, MaximizeMode(roll(4)))
    X(Minimize, bool, some<bool>())
    X(SkipTaskbar, bool, some<bool>())
    X(SkipPager, bool, some<bool>())
    X(SkipSwitcher, bool, some<bool>())
    X(KeepAbove, bool, some<bool>())
    X(KeepBelow, bool, some<bool>())
    X(FullScreen, bool, some<bool>())
    X(DecorationPolicy, KWin::DecorationPolicy, KWin::DecorationPolicy(roll(3)))
    X(Shortcut, QString, some<QString>())
    X(DesktopFile, QString, some<QString>())
    X(ExcludeFromCapture, bool, some<bool>())
    same("PositionSafe", original.checkPositionSafe(isNew).has_value(), ours.checkPositionSafe(isNew).has_value());
#undef X
#undef FORCED
}

int main()
{
    // Expressions that can't be read make Qt complain, and there are many of them here.
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &text) {
        if (!text.contains(QLatin1String("QRegularExpression"))) {
            fprintf(stderr, "%s\n", qPrintable(text));
        }
    });
    QTemporaryDir folder;
    QDir(folder.path()).mkpath("color-schemes");
    for (const char *name : {"Dark", "Light"}) {
        QSaveFile file(folder.filePath(QStringLiteral("color-schemes/%1.colors").arg(name)));
        if (!file.open(QIODevice::WriteOnly) || !file.commit()) {
            return 1;
        }
    }
    qputenv("XDG_DATA_HOME", folder.path().toUtf8());

    long fitting = 0, watched = 0, changed = 0, ended = 0, empty = 0, found = 0;
    for (int round = 0; round < 12000; ++round) {
        const int count = roll(5);
        QList<RuleSettings> settings;
        QList<Original::Rules *> originals;
        QList<Ours::Rules *> ours;
        std::vector<OriginalSettings::Rules> before;
        std::vector<OurSettings::Rules> after;
        for (int i = 0; i < count; ++i) {
            settings << someRule(i);
            originals << new Original::Rules(&settings[i]);
            ours << new Ours::Rules(&settings[i]);
            before.emplace_back(&settings[i]), after.emplace_back(&settings[i]);
            same("id", originals[i]->id(), ours[i]->id());
        }
        const auto sameRules = [&](const char *what) {
            for (int i = 0; i < count; ++i) {
                same(what, saved(*originals[i]), saved(*ours[i]));
                same("empty", originals[i]->isEmpty(), ours[i]->isEmpty());
                empty += ours[i]->isEmpty();
            }
        };
        sameRules("read and written");
        const Original::WindowRules original(originals);
        const Ours::WindowRules our(ours);
        for (int step = 0; step < 4; ++step) {
            Window one = someWindow(), other = one;
            for (int i = 0; i < count; ++i) {
                one.watched = other.watched = false;
                const bool fits = originals[i]->match(&one);
                same("fits", fits, ours[i]->match(&other));
                same("watches the title", one.watched, other.watched);
                fitting += fits, watched += one.watched;

                const Facet::RuleWindow window{.kind = int(one.the_windowType), .local = one.machine.local, .hasParent = false, .name = one.the_resourceName, .windowClass = one.the_resourceClass,
                                               .role = one.the_windowRole, .machine = one.machine.name, .title = one.the_captionNormal, .tag = QString()};
                const bool fitsToo = before[i].matchWMClass(one.the_resourceClass, one.the_resourceName) && before[i].matchType(one.the_windowType) && before[i].matchRole(one.the_windowRole)
                    && before[i].matchTitle(one.the_captionNormal) && before[i].matchClientMachine(one.machine.name, one.machine.local);
                same("fits in the settings", fitsToo, after[i].matchApplication(window));
                found += fitsToo;
            }
            decide(original, our);

            const int selection = roll(3) ? dice() : int(Ours::Rules::All);
            theWorkspace.saves = 0;
            const_cast<Original::WindowRules &>(original).update(&one, selection);
            const int saves = std::exchange(theWorkspace.saves, 0);
            const_cast<Ours::WindowRules &>(our).update(&other, selection);
            same("something to save", saves, theWorkspace.saves);
            changed += saves;
            sameRules("remembered");
            // What gets into the file from that. The original has no such function, but it can write a whole rule.
            for (int i = 0; i < count; ++i) {
                const RuleSettings whole = saved(*originals[i]);
                RuleSettings partly = settings[i];
                ours[i]->writeRemembered(&partly);
#define X(type, var, Name) same("written of " #var, whole.the_##var##rule == 4 ? whole.the_##var : settings[i].the_##var, partly.the_##var);
                DECISIONS(X)
#undef X
            }
            const bool gone = roll(4) == 0;
            for (int i = 0; i < count; ++i) {
                const bool ends = originals[i]->discardUsed(gone);
                same("ends", ends, ours[i]->discardUsed(gone));
                ended += ends;
            }
            sameRules("after the end");
        }
        qDeleteAll(originals), qDeleteAll(ours);
    }
    printf("12000 rounds: %ld rules fit, %ld in the settings, %ld look at the title, %ld decisions changed something, %ld times something remembered, %ld something ended, %ld empty\n%d differences\n",
           fitting, found, watched, applied, changed, ended, empty, differences);

    printTimesHeader();
    RuleSettings settings[3]{someRule(0), someRule(1), someRule(2)};
    for (RuleSettings &rule : settings) {
        rule.the_enabled = true, rule.the_types = 0xffffffff, rule.the_wmclass = "org.kde.mail", rule.the_wmclassmatch = 1, rule.the_wmclasscomplete = false;
        rule.the_windowrolematch = rule.the_titlematch = rule.the_clientmachinematch = rule.the_tagmatch = 0, rule.the_aboverule = 0, rule.the_decocolor = QString();
    }
    settings[2].the_aboverule = 2;
    Original::Rules a(&settings[0]), b(&settings[1]), c(&settings[2]);
    Ours::Rules d(&settings[0]), e(&settings[1]), f(&settings[2]);
    const Original::WindowRules none, three({&a, &b, &c});
    const Ours::WindowRules ourNone, ourThree({&d, &e, &f});
    Window window = someWindow();
    window.the_resourceClass = "org.kde.mail";
    printTimes("read a rule", nanoseconds([&] { keep(Original::Rules(&settings[0])); }), nanoseconds([&] { keep(Ours::Rules(&settings[0])); }));
    printTimes("does it fit", nanoseconds([&] { keep(a.match(&window)); }), nanoseconds([&] { keep(d.match(&window)); }));
    printTimes("decide, no rules", nanoseconds([&] { keep(none.checkKeepAbove(false)); }), nanoseconds([&] { keep(ourNone.checkKeepAbove(false)); }));
    printTimes("decide, three rules", nanoseconds([&] { keep(three.checkKeepAbove(false)); }), nanoseconds([&] { keep(ourThree.checkKeepAbove(false)); }));
    return differences != 0;
}
