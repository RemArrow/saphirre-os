// Reads the settings and changes them one by one, with KWin's original code and with ours. Both are cut out of options.cpp
// and get a made-up settings file. Every signal is written down, with what the settings for the focus are at that moment.
// See tests/facet/compare.sh.
//
// The original never sets electricBorderAllScreenCorner at first, and compares it with the first value from the file. Ours
// begins with "no", and so does the original here.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/commands.h"

class QQmlEngine;
class QJSEngine;
#undef qCDebug
#define qCDebug(category) QNoDebug()

using namespace KWin;

// What is in the settings file, as far as options.cpp asks for it.
#define NUMBERS(X)                                                                                                            \
    X(bool, condensedTitle, 2) X(bool, nextFocusPrefersMouse, 2) X(bool, separateScreenFocus, 2) X(bool, rollOverDesktops, 2) \
    X(bool, perOutputVirtualDesktops, 2) X(int, focusStealingPreventionLevel, 7) X(int, xwaylandMaxCrashCount, 4)             \
    X(int, xwaylandEavesdrops, 4) X(bool, xwaylandEavesdropsMouse, 2) X(bool, xwaylandEisNoPrompt, 2) X(bool, autoRaise, 2)   \
    X(int, autoRaiseInterval, 3) X(int, delayFocusInterval, 3) X(bool, clickRaise, 2) X(int, borderSnapZone, 3)               \
    X(int, windowSnapZone, 3) X(int, centerSnapZone, 3) X(int, edgeBarrier, 3) X(bool, cornerBarrier, 2)                      \
    X(bool, snapOnlyWhenOverlapping, 2) X(int, killPingTimeout, 3) X(bool, borderlessMaximizedWindows, 2)                     \
    X(bool, electricBorderMaximize, 2) X(bool, electricBorderTiling, 2) X(double, electricBorderCornerRatio, 3)               \
    X(bool, electricBorderAllScreenCorner, 2) X(bool, allowTearing, 2) X(bool, interactiveWindowMoveEnabled, 2)               \
    X(bool, overlayVirtualKeyboardOnWindows, 2) X(bool, doubleClickBorderToMaximize, 2) X(int, pictureInPictureMargin, 3)
#define TEXTS(X)                                                                                                             \
    X(titlebarDoubleClickCommand) X(maximizeButtonLeftClickCommand) X(maximizeButtonMiddleClickCommand)                      \
    X(maximizeButtonRightClickCommand) X(commandTitlebarWheel) X(commandAllKey) X(commandAllWheel) X(commandActiveTitlebar1) \
    X(commandActiveTitlebar2) X(commandActiveTitlebar3) X(commandInactiveTitlebar1) X(commandInactiveTitlebar2)              \
    X(commandInactiveTitlebar3) X(commandWindow1) X(commandWindow2) X(commandWindow3) X(commandWindowWheel)                  \
    X(commandAll1) X(commandAll2) X(commandAll3)

static struct File
{
#define X(type, name, many) type name = 0;
    NUMBERS(X)
#undef X
#define X(name) QString name;
    TEXTS(X)
#undef X
    int focusPolicy = 0, activationDesktopPolicy = 0, xwaylandCrashPolicy = 0, placement = 0, pictureInPictureHomeCorner = 0;
    QStringList xwaylandEisNoPromptApps;
    QString backend;
} file;

struct Config
{
    void reparseConfiguration() { }
};
struct KConfigGroup
{
    KConfigGroup(Config *, const QString &) { }
    QString readEntry(const char *, const char *other) const { return file.backend.isNull() ? QString::fromLatin1(other) : file.backend; }
};
struct KConfigWatcher
{
    using Ptr = void *;
};
struct Application
{
    Config *config() { return nullptr; }
};
static Application *kwinApp() { return nullptr; }

// Turns into whatever kind of setting is wanted.
struct Choice
{
    int number;
    template<typename T>
    operator T() const { return T(number); }
};

// One side. The enums and the class are KWin's own; only the signals are functions.
#define NUMBER(type, name, many) \
    type name() const { return file.name; }
#define TEXT(name) \
    QString name() const { return file.name; }
