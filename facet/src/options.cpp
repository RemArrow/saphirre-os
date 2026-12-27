/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2012 Martin Gräßlin <m.graesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "options.h"

#include "config-kwin.h"

#include "utils/common.h"

#ifndef KCMRULES

#include "facet/commands.h"

#include <QProcess>

#include "settings.h"
#include "workspace.h"
#include <QOpenGLContext>
#include <QQmlEngine>

#endif // KCMRULES

namespace KWin
{

#ifndef KCMRULES

Options::Options(QObject *parent)
    : QObject(parent)
    , m_settings(new Settings(kwinApp()->config()))
    , m_focusPolicy(ClickToFocus)
    , m_nextFocusPrefersMouse(false)
    , m_clickRaise(false)
    , m_autoRaise(false)
    , m_autoRaiseInterval(0)
    , m_delayFocusInterval(0)
    , m_separateScreenFocus(true)
    , m_placement(PlacementNone)
    , m_activationDesktopPolicy(Options::defaultActivationDesktopPolicy())
    , m_borderSnapZone(0)
    , m_windowSnapZone(0)
    , m_centerSnapZone(0)
    , m_snapOnlyWhenOverlapping(false)
    , m_edgeBarrier(0)
    , m_cornerBarrier(0)
    , m_rollOverDesktops(false)
    , m_perOutputVirtualDesktops(false)
    , m_focusStealingPreventionLevel(FocusStealingPreventionLevel::None)
    , m_killPingTimeout(0)
    , m_xwaylandCrashPolicy(Options::defaultXwaylandCrashPolicy())
    , m_xwaylandMaxCrashCount(Options::defaultXwaylandMaxCrashCount())
    , m_xwaylandEavesdrops(Options::defaultXwaylandEavesdrops())
    , m_xwaylandEavesdropsMouse(Options::defaultXwaylandEavesdropsMouse())
    , m_xwaylandEisNoPrompt(Options::defaultXwaylandEisNoPrompt())
    , m_xwaylandEisNoPromptApps(Options::defaultXwaylandEisNotPromptApps())
    , m_compositingMode(Options::defaultCompositingMode())
    , OpTitlebarDblClick(Options::defaultOperationTitlebarDblClick())
    , CmdActiveTitlebar1(Options::defaultCommandActiveTitlebar1())
    , CmdActiveTitlebar2(Options::defaultCommandActiveTitlebar2())
    , CmdActiveTitlebar3(Options::defaultCommandActiveTitlebar3())
    , CmdInactiveTitlebar1(Options::defaultCommandInactiveTitlebar1())
    , CmdInactiveTitlebar2(Options::defaultCommandInactiveTitlebar2())
    , CmdInactiveTitlebar3(Options::defaultCommandInactiveTitlebar3())
    , CmdTitlebarWheel(Options::defaultCommandTitlebarWheel())
    , CmdWindow1(Options::defaultCommandWindow1())
    , CmdWindow2(Options::defaultCommandWindow2())
    , CmdWindow3(Options::defaultCommandWindow3())
    , CmdWindowWheel(Options::defaultCommandWindowWheel())
    , CmdAll1(Options::defaultCommandAll1())
    , CmdAll2(Options::defaultCommandAll2())
    , CmdAll3(Options::defaultCommandAll3())
    , CmdAllWheel(Options::defaultCommandAllWheel())
    , CmdAllModKey(Options::defaultKeyCmdAllModKey())
    , electric_border_maximize(false)
    , electric_border_tiling(false)
    , electric_border_all_screen_corner(false)
    , electric_border_corner_ratio(0.0)
    , borderless_maximized_windows(false)
    , condensed_title(false)
{
    m_settings->setDefaults();

    loadConfig();

    m_configWatcher = KConfigWatcher::create(m_settings->sharedConfig());
    connect(m_configWatcher.data(), &KConfigWatcher::configChanged, this, [this](const KConfigGroup &group, const QByteArrayList &names) {
        if (group.name() == QLatin1StringView("KDE") && names.contains(QByteArrayLiteral("AnimationDurationFactor"))) {
            m_settings->load();
            Q_EMIT animationSpeedChanged();
        } else if (group.name() == QLatin1StringView("Xwayland")) {
            workspace()->reconfigure();
        }
    });
}

Options::~Options()
{
}

Options *Options::create(QQmlEngine *, QJSEngine *)
{
    QQmlEngine::setObjectOwnership(options, QQmlEngine::CppOwnership);
    return options;
}

// Scripts can wish for any number. One that means nothing does nothing.
static Options::MouseCommand known(Options::MouseCommand wish)
{
    return uint(wish) <= Options::MouseActivateRaiseOnReleaseAndPassClick ? wish : Options::MouseNothing;
}

// A setting that says when it changes. What it becomes when somebody wishes something can depend on the others.
#define SETTING(Name, Type, member, allowed, changed) \
    void Options::set##Name(Type wish)                \
    {                                                 \
        const auto value = decltype(member)(allowed); \
        if (member != value) {                        \
            member = value;                           \
            Q_EMIT changed;                           \
        }                                             \
    }

SETTING(ClickRaise, bool, m_clickRaise, m_autoRaise || wish, clickRaiseChanged())
SETTING(AutoRaiseInterval, int, m_autoRaiseInterval, m_focusPolicy == ClickToFocus ? 0 : wish, autoRaiseIntervalChanged())
SETTING(DelayFocusInterval, int, m_delayFocusInterval, m_focusPolicy == ClickToFocus ? 0 : wish, delayFocusIntervalChanged())
SETTING(NextFocusPrefersMouse, bool, m_nextFocusPrefersMouse, wish, nextFocusPrefersMouseChanged())
SETTING(SeparateScreenFocus, bool, m_separateScreenFocus, wish, separateScreenFocusChanged(value))
SETTING(XwaylandCrashPolicy, XwaylandCrashPolicy, m_xwaylandCrashPolicy, wish, xwaylandCrashPolicyChanged())
SETTING(XwaylandMaxCrashCount, int, m_xwaylandMaxCrashCount, wish, xwaylandMaxCrashCountChanged())
SETTING(XwaylandEavesdrops, XwaylandEavesdropsMode, m_xwaylandEavesdrops, wish, xwaylandEavesdropsChanged())
SETTING(XwaylandEavesdropsMouse, bool, m_xwaylandEavesdropsMouse, wish, xwaylandEavesdropsMouseChanged())
SETTING(XWaylandEisNoPrompt, bool, m_xwaylandEisNoPrompt, wish, xwaylandEisNoPromptChanged())
SETTING(XWaylandEisNoPromptApps, const QStringList &, m_xwaylandEisNoPromptApps, wish, xwaylandEisNoPromptAppsChanged())
SETTING(Placement, PlacementPolicy, m_placement, wish, placementChanged())
SETTING(ActivationDesktopPolicy, ActivationDesktopPolicy, m_activationDesktopPolicy, wish, activationDesktopPolicyChanged())
SETTING(BorderSnapZone, int, m_borderSnapZone, wish, borderSnapZoneChanged())
SETTING(WindowSnapZone, int, m_windowSnapZone, wish, windowSnapZoneChanged())
SETTING(CenterSnapZone, int, m_centerSnapZone, wish, centerSnapZoneChanged())
SETTING(SnapOnlyWhenOverlapping, bool, m_snapOnlyWhenOverlapping, wish, snapOnlyWhenOverlappingChanged())
SETTING(EdgeBarrier, int, m_edgeBarrier, wish, edgeBarrierChanged())
SETTING(CornerBarrier, bool, m_cornerBarrier, wish, cornerBarrierChanged())
SETTING(RollOverDesktops, bool, m_rollOverDesktops, wish, rollOverDesktopsChanged(value))
SETTING(PerOutputVirtualDesktops, bool, m_perOutputVirtualDesktops, wish, perOutputVirtualDesktopsChanged(value))
SETTING(OperationTitlebarDblClick, WindowOperation, OpTitlebarDblClick, wish, operationTitlebarDblClickChanged())
SETTING(OperationMaxButtonLeftClick, WindowOperation, opMaxButtonLeftClick, wish, operationMaxButtonLeftClickChanged())
SETTING(OperationMaxButtonRightClick, WindowOperation, opMaxButtonRightClick, wish, operationMaxButtonRightClickChanged())
SETTING(OperationMaxButtonMiddleClick, WindowOperation, opMaxButtonMiddleClick, wish, operationMaxButtonMiddleClickChanged())
SETTING(CommandActiveTitlebar1, MouseCommand, CmdActiveTitlebar1, known(wish), commandActiveTitlebar1Changed())
SETTING(CommandActiveTitlebar2, MouseCommand, CmdActiveTitlebar2, known(wish), commandActiveTitlebar2Changed())
SETTING(CommandActiveTitlebar3, MouseCommand, CmdActiveTitlebar3, known(wish), commandActiveTitlebar3Changed())
SETTING(CommandInactiveTitlebar1, MouseCommand, CmdInactiveTitlebar1, known(wish), commandInactiveTitlebar1Changed())
SETTING(CommandInactiveTitlebar2, MouseCommand, CmdInactiveTitlebar2, known(wish), commandInactiveTitlebar2Changed())
SETTING(CommandInactiveTitlebar3, MouseCommand, CmdInactiveTitlebar3, known(wish), commandInactiveTitlebar3Changed())
SETTING(CommandWindow1, MouseCommand, CmdWindow1, known(wish), commandWindow1Changed())
SETTING(CommandWindow2, MouseCommand, CmdWindow2, known(wish), commandWindow2Changed())
SETTING(CommandWindow3, MouseCommand, CmdWindow3, known(wish), commandWindow3Changed())
SETTING(CommandWindowWheel, MouseCommand, CmdWindowWheel, known(wish), commandWindowWheelChanged())
SETTING(CommandAll1, MouseCommand, CmdAll1, known(wish), commandAll1Changed())
SETTING(CommandAll2, MouseCommand, CmdAll2, known(wish), commandAll2Changed())
SETTING(CommandAll3, MouseCommand, CmdAll3, known(wish), commandAll3Changed())
SETTING(KeyCmdAllModKey, uint, CmdAllModKey, wish, keyCmdAllModKeyChanged())
SETTING(DoubleClickBorderToMaximize, bool, m_doubleClickBorderToMaximize, wish, doubleClickBorderToMaximizeChanged())
SETTING(CondensedTitle, bool, condensed_title, wish, condensedTitleChanged())
SETTING(ElectricBorderMaximize, bool, electric_border_maximize, wish, electricBorderMaximizeChanged())
SETTING(ElectricBorderTiling, bool, electric_border_tiling, wish, electricBorderTilingChanged())
SETTING(ElectricBorderCornerRatio, float, electric_border_corner_ratio, wish, electricBorderCornerRatioChanged())
SETTING(ElectricBorderAllScreenCorner, bool, electric_border_all_screen_corner, wish, electricBorderAllScreenCornerChanged())
SETTING(BorderlessMaximizedWindows, bool, borderless_maximized_windows, wish, borderlessMaximizedWindowsChanged())
SETTING(KillPingTimeout, int, m_killPingTimeout, wish, killPingTimeoutChanged())
SETTING(CompositingMode, int, m_compositingMode, wish, compositingModeChanged())
SETTING(AllowTearing, bool, m_allowTearing, wish, allowTearingChanged())
SETTING(InteractiveWindowMoveEnabled, bool, m_interactiveWindowMoveEnabled, wish, interactiveWindowMoveEnabledChanged())
// The file may have any number, but Rust only takes those there are.
SETTING(PictureInPictureHomeCorner, Qt::Corner, m_pictureInPictureHomeCorner, uint(wish) <= Qt::BottomRightCorner ? wish : Qt::BottomRightCorner, pictureInPictureHomeCornerChanged())
SETTING(PictureInPictureMargin, int, m_pictureInPictureMargin, wish, pictureInPictureMarginChanged())
SETTING(OverlayVirtualKeyboardOnWindows, bool, m_overlayVirtualKeyboardOnWindows, wish, overlayVirtualKeyboardOnWindowsChanged())

#undef SETTING

void Options::setFocusPolicy(FocusPolicy focusPolicy)
{
    if (m_focusPolicy == focusPolicy) {
        return;
    }
    m_focusPolicy = focusPolicy;
    Q_EMIT focusPolicyChanged();
    if (m_focusPolicy == ClickToFocus) {
        setAutoRaise(false);
        setAutoRaiseInterval(0);
        setDelayFocusInterval(0);
    }
}

void Options::setAutoRaise(bool autoRaise)
{
    if (m_focusPolicy == ClickToFocus) {
        autoRaise = false;
    }
    if (m_autoRaise == autoRaise) {
        return;
    }
    m_autoRaise = autoRaise;
    if (m_autoRaise) {
        // important: autoRaise implies ClickRaise
        setClickRaise(true);
    }
    Q_EMIT autoRaiseChanged();
}

void Options::setFocusStealingPreventionLevel(FocusStealingPreventionLevel focusStealingPreventionLevel)
{
    if (!focusPolicyIsReasonable()) {
        focusStealingPreventionLevel = FocusStealingPreventionLevel::None;
    }
    if (m_focusStealingPreventionLevel == FocusStealingPreventionLevel(focusStealingPreventionLevel)) {
        return;
    }
    m_focusStealingPreventionLevel = std::max(FocusStealingPreventionLevel::None, std::min(FocusStealingPreventionLevel::Extreme, focusStealingPreventionLevel));
    Q_EMIT focusStealingPreventionLevelChanged();
}

bool Options::allowTearing() const
{
    return m_allowTearing;
}

bool Options::interactiveWindowMoveEnabled() const
{
    return m_interactiveWindowMoveEnabled;
}

Qt::Corner Options::pictureInPictureHomeCorner() const
{
    return m_pictureInPictureHomeCorner;
}

int Options::pictureInPictureMargin() const
{
    return m_pictureInPictureMargin;
}

bool Options::overlayVirtualKeyboardOnWindows() const
{
    return m_overlayVirtualKeyboardOnWindows;
}

void Options::reparseConfiguration()
{
    m_settings->config()->reparseConfiguration();
}

void Options::updateSettings()
{
    loadConfig();

    Q_EMIT configChanged();
}

void Options::loadConfig()
{
    m_settings->load();

    syncFromKcfgc();

    // Electric borders
    OpTitlebarDblClick = windowOperation(m_settings->titlebarDoubleClickCommand(), true);
    setOperationMaxButtonLeftClick(windowOperation(m_settings->maximizeButtonLeftClickCommand(), true));
    setOperationMaxButtonMiddleClick(windowOperation(m_settings->maximizeButtonMiddleClickCommand(), true));
    setOperationMaxButtonRightClick(windowOperation(m_settings->maximizeButtonRightClickCommand(), true));

    // TODO: add properties for missing options
    CmdTitlebarWheel = mouseWheelCommand(m_settings->commandTitlebarWheel());
    CmdAllModKey = (m_settings->commandAllKey() == QLatin1StringView("Meta")) ? Qt::Key_Meta : Qt::Key_Alt;
    CmdAllWheel = mouseWheelCommand(m_settings->commandAllWheel());
    setCommandActiveTitlebar1(mouseCommand(m_settings->commandActiveTitlebar1(), true));
    setCommandActiveTitlebar2(mouseCommand(m_settings->commandActiveTitlebar2(), true));
    setCommandActiveTitlebar3(mouseCommand(m_settings->commandActiveTitlebar3(), true));
    setCommandInactiveTitlebar1(mouseCommand(m_settings->commandInactiveTitlebar1(), true));
    setCommandInactiveTitlebar2(mouseCommand(m_settings->commandInactiveTitlebar2(), true));
    setCommandInactiveTitlebar3(mouseCommand(m_settings->commandInactiveTitlebar3(), true));
    setCommandWindow1(mouseCommand(m_settings->commandWindow1(), false));
    setCommandWindow2(mouseCommand(m_settings->commandWindow2(), false));
    setCommandWindow3(mouseCommand(m_settings->commandWindow3(), false));
    setCommandWindowWheel(mouseCommand(m_settings->commandWindowWheel(), false));
    setCommandAll1(mouseCommand(m_settings->commandAll1(), false));
    setCommandAll2(mouseCommand(m_settings->commandAll2(), false));
    setCommandAll3(mouseCommand(m_settings->commandAll3(), false));

    // Compositing
    const KConfigGroup config(m_settings->config(), QStringLiteral("Compositing"));
    const QByteArray forced = qgetenv("KWIN_COMPOSE");
    if (!forced.isEmpty()) {
        qCDebug(KWIN_CORE) << "KWIN_COMPOSE is" << forced;
    }
    const bool painted = forced.startsWith('Q') || (!forced.startsWith('O') && config.readEntry("Backend", "OpenGL") == "QPainter");
    setCompositingMode(painted ? QPainterCompositing : OpenGLCompositing);
}

void Options::syncFromKcfgc()
{
    setCondensedTitle(m_settings->condensedTitle());
    setFocusPolicy(m_settings->focusPolicy());
    setNextFocusPrefersMouse(m_settings->nextFocusPrefersMouse());
    setSeparateScreenFocus(m_settings->separateScreenFocus());
    setRollOverDesktops(m_settings->rollOverDesktops());
    setPerOutputVirtualDesktops(m_settings->perOutputVirtualDesktops());
    setFocusStealingPreventionLevel(FocusStealingPreventionLevel(m_settings->focusStealingPreventionLevel()));
    setActivationDesktopPolicy(m_settings->activationDesktopPolicy());
    setXwaylandCrashPolicy(m_settings->xwaylandCrashPolicy());
    setXwaylandMaxCrashCount(m_settings->xwaylandMaxCrashCount());
    setXwaylandEavesdrops(XwaylandEavesdropsMode(m_settings->xwaylandEavesdrops()));
    setXwaylandEavesdropsMouse(m_settings->xwaylandEavesdropsMouse());
    setXWaylandEisNoPrompt(m_settings->xwaylandEisNoPrompt());
    setXWaylandEisNoPromptApps(m_settings->xwaylandEisNoPromptApps());
    setPlacement(m_settings->placement());
    setAutoRaise(m_settings->autoRaise());
    setAutoRaiseInterval(m_settings->autoRaiseInterval());
    setDelayFocusInterval(m_settings->delayFocusInterval());
    setClickRaise(m_settings->clickRaise());
    setBorderSnapZone(m_settings->borderSnapZone());
    setWindowSnapZone(m_settings->windowSnapZone());
    setCenterSnapZone(m_settings->centerSnapZone());
    setEdgeBarrier(m_settings->edgeBarrier());
    setCornerBarrier(m_settings->cornerBarrier());
    setSnapOnlyWhenOverlapping(m_settings->snapOnlyWhenOverlapping());
    setKillPingTimeout(m_settings->killPingTimeout());
    setBorderlessMaximizedWindows(m_settings->borderlessMaximizedWindows());
    setElectricBorderMaximize(m_settings->electricBorderMaximize());
    setElectricBorderTiling(m_settings->electricBorderTiling());
    setElectricBorderCornerRatio(m_settings->electricBorderCornerRatio());
    setElectricBorderAllScreenCorner(m_settings->electricBorderAllScreenCorner());
    setAllowTearing(m_settings->allowTearing());
    setInteractiveWindowMoveEnabled(m_settings->interactiveWindowMoveEnabled());
    setOverlayVirtualKeyboardOnWindows(m_settings->overlayVirtualKeyboardOnWindows());
    setDoubleClickBorderToMaximize(m_settings->doubleClickBorderToMaximize());
    setPictureInPictureHomeCorner(m_settings->pictureInPictureHomeCorner());
    setPictureInPictureMargin(m_settings->pictureInPictureMargin());
}

static_assert(Options::NoOp == 5018 && Options::MouseActivateRaiseOnReleaseAndPassClick == 28 && Options::MouseWheelNothing == 5, "commands.rs has the same numbers");

// restricted should be true for operations that the user may not be able to repeat
// if the window is moved out of the workspace (e.g. if the user moves a window
// by the titlebar, and moves it too high beneath Kicker at the top edge, they
// may not be able to move it back, unless they know about Meta+LMB)
Options::WindowOperation Options::windowOperation(const QString &name, bool restricted)
{
    return WindowOperation(Facet::facet_command_operation(name, restricted));
}

Options::MouseCommand Options::mouseCommand(const QString &name, bool restricted)
{
    return MouseCommand(Facet::facet_command_named(name, restricted));
}

Options::MouseWheelCommand Options::mouseWheelCommand(const QString &name)
{
    return MouseWheelCommand(Facet::facet_command_wheel(name));
}

bool Options::condensedTitle() const
{
    return condensed_title;
}

Options::MouseCommand Options::wheelToMouseCommand(MouseWheelCommand com, qreal delta) const
{
    return MouseCommand(Facet::facet_command_turned(com, delta < 0));
}
#endif

double Options::animationTimeFactor() const
{
#ifndef KCMRULES
    return m_settings->animationDurationFactor();
#else
    return 0;
#endif
}

Options::WindowOperation Options::operationMaxButtonClick(Qt::MouseButtons button) const
{
    return button == Qt::RightButton ? opMaxButtonRightClick : button == Qt::MiddleButton ? opMaxButtonMiddleClick
                                                                                          : opMaxButtonLeftClick;
}

} // namespace

#include "moc_options.cpp"