#define SETTINGS                                                                                                                           \
    static QStringList said;                                                                                                               \
    struct Settings                                                                                                                        \
    {                                                                                                                                      \
        Config theConfig;                                                                                                                  \
        explicit Settings(Config *) { }                                                                                                    \
        Config *config() { return &theConfig; }                                                                                            \
        void load() { }                                                                                                                    \
        NUMBERS(NUMBER) TEXTS(TEXT)                                                                                                        \
        QStringList xwaylandEisNoPromptApps() const { return file.xwaylandEisNoPromptApps; }                                               \
        Choice focusPolicy() const { return {file.focusPolicy}; }                                                                          \
        Choice activationDesktopPolicy() const { return {file.activationDesktopPolicy}; }                                                  \
        Choice xwaylandCrashPolicy() const { return {file.xwaylandCrashPolicy}; }                                                          \
        Choice placement() const { return {file.placement}; }                                                                              \
        Choice pictureInPictureHomeCorner() const { return {file.pictureInPictureHomeCorner}; }                                            \
    };                                                                                                                                     \
    template<typename Options>                                                                                                             \
    static void say(const Options *options, const char *what)                                                                              \
    {                                                                                                                                      \
        said << QStringLiteral("%1 %2 %3 %4 %5 %6").arg(QString::fromLatin1(what)).arg(options->focusPolicy()).arg(options->isAutoRaise()) \
                    .arg(options->isClickRaise()).arg(options->autoRaiseInterval()).arg(options->delayFocusInterval());                    \
    }

namespace Original
{
SETTINGS
#include "options-class.inc"
#include "options-old.inc"
}
namespace Ours
{
SETTINGS
#include "options-class.inc"
#include "options-new.inc"
}

// Everything that somebody can ask for, and can set.
template<typename Options>
static std::vector<double> state(const Options &o)
{
    return {double(o.focusPolicy()), double(o.isNextFocusPrefersMouse()), double(o.xwaylandCrashPolicy()), double(o.xwaylandMaxCrashCount()), double(o.xwaylandEavesdrops()),
            double(o.xwaylandEavesdropsMouse()), double(o.xwaylandEisNoPrompt()), double(o.isClickRaise()), double(o.isAutoRaise()), double(o.autoRaiseInterval()),
            double(o.delayFocusInterval()), double(o.isSeparateScreenFocus()), double(o.placement()), double(o.activationDesktopPolicy()), double(o.borderSnapZone()),
            double(o.windowSnapZone()), double(o.centerSnapZone()), double(o.isSnapOnlyWhenOverlapping()), double(o.edgeBarrier()), double(o.cornerBarrier()),
            double(o.isRollOverDesktops()), double(o.isPerOutputVirtualDesktops()), double(o.focusStealingPreventionLevel()), double(o.operationTitlebarDblClick()),
            double(o.operationMaxButtonLeftClick()), double(o.operationMaxButtonRightClick()), double(o.operationMaxButtonMiddleClick()), double(o.doubleClickBorderToMaximize()),
            double(o.commandActiveTitlebar1()), double(o.commandActiveTitlebar2()), double(o.commandActiveTitlebar3()), double(o.commandInactiveTitlebar1()),
            double(o.commandInactiveTitlebar2()), double(o.commandInactiveTitlebar3()), double(o.commandWindow1()), double(o.commandWindow2()), double(o.commandWindow3()),
            double(o.commandWindowWheel()), double(o.commandAll1()), double(o.commandAll2()), double(o.commandAll3()), double(o.commandAllWheel()), double(o.CmdTitlebarWheel),
            double(o.keyCmdAllModKey()), double(o.condensedTitle()), double(o.electricBorderMaximize()), double(o.electricBorderTiling()), double(o.electricBorderAllScreenCorner()),
            double(o.electricBorderCornerRatio()), double(o.borderlessMaximizedWindows()), double(o.killPingTimeout()), double(o.compositingMode()), double(o.allowTearing()),
            double(o.interactiveWindowMoveEnabled()), double(o.overlayVirtualKeyboardOnWindows()), double(o.pictureInPictureHomeCorner()), double(o.pictureInPictureMargin()),
            double(o.xwaylandEisNoPromptApps().size()), double(o.operationTitlebarMouseWheel(-1)), double(o.operationTitlebarMouseWheel(0)), double(o.operationWindowMouseWheel(-120.0)),
            double(o.operationWindowMouseWheel(qQNaN()))};
}

#define SETTERS(X)                                                                                                               \
    X(FocusPolicy, 4) X(FocusPolicy, 2) X(ClickRaise, 2) X(AutoRaise, 2) X(AutoRaiseInterval, 3) X(DelayFocusInterval, 3)        \
    X(FocusStealingPreventionLevel, 7) X(NextFocusPrefersMouse, 2) X(XwaylandCrashPolicy, 2) X(XwaylandMaxCrashCount, 3)         \
    X(XwaylandEavesdrops, 4) X(XwaylandEavesdropsMouse, 2) X(XWaylandEisNoPrompt, 2) X(SeparateScreenFocus, 2) X(Placement, 10)  \
    X(ActivationDesktopPolicy, 3) X(BorderSnapZone, 3) X(WindowSnapZone, 3) X(CenterSnapZone, 3) X(SnapOnlyWhenOverlapping, 2)   \
    X(EdgeBarrier, 3) X(CornerBarrier, 2) X(RollOverDesktops, 2) X(PerOutputVirtualDesktops, 2) X(OperationTitlebarDblClick, 3)  \
    X(OperationMaxButtonLeftClick, 3) X(OperationMaxButtonRightClick, 3) X(OperationMaxButtonMiddleClick, 3)                     \
    X(CommandActiveTitlebar1, 5) X(CommandActiveTitlebar2, 5) X(CommandActiveTitlebar3, 5) X(CommandInactiveTitlebar1, 5)        \
    X(CommandInactiveTitlebar2, 5) X(CommandInactiveTitlebar3, 5) X(CommandWindow1, 5) X(CommandWindow2, 5) X(CommandWindow3, 5) \
    X(CommandWindowWheel, 5) X(CommandAll1, 5) X(CommandAll2, 5) X(CommandAll3, 5) X(KeyCmdAllModKey, 3)                         \
    X(DoubleClickBorderToMaximize, 2) X(CondensedTitle, 2) X(ElectricBorderMaximize, 2) X(ElectricBorderAllScreenCorner, 2)      \
    X(ElectricBorderTiling, 2) X(ElectricBorderCornerRatio, 3) X(BorderlessMaximizedWindows, 2) X(KillPingTimeout, 3)            \
    X(AllowTearing, 2) X(InteractiveWindowMoveEnabled, 2) X(OverlayVirtualKeyboardOnWindows, 2) X(PictureInPictureHomeCorner, 4) \
    X(PictureInPictureMargin, 3)

template<typename Options>
static void set(Options &options, int which, int value)
{
    int i = 0;
#define X(Name, many)                            \
    if (which == i++) {                          \
        options.set##Name(Choice{value % many}); \
    }
    SETTERS(X)
#undef X
    if (which == i++) {
        options.setCompositingMode(value % 5);
    }
    if (which == i++) {
        options.setXWaylandEisNoPromptApps(QStringList(value % 3, QStringLiteral("app")));
    }
}
#define X(Name, many) +1
static constexpr int setters = SETTERS(X) + 2;
#undef X

static void same(const char *what, const auto &original, const auto &ours, const QString &about = QString())
{
    if (original != ours && ++differences <= 12) {
        qWarning() << what << about << "original" << original << "ours" << ours;
    }
}

static const QStringList names{
    "Raise", "Lower", "Operations menu", "Toggle raise and lower", "Activate and raise", "Activate and lower", "Activate", "Activate, pass click and raise on release",
    "Activate, raise and pass click", "Activate and pass click", "Scroll", "Activate and scroll", "Activate, raise and scroll", "Activate, raise and move",
    "Activate, raise and resize", "Move", "Resize", "Minimize", "Close", "Increase opacity", "Decrease opacity", "Nothing", "Raise/Lower", "Maximize/Restore", "Above/Below",
    "Previous/Next Desktop", "Change Opacity", "Maximize", "OnAllDesktops", "Maximize (vertical only)", "Maximize (horizontal only)", "Meta", "Alt", "Shade", "", QString()};

// Some with another letter in it, also those that become a k or an i when they get small.
static QString someName()
{
    static const QString letters = QStringLiteral(" /,aAkKsS\u212a\u0130\u0131\u017f\u0307\u00c4\u1e9e");
    QString name = names[roll(names.size())];
    switch (roll(6)) {
    case 0:
        return name.toUpper();
    case 1:
        return name.toLower();
    case 2:
        return name.isEmpty() ? name : name.replace(roll(name.size()), 1, letters[roll(letters.size())]);
    case 3: {
        const int at = name.toLower().indexOf(QChar(u"ksi"[roll(3)]));
        return at < 0 ? name : name.replace(at, 1, QChar(u"\u212a\u017f\u0130"[roll(3)]));
    }
    case 4:
        return roll(8) ? name : name + QChar(0xd800 + roll(0x800));
    default:
        return name;
    }
}

static void fillFile()
{
#define X(type, name, many) file.name = roll(many);
    NUMBERS(X)
#undef X
#define X(name) file.name = someName();
    TEXTS(X)
#undef X
    file.focusStealingPreventionLevel -= 1;
    file.focusPolicy = roll(2) ? 0 : roll(4), file.activationDesktopPolicy = roll(3), file.xwaylandCrashPolicy = roll(2), file.placement = roll(10), file.pictureInPictureHomeCorner = roll(4);
    file.xwaylandEisNoPromptApps = QStringList(roll(3), QStringLiteral("app"));
    file.backend = QStringList{"OpenGL", "QPainter", "XRender", "", "qpainter", QString()}[roll(6)];
    const char *const forced[] = {nullptr, nullptr, nullptr, "O", "O2", "Q", "o", "", "N"};
    const char *const force = forced[roll(9)];
    force ? setenv("KWIN_COMPOSE", force, 1) : unsetenv("KWIN_COMPOSE");
}

int main()
{
    long signalled = 0, painted = 0, understood = 0;
    for (int round = 0; round < 20000; ++round) {
        fillFile();
        Original::said.clear(), Ours::said.clear();
        Original::Options original(nullptr);
        Ours::Options ours(nullptr);
        original.electric_border_all_screen_corner = false;
        same("at the start", state(original), state(ours));
        for (int step = 0; step < 30; ++step) {
            if (roll(10) == 0) {
                fillFile();
                original.updateSettings(), ours.updateSettings();
                painted += ours.compositingMode() == QPainterCompositing;
            } else {
                const int which = roll(3) ? roll(setters) : roll(7), value = roll(60);
                set(original, which, value), set(ours, which, value);
            }
            same("settings", state(original), state(ours));
        }
        same("signals", Original::said, Ours::said);
        signalled += Ours::said.size();
    }
    for (int round = 0; round < 1000000; ++round) {
        const QString name = someName();
        const bool restricted = roll(2);
        const int command = Original::Options::mouseCommand(name, restricted);
        same("command", command, int(Ours::Options::mouseCommand(name, restricted)), name);
        same("operation", int(Original::Options::windowOperation(name, restricted)), int(Ours::Options::windowOperation(name, restricted)), name);
        same("wheel", int(Original::Options::mouseWheelCommand(name)), int(Ours::Options::mouseWheelCommand(name)), name);
        understood += command != Original::Options::MouseNothing;
    }
    printf("20000 lives with 30 changes each: %ld signals, %ld times with QPainter. 1000000 names: %ld are commands\n%d differences\n", signalled, painted, understood, differences);

    printTimesHeader();
    Original::Options original(nullptr);
    Ours::Options ours(nullptr);
    fillFile();
    printTimes("read the settings again", nanoseconds([&] { Original::said.clear(), original.loadConfig(); }), nanoseconds([&] { Ours::said.clear(), ours.loadConfig(); }));
    const QString name = QStringLiteral("Activate, raise and move");
    printTimes("one name", nanoseconds([&] { keep(Original::Options::mouseCommand(name, true)); }), nanoseconds([&] { keep(Ours::Options::mouseCommand(name, true)); }));
    printTimes("what the wheel does", nanoseconds([&] { keep(original.operationTitlebarMouseWheel(-1)); }), nanoseconds([&] { keep(ours.operationTitlebarMouseWheel(-1)); }));
    return differences != 0;
}
