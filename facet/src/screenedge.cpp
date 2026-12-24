/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2011 Arthur Arlt <a.arlt@stud.uni-heidelberg.de>
    SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>

    Since the functionality provided in this class has been moved from
    class Workspace, it is not clear who exactly has written the code.
    The list below contains the copyright holders of the class Workspace.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "screenedge.h"

#include "config-kwin.h"

#include "core/output.h"
#include "cursor.h"
#include "effect/effecthandler.h"
#include "facet/edges.h"
#include "gestures.h"
#include "main.h"
#include "pointer_input.h"
#include "screenedgegestures.h"
#include "utils/common.h"
#include "virtualdesktops.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
// DBus generated
#if KWIN_BUILD_SCREENLOCKER
#include "screenlocker_interface.h"
#endif
// frameworks
#include <KConfigGroup>
// Qt
#include <QAbstractEventDispatcher>
#include <QAction>
#include <QDBusInterface>
#include <span>

using namespace std::chrono_literals;

namespace KWin
{

TouchCallback::TouchCallback(QAction *touchUpAction, TouchCallback::CallbackFunction progressCallback)
    : m_touchUpAction(touchUpAction)
    , m_progressCallback(progressCallback)
{
}

TouchCallback::~TouchCallback()
{
}

QAction *TouchCallback::touchUpAction() const
{
    return m_touchUpAction;
}

void TouchCallback::progressCallback(ElectricBorder border, const QPointF &deltaProgress, LogicalOutput *output) const
{
    if (m_progressCallback) {
        m_progressCallback(border, deltaProgress, output);
    }
}

bool TouchCallback::hasProgressCallback() const
{
    return m_progressCallback != nullptr;
}

Edge::Edge(ScreenEdges *parent)
    : m_edges(parent)
    , m_border(ElectricNone)
    , m_action(ElectricActionNone)
    , m_reserved(0)
    , m_approaching(false)
    , m_lastApproachingFactor(0)
    , m_blocked(false)
    , m_pushBackBlocked(false)
    , m_client(nullptr)
    , m_output(nullptr)
    , m_gesture(std::make_unique<ScreenEdgeGesture>(m_edges->gestureRecognizer(), SwipeDirection::Up, RectF()))
{
    connect(
        m_gesture.get(), &ScreenEdgeGesture::triggered, this, [this]() {
        stopApproaching();
        if (m_client) {
            m_client->showOnScreenEdge();
            unreserve();
            return;
        }
        handleTouchAction();
        handleTouchCallback();
    }, Qt::QueuedConnection);
    connect(m_gesture.get(), &ScreenEdgeGesture::started, this, &Edge::startApproaching);
    connect(m_gesture.get(), &ScreenEdgeGesture::cancelled, this, &Edge::stopApproaching);
    connect(m_gesture.get(), &ScreenEdgeGesture::cancelled, this, [this]() {
        if (!m_touchCallbacks.isEmpty() && m_touchCallbacks.constFirst().hasProgressCallback()) {
            handleTouchCallback();
        }
    });
    connect(m_gesture.get(), &ScreenEdgeGesture::progress, this, [this](const QPointF &delta, qreal progress) {
        int factor = progress * 256.0f;
        if (m_lastApproachingFactor != factor) {
            m_lastApproachingFactor = factor;
            Q_EMIT approaching(border(), m_lastApproachingFactor / 256.0f, m_approachGeometry);
        }
        if (!m_touchCallbacks.isEmpty()) {
            m_touchCallbacks.constFirst().progressCallback(border(), delta, m_output);
        }
    });
    connect(this, &Edge::activatesForTouchGestureChanged, this, [this]() {
        if (isReserved()) {
            if (activatesForTouchGesture()) {
                m_edges->gestureRecognizer()->addGesture(m_gesture.get());
            } else {
                m_edges->gestureRecognizer()->removeGesture(m_gesture.get());
            }
        }
    });
}

Edge::~Edge()
{
    stopApproaching();
}

void Edge::reserve()
{
    m_reserved++;
    if (m_reserved == 1) {
        // got activated
        activate();
    }
}

void Edge::reserve(QObject *object, const char *slot)
{
    connect(object, &QObject::destroyed, this, qOverload<QObject *>(&Edge::unreserve));
    m_callBacks.insert(object, QByteArray(slot));
    reserve();
}

void Edge::reserveTouchCallBack(QAction *action, TouchCallback::CallbackFunction callback)
{
    if (std::any_of(m_touchCallbacks.constBegin(), m_touchCallbacks.constEnd(), [action](const TouchCallback &c) {
        return c.touchUpAction() == action;
    })) {
        return;
    }
    reserveTouchCallBack(TouchCallback(action, callback));
}

void Edge::reserveTouchCallBack(const TouchCallback &callback)
{
    if (std::any_of(m_touchCallbacks.constBegin(), m_touchCallbacks.constEnd(), [callback](const TouchCallback &c) {
        return c.touchUpAction() == callback.touchUpAction();
    })) {
        return;
    }
    const bool wasTouch = activatesForTouchGesture();
    connect(callback.touchUpAction(), &QAction::destroyed, this, [this, callback]() {
        unreserveTouchCallBack(callback.touchUpAction());
    });
    m_touchCallbacks << callback;
    if (wasTouch != activatesForTouchGesture()) {
        Q_EMIT activatesForTouchGestureChanged();
    }
    reserve();
}

void Edge::unreserveTouchCallBack(QAction *action)
{
    auto it = std::find_if(m_touchCallbacks.begin(), m_touchCallbacks.end(), [action](const TouchCallback &c) {
        return c.touchUpAction() == action;
    });
    if (it == m_touchCallbacks.end()) {
        return;
    }

    const bool wasTouch = activatesForTouchGesture();
    m_touchCallbacks.erase(it);
    if (wasTouch != activatesForTouchGesture()) {
        Q_EMIT activatesForTouchGestureChanged();
    }
    unreserve();
}

void Edge::unreserve()
{
    m_reserved--;
    if (m_reserved == 0) {
        // got deactivated
        stopApproaching();
        deactivate();
    }
}
void Edge::unreserve(QObject *object)
{
    if (m_callBacks.remove(object) > 0) {
        disconnect(object, &QObject::destroyed, this, qOverload<QObject *>(&Edge::unreserve));
        unreserve();
    }
}

bool Edge::activatesForPointer() const
{
    if (input()->pointer()->isConstrained()) {
        return false;
    }

    // Most actions do not handle drag and drop properly yet
    // but at least allow "show desktop" and "application launcher".
    if (waylandServer()->seat()->isDragPointer()) {
        if (!m_edges->isDesktopSwitching() && m_action != ElectricActionNone && m_action != ElectricActionShowDesktop && m_action != ElectricActionApplicationLauncher) {
            return false;
        }
        // Don't activate edge when a mouse button is pressed, except when
        // moving a window. Dragging a scroll bar all the way to the edge
        // shouldn't activate the edge.
    } else if (input()->pointer()->areButtonsPressed()) {
        auto c = Workspace::self()->moveResizeWindow();
        if (!c || c->isInteractiveResize()) {
            return false;
        }
    }

    if (m_client) {
        return true;
    }
    const bool isMovingWindow = Workspace::self()->moveResizeWindow() && !Workspace::self()->moveResizeWindow()->isInteractiveResize();
    if (m_edges->isDesktopSwitching() || (m_edges->isDesktopSwitchingMovingClients() && isMovingWindow)) {
        VirtualDesktop *currentDesktop = VirtualDesktopManager::self()->currentDesktop(m_output);
        const bool canSwitch = (isLeft() && VirtualDesktopManager::self()->toLeft(currentDesktop, options->isRollOverDesktops()) != currentDesktop)
            || (isRight() && VirtualDesktopManager::self()->toRight(currentDesktop, options->isRollOverDesktops()) != currentDesktop)
            || (isBottom() && VirtualDesktopManager::self()->below(currentDesktop, options->isRollOverDesktops()) != currentDesktop)
            || (isTop() && VirtualDesktopManager::self()->above(currentDesktop, options->isRollOverDesktops()) != currentDesktop);
        if (canSwitch) {
            return true;
        }
    }
    if (!m_callBacks.isEmpty()) {
        return true;
    }
    if (m_action != ElectricActionNone) {
        return true;
    }
    return false;
}

bool Edge::activatesForTouchGesture() const
{
    if (!isScreenEdge()) {
        return false;
    }
    if (m_blocked) {
        return false;
    }
    if (m_client) {
        return true;
    }
    if (m_touchAction != ElectricActionNone) {
        return true;
    }
    if (!m_touchCallbacks.isEmpty()) {
        return true;
    }
    return false;
}

bool Edge::triggersFor(const QPoint &cursorPos) const
{
    return !isBlocked() && activatesForPointer() && Facet::facet_edge_hit(m_border, m_geometry, cursorPos);
}

bool Edge::check(const QPoint &cursorPos, const std::chrono::microseconds &triggerTime, bool forceNoPushBack)
{
    const Facet::EdgePatience patience{
        .delay = std::chrono::microseconds(edges()->timeThreshold()).count(),
        .cooldown = std::chrono::microseconds(edges()->reActivationThreshold()).count(),
    };
    // Effects are compiled against this class, so its members stay as they are and only visit Rust.
    Facet::EdgeAttempt attempt{
        .triggered = m_lastTrigger.value_or(0us).count(),
        .started = m_lastReset.value_or(0us).count(),
        .last = m_triggeredPoint,
        .hasTriggered = m_lastTrigger.has_value(),
        .hasStarted = m_lastReset.has_value(),
    };
    const bool directActivate = forceNoPushBack || edges()->cursorPushBackDistance().isEmpty();
    const auto contact = Facet::facet_edge_check(attempt, m_border, m_geometry, cursorPos, triggerTime.count(), !isBlocked() && activatesForPointer(), directActivate, patience);
    m_lastTrigger = attempt.hasTriggered ? std::optional(std::chrono::microseconds(attempt.triggered)) : std::nullopt;
    m_lastReset = attempt.hasStarted ? std::optional(std::chrono::microseconds(attempt.started)) : std::nullopt;
    m_triggeredPoint = attempt.last;

    if (contact == Facet::EdgeContact::Push) {
        pushCursorBack(cursorPos);
    } else if (contact == Facet::EdgeContact::Trigger) {
        handle(cursorPos);
    }
    return contact == Facet::EdgeContact::Trigger;
}

void Edge::markAsTriggered(const QPoint &cursorPos, const std::chrono::microseconds &triggerTime)
{
    m_lastTrigger = triggerTime;
    m_lastReset.reset();
    m_triggeredPoint = cursorPos;
}

void Edge::handle(const QPoint &cursorPos)
{
    Window *movingClient = Workspace::self()->moveResizeWindow();
    // When dragging a window, desktop switching takes unconditional priority.
    if (edges()->isDesktopSwitchingMovingClients() && movingClient && !movingClient->isInteractiveResize()) {
        switchDesktop(cursorPos);
        return;
    }

    if (movingClient) {
        // Holding a grab: don't trigger actions (Desktop Grid, screen locker, etc.)
        return;
    }

    if (m_client) {
        pushCursorBack(cursorPos);
        m_client->showOnScreenEdge();
        unreserve();
        return;
    }

    // Registered consumers (e.g. auto-hide panels) take priority over desktop switching.
    if (handlePointerAction() || handleByCallback()) {
        pushCursorBack(cursorPos);
        return;
    }

    // Desktop switching fires only if no registered consumer handled the event.
    // Applies to all screen edges including corners.
    if (edges()->isDesktopSwitching()) {
        switchDesktop(cursorPos);
    }
}

bool Edge::handleAction(ElectricBorderAction action)
{
    switch (action) {
    case ElectricActionShowDesktop: {
        Workspace::self()->setShowingDesktop(!Workspace::self()->showingDesktop());
        return true;
    }
    case ElectricActionLockScreen: { // Lock the screen
#if KWIN_BUILD_SCREENLOCKER
        OrgFreedesktopScreenSaverInterface interface(QStringLiteral("org.freedesktop.ScreenSaver"),
                                                     QStringLiteral("/ScreenSaver"),
                                                     QDBusConnection::sessionBus());
        if (interface.isValid()) {
            interface.Lock();
        }
        return true;
#else
        return false;
#endif
    }
    case ElectricActionKRunner: { // open krunner
        QDBusConnection::sessionBus().asyncCall(
            QDBusMessage::createMethodCall(QStringLiteral("org.kde.krunner"),
                                           QStringLiteral("/App"),
                                           QStringLiteral("org.kde.krunner.App"),
                                           QStringLiteral("display")));
        return true;
    }
    case ElectricActionActivityManager: { // open activity manager
        QDBusConnection::sessionBus().asyncCall(
            QDBusMessage::createMethodCall(QStringLiteral("org.kde.plasmashell"),
                                           QStringLiteral("/PlasmaShell"),
                                           QStringLiteral("org.kde.PlasmaShell"),
                                           QStringLiteral("toggleActivityManager")));
        return true;
    }
    case ElectricActionApplicationLauncher: {
        QDBusConnection::sessionBus().asyncCall(
            QDBusMessage::createMethodCall(QStringLiteral("org.kde.plasmashell"),
                                           QStringLiteral("/PlasmaShell"),
                                           QStringLiteral("org.kde.PlasmaShell"),
                                           QStringLiteral("activateLauncherMenu")));
        return true;
    }
    default:
        return false;
    }
}

bool Edge::handleByCallback()
{
    if (m_callBacks.isEmpty()) {
        return false;
    }
    for (auto it = m_callBacks.begin(); it != m_callBacks.end(); ++it) {
        bool retVal = false;
        QMetaObject::invokeMethod(it.key(), it.value().constData(), Q_RETURN_ARG(bool, retVal), Q_ARG(ElectricBorder, m_border));
        if (retVal) {
            return true;
        }
    }
    return false;
}

void Edge::handleTouchCallback()
{
    if (!m_touchCallbacks.isEmpty()) {
        m_touchCallbacks.constFirst().touchUpAction()->trigger();
    }
}

void Edge::switchDesktop(const QPoint &cursorPos)
{
    VirtualDesktopManager *vds = VirtualDesktopManager::self();
    VirtualDesktop *oldDesktop = vds->currentDesktop(m_output);
    const bool wrap = vds->isNavigationWrappingAround();
    VirtualDesktop *beside = isLeft() ? vds->toLeft(oldDesktop, wrap) : isRight() ? vds->toRight(oldDesktop, wrap) : oldDesktop;
    VirtualDesktop *desktop = isTop() ? vds->above(beside, wrap) : isBottom() ? vds->below(beside, wrap) : beside;
    if (Window *c = Workspace::self()->moveResizeWindow()) {
        const QList<VirtualDesktop *> desktops{desktop};
        if (c->rules()->checkDesktops(desktops) != desktops) {
            // user attempts to move a client to another desktop where it is ruleforced to not be
            return;
        }
    }
    vds->setCurrent(desktop, m_output);
    if (vds->currentDesktop(m_output) != oldDesktop) {
        m_pushBackBlocked = true;
        const Rect area = workspace()->geometry();
        input()->pointer()->warp(Facet::facet_edge_warp(m_border, cursorPos, QPoint(area.width(), area.height()), beside != oldDesktop, desktop != beside));
        auto unblockPush = [this] {
            m_pushBackBlocked = false;
        };
        QObject::connect(QCoreApplication::eventDispatcher(), &QAbstractEventDispatcher::aboutToBlock, this, unblockPush, Qt::SingleShotConnection);
    }
}

void Edge::pushCursorBack(const QPoint &cursorPos)
{
    if (m_pushBackBlocked) {
        return;
    }
    const QSize &distance = edges()->cursorPushBackDistance();
    if (distance.isEmpty()) {
        return;
    }

    input()->pointer()->warp(Facet::facet_edge_push(m_border, cursorPos, QPoint(distance.width(), distance.height())));
}

void Edge::setGeometry(const Rect &geometry)
{
    if (m_geometry == geometry) {
        return;
    }
    m_geometry = geometry;
    m_approachGeometry = Facet::facet_edge_strip(m_border, m_geometry, m_edges->cornerOffset());

    if (isScreenEdge()) {
        m_gesture->setGeometry(m_geometry);
    }
}

void Edge::checkBlocking()
{
    Window *client = Workspace::self()->activeWindow();
    const bool newValue = (!m_edges->remainActiveOnFullscreen() || m_client) && client && client->isFullScreen() && client->frameGeometry().contains(m_geometry.center()) && !(effects && effects->hasActiveFullScreenEffect());
    if (newValue == m_blocked) {
        return;
    }
    const bool wasTouch = activatesForTouchGesture();
    m_blocked = newValue;
    if (m_blocked && m_approaching) {
        stopApproaching();
    }
    if (wasTouch != activatesForTouchGesture()) {
        Q_EMIT activatesForTouchGestureChanged();
    }
}

void Edge::activate()
{
    if (activatesForTouchGesture()) {
        m_edges->gestureRecognizer()->addGesture(m_gesture.get());
    }
}

void Edge::deactivate()
{
    m_edges->gestureRecognizer()->removeGesture(m_gesture.get());
}

void Edge::startApproaching()
{
    if (m_approaching) {
        return;
    }
    m_approaching = true;
    m_lastApproachingFactor = 0;
    Q_EMIT approaching(border(), 0.0, m_approachGeometry);
}

void Edge::stopApproaching()
{
    if (!m_approaching) {
        return;
    }
    m_approaching = false;
    m_lastApproachingFactor = 0;
    Q_EMIT approaching(border(), 0.0, m_approachGeometry);
}

void Edge::updateApproaching(const QPointF &point)
{
    const int factor = Facet::facet_edge_progress(m_border, m_approachGeometry, point.x(), point.y(), m_edges->cornerOffset());
    if (factor < 0) {
        stopApproaching();
    } else if (m_lastApproachingFactor != factor) {
        m_lastApproachingFactor = factor;
        Q_EMIT approaching(border(), m_lastApproachingFactor / 256.0, m_approachGeometry);
    }
}

void Edge::setBorder(ElectricBorder border)
{
    m_border = border;
    switch (m_border) {
    case ElectricTop:
        m_gesture->setDirection(SwipeDirection::Down);
        break;
    case ElectricRight:
        m_gesture->setDirection(SwipeDirection::Left);
        break;
    case ElectricBottom:
        m_gesture->setDirection(SwipeDirection::Up);
        break;
    case ElectricLeft:
        m_gesture->setDirection(SwipeDirection::Right);
        break;
    default:
        break;
    }
}

void Edge::setTouchAction(ElectricBorderAction action)
{
    const bool wasTouch = activatesForTouchGesture();
    m_touchAction = action;
    if (wasTouch != activatesForTouchGesture()) {
        Q_EMIT activatesForTouchGestureChanged();
    }
}

void Edge::setClient(Window *client)
{
    const bool wasTouch = activatesForTouchGesture();
    m_client = client;
    if (wasTouch != activatesForTouchGesture()) {
        Q_EMIT activatesForTouchGestureChanged();
    }
}

void Edge::setOutput(LogicalOutput *output)
{
    m_output = output;
}

LogicalOutput *Edge::output() const
{
    return m_output;
}

/**********************************************************
 * ScreenEdges
 *********************************************************/

ScreenEdges::ScreenEdges()
    : m_desktopSwitching(false)
    , m_desktopSwitchingMovingClients(false)
    , m_timeThreshold(0)
    , m_reactivateThreshold(0)
    , m_virtualDesktopLayout({})
    , m_configWatcher(KConfigWatcher::create(kwinApp()->config()))
    , m_actionTopLeft(ElectricActionNone)
    , m_actionTop(ElectricActionNone)
    , m_actionTopRight(ElectricActionNone)
    , m_actionRight(ElectricActionNone)
    , m_actionBottomRight(ElectricActionNone)
    , m_actionBottom(ElectricActionNone)
    , m_actionBottomLeft(ElectricActionNone)
    , m_actionLeft(ElectricActionNone)
    , m_cornerOffset(40)
    , m_touchTarget(8)
    , m_gestureRecognizer(std::make_unique<ScreenEdgeGestureRecognizer>())
{
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this](const KConfigGroup &group, const QByteArrayList &names) {
        if (group.name() == QLatin1StringView("ScreenEdges") && names.contains(QByteArrayLiteral("TouchTarget"))) {
            const int newTouchTarget = group.readEntry("TouchTarget", 8);
            if (newTouchTarget != m_touchTarget) {
                m_touchTarget = newTouchTarget;
                recreateEdges();
            }
        }
    });
}

ScreenEdges::~ScreenEdges()
{
}

void ScreenEdges::init()
{
    reconfigure();
    updateLayout();
    recreateEdges();
}
static ElectricBorderAction electricBorderAction(const QString &name)
{
    QString lowerName = name.toLower();
    if (lowerName == QLatin1StringView("showdesktop")) {
        return ElectricActionShowDesktop;
    } else if (lowerName == QLatin1StringView("lockscreen")) {
        return ElectricActionLockScreen;
    } else if (lowerName == QLatin1StringView("krunner")) {
        return ElectricActionKRunner;
    } else if (lowerName == QLatin1StringView("activitymanager")) {
        return ElectricActionActivityManager;
    } else if (lowerName == QLatin1StringView("applicationlauncher")) {
        return ElectricActionApplicationLauncher;
    }
    return ElectricActionNone;
}

void ScreenEdges::reconfigure()
{
    if (!m_config) {
        return;
    }
    KConfigGroup screenEdgesConfig = m_config->group(QStringLiteral("ScreenEdges"));
    setRemainActiveOnFullscreen(screenEdgesConfig.readEntry("RemainActiveOnFullscreen", false));
    int touchTarget = screenEdgesConfig.readEntry("TouchTarget", 8);
    if (touchTarget != m_touchTarget) {
        m_touchTarget = touchTarget;
        recreateEdges();
    }

    // TODO: migrate settings to a group ScreenEdges
    KConfigGroup windowsConfig = m_config->group(QStringLiteral("Windows"));
    setTimeThreshold(std::chrono::milliseconds(windowsConfig.readEntry("ElectricBorderDelay", 75)));
    setReActivationThreshold(std::max(timeThreshold() + 50ms, std::chrono::milliseconds(windowsConfig.readEntry("ElectricBorderCooldown", 350))));
    int desktopSwitching = windowsConfig.readEntry("ElectricBorders", static_cast<int>(ElectricDisabled));
    if (desktopSwitching == ElectricDisabled) {
        setDesktopSwitching(false);
        setDesktopSwitchingMovingClients(false);
    } else if (desktopSwitching == ElectricMoveOnly) {
        setDesktopSwitching(false);
        setDesktopSwitchingMovingClients(true);
    } else if (desktopSwitching == ElectricAlways) {
        setDesktopSwitching(true);
        setDesktopSwitchingMovingClients(true);
    }
    const int pushBack = windowsConfig.readEntry("ElectricBorderPushbackPixels", 1);
    m_cursorPushBackDistance = QSize(pushBack, pushBack);
    setAllScreenCorners(windowsConfig.readEntry("ElectricBorderAllScreenCorner", true));

    KConfigGroup borderConfig = m_config->group(QStringLiteral("ElectricBorders"));
    setActionForBorder(ElectricTopLeft, &m_actionTopLeft,
                       electricBorderAction(borderConfig.readEntry("TopLeft", "None")));
    setActionForBorder(ElectricTop, &m_actionTop,
                       electricBorderAction(borderConfig.readEntry("Top", "None")));
    setActionForBorder(ElectricTopRight, &m_actionTopRight,
                       electricBorderAction(borderConfig.readEntry("TopRight", "None")));
    setActionForBorder(ElectricRight, &m_actionRight,
                       electricBorderAction(borderConfig.readEntry("Right", "None")));
    setActionForBorder(ElectricBottomRight, &m_actionBottomRight,
                       electricBorderAction(borderConfig.readEntry("BottomRight", "None")));
    setActionForBorder(ElectricBottom, &m_actionBottom,
                       electricBorderAction(borderConfig.readEntry("Bottom", "None")));
    setActionForBorder(ElectricBottomLeft, &m_actionBottomLeft,
                       electricBorderAction(borderConfig.readEntry("BottomLeft", "None")));
    setActionForBorder(ElectricLeft, &m_actionLeft,
                       electricBorderAction(borderConfig.readEntry("Left", "None")));

    borderConfig = m_config->group(QStringLiteral("TouchEdges"));
    setActionForTouchBorder(ElectricTop, electricBorderAction(borderConfig.readEntry("Top", "None")));
    setActionForTouchBorder(ElectricRight, electricBorderAction(borderConfig.readEntry("Right", "None")));
    setActionForTouchBorder(ElectricBottom, electricBorderAction(borderConfig.readEntry("Bottom", "None")));
    setActionForTouchBorder(ElectricLeft, electricBorderAction(borderConfig.readEntry("Left", "None")));
}

void ScreenEdges::setActionForBorder(ElectricBorder border, ElectricBorderAction *oldValue, ElectricBorderAction newValue)
{
    if (*oldValue == newValue) {
        return;
    }
    if (*oldValue == ElectricActionNone) {
        // have to reserve
        for (const auto &edge : m_edges) {
            if (edge->border() == border) {
                edge->reserve();
            }
        }
    }
    if (newValue == ElectricActionNone) {
        // have to unreserve
        for (const auto &edge : m_edges) {
            if (edge->border() == border) {
                edge->unreserve();
            }
        }
    }
    *oldValue = newValue;
    // update action on all Edges for given border
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->setAction(newValue);
        }
    }
}

void ScreenEdges::setActionForTouchBorder(ElectricBorder border, ElectricBorderAction newValue)
{
    auto it = m_touchCallbacks.find(border);
    ElectricBorderAction oldValue = ElectricActionNone;
    if (it != m_touchCallbacks.end()) {
        oldValue = it.value();
    }
    if (oldValue == newValue) {
        return;
    }
    if (oldValue == ElectricActionNone) {
        // have to reserve
        for (const auto &edge : m_edges) {
            if (edge->border() == border) {
                edge->reserve();
            }
        }
    }
    if (newValue == ElectricActionNone) {
        // have to unreserve
        for (const auto &edge : m_edges) {
            if (edge->border() == border) {
                edge->unreserve();
            }
        }

        m_touchCallbacks.erase(it);
    } else {
        m_touchCallbacks.insert(border, newValue);
    }
    // update action on all Edges for given border
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->setTouchAction(newValue);
        }
    }
}

void ScreenEdges::updateLayout()
{
    const QSize desktopMatrix = VirtualDesktopManager::self()->grid().size();
    Qt::Orientations newLayout = {};
    if (desktopMatrix.width() > 1) {
        newLayout |= Qt::Horizontal;
    }
    if (desktopMatrix.height() > 1) {
        newLayout |= Qt::Vertical;
    }
    if (newLayout == m_virtualDesktopLayout) {
        return;
    }
    if (isDesktopSwitching()) {
        reserveDesktopSwitching(false, m_virtualDesktopLayout);
    }
    m_virtualDesktopLayout = newLayout;
    if (isDesktopSwitching()) {
        reserveDesktopSwitching(true, m_virtualDesktopLayout);
    }
}

bool ScreenEdges::remainActiveOnFullscreen() const
{
    return m_remainActiveOnFullscreen;
}

void ScreenEdges::recreateEdges()
{
    std::vector<std::unique_ptr<Edge>> oldEdges = std::move(m_edges);
    m_edges.clear();
    const Rect fullArea = workspace()->geometry();
    Region processedRegion;

    const auto outputs = workspace()->outputs();
    QList<Rect> geometries;
    for (LogicalOutput *output : outputs) {
        geometries.append(output->geometry());
    }
    for (LogicalOutput *output : outputs) {
        const Region screen = Region(output->geometry()).subtracted(processedRegion);
        processedRegion += screen;
        for (const Rect &screenPart : screen.rects()) {
            const Facet::EdgeScreen part{screenPart, fullArea, m_cornerOffset, m_touchTarget, isAllScreenCorners()};
            for (ElectricBorder border : {ElectricLeft, ElectricRight, ElectricTop, ElectricBottom}) {
                const auto found = Facet::facet_edges_side(part, border, geometries.constData(), geometries.size());
                for (const auto &[edge, geometry] : std::span(found.parts, found.len)) {
                    m_edges.push_back(createEdge(ElectricBorder(edge), geometry, output));
                }
            }
        }

        if (isAllScreenCorners()) {
            for (ElectricBorder corner : {ElectricTopLeft, ElectricTopRight, ElectricBottomLeft, ElectricBottomRight}) {
                m_edges.push_back(createEdge(corner, Facet::facet_edge_strip(corner, output->geometry(), m_touchTarget), output));
            }
        }
    }
    auto split = std::partition(oldEdges.begin(), oldEdges.end(), [](const auto &edge) {
        return !edge->client();
    });
    // copy over the effect/script reservations from the old edges
    for (const auto &edge : m_edges) {
        for (const auto &oldEdge : std::span(oldEdges.begin(), split)) {
            if (oldEdge->border() != edge->border()) {
                continue;
            }
            const QHash<QObject *, QByteArray> &callbacks = oldEdge->callBacks();
            for (auto callback = callbacks.begin(); callback != callbacks.end(); callback++) {
                edge->reserve(callback.key(), callback.value().constData());
            }
            const auto touchCallBacks = oldEdge->touchCallBacks();
            for (auto c : touchCallBacks) {
                edge->reserveTouchCallBack(c);
            }
        }
    }
    // copy over the window reservations from the old edges
    for (const auto &oldEdge : std::span(split, oldEdges.end())) {
        if (!reserve(oldEdge->client(), oldEdge->border())) {
            oldEdge->client()->showOnScreenEdge();
        }
    }
}

std::unique_ptr<Edge> ScreenEdges::createEdge(ElectricBorder border, const Rect &geometry, LogicalOutput *output, bool createAction)
{
    std::unique_ptr<Edge> edge = std::make_unique<Edge>(this);
    // Edges can not have negative size.
    Q_ASSERT(geometry.width() >= 0);
    Q_ASSERT(geometry.height() >= 0);

    edge->setBorder(border);
    edge->setGeometry(geometry);
    edge->setOutput(output);
    if (createAction) {
        const ElectricBorderAction action = actionForEdge(edge.get());
        if (action != KWin::ElectricActionNone) {
            edge->reserve();
            edge->setAction(action);
        }
        const ElectricBorderAction touchAction = actionForTouchEdge(edge.get());
        if (touchAction != KWin::ElectricActionNone) {
            edge->reserve();
            edge->setTouchAction(touchAction);
        }
    }
    if (isDesktopSwitching()) {
        if (edge->isCorner()) {
            edge->reserve();
        } else {
            if ((m_virtualDesktopLayout & Qt::Horizontal) && (edge->isLeft() || edge->isRight())) {
                edge->reserve();
            }
            if ((m_virtualDesktopLayout & Qt::Vertical) && (edge->isTop() || edge->isBottom())) {
                edge->reserve();
            }
        }
    }
    edge->checkBlocking();
    connect(edge.get(), &Edge::approaching, this, &ScreenEdges::approaching);
    return edge;
}

ElectricBorderAction ScreenEdges::actionForEdge(Edge *edge) const
{
    switch (edge->border()) {
    case ElectricTopLeft:
        return m_actionTopLeft;
    case ElectricTop:
        return m_actionTop;
    case ElectricTopRight:
        return m_actionTopRight;
    case ElectricRight:
        return m_actionRight;
    case ElectricBottomRight:
        return m_actionBottomRight;
    case ElectricBottom:
        return m_actionBottom;
    case ElectricBottomLeft:
        return m_actionBottomLeft;
    case ElectricLeft:
        return m_actionLeft;
    default:
        // fall through
        break;
    }
    return ElectricActionNone;
}

ElectricBorderAction ScreenEdges::actionForTouchEdge(Edge *edge) const
{
    auto it = m_touchCallbacks.find(edge->border());
    if (it != m_touchCallbacks.end()) {
        return it.value();
    }
    return ElectricActionNone;
}

ElectricBorderAction ScreenEdges::actionForTouchBorder(ElectricBorder border) const
{
    return m_touchCallbacks.value(border);
}

ScreenEdgeGestureRecognizer *ScreenEdges::gestureRecognizer() const
{
    return m_gestureRecognizer.get();
}

void ScreenEdges::reserveDesktopSwitching(bool isToReserve, Qt::Orientations o)
{
    if (!o) {
        return;
    }
    for (const auto &edge : m_edges) {
        if (edge->isCorner()) {
            isToReserve ? edge->reserve() : edge->unreserve();
        } else {
            if ((m_virtualDesktopLayout & Qt::Horizontal) && (edge->isLeft() || edge->isRight())) {
                isToReserve ? edge->reserve() : edge->unreserve();
            }
            if ((m_virtualDesktopLayout & Qt::Vertical) && (edge->isTop() || edge->isBottom())) {
                isToReserve ? edge->reserve() : edge->unreserve();
            }
        }
    }
}

void ScreenEdges::reserve(ElectricBorder border, QObject *object, const char *slot)
{
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->reserve(object, slot);
        }
    }
}

void ScreenEdges::unreserve(ElectricBorder border, QObject *object)
{
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->unreserve(object);
        }
    }
}

bool ScreenEdges::reserve(Window *client, ElectricBorder border)
{
    const auto it = std::remove_if(m_edges.begin(), m_edges.end(), [client](const auto &edge) {
        return edge->client() == client;
    });
    const bool hadBorder = it != m_edges.end();
    m_edges.erase(it, m_edges.end());

    if (border != ElectricNone) {
        return createEdgeForClient(client, border);
    } else {
        return hadBorder;
    }
}

void ScreenEdges::reserveTouch(ElectricBorder border, QAction *action, TouchCallback::CallbackFunction callback)
{
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->reserveTouchCallBack(action, callback);
        }
    }
}

void ScreenEdges::unreserveTouch(ElectricBorder border, QAction *action)
{
    for (const auto &edge : m_edges) {
        if (edge->border() == border) {
            edge->unreserveTouchCallBack(action);
        }
    }
}

bool ScreenEdges::createEdgeForClient(Window *client, ElectricBorder border)
{
    if (client->isDeleted()) {
        return false;
    }

    LogicalOutput *output = client->output();
    Rect geometry;
    if (!Facet::facet_edge_panel(border, output->geometry(), client->frameGeometry(), geometry)) {
        return false;
    }

    const auto &edge = m_edges.emplace_back(createEdge(border, geometry, output, false));
    edge->setClient(client);
    edge->reserve();
    connect(client, &Window::closed, edge.get(), [this, client]() {
        deleteEdgeForClient(client);
    });
    return true;
}

void ScreenEdges::deleteEdgeForClient(Window *window)
{
    const auto it = std::remove_if(m_edges.begin(), m_edges.end(), [window](const auto &edge) {
        return edge->client() == window;
    });
    m_edges.erase(it, m_edges.end());
}

bool ScreenEdges::inApproachGeometry(const QPoint &pos) const
{
    for (const auto &edge : m_edges) {
        if (edge->approachGeometry().contains(pos)) {
            return true;
        }
    }
    return false;
}

void ScreenEdges::handlePointerMotion(const QPointF &pos, std::chrono::microseconds timestamp)
{
    bool activatedForClient = false;
    for (const auto &edge : m_edges) {
        if (!edge->isReserved() || edge->isBlocked()) {
            continue;
        }
        if (!edge->activatesForPointer()) {
            if (edge->isApproaching()) {
                edge->stopApproaching();
            }
            continue;
        }
        if (edge->client() && effects->activeFullScreenEffect()) {
            if (edge->isApproaching()) {
                edge->stopApproaching();
            }
            continue;
        }
        if (edge->approachGeometry().contains(pos.toPoint())) {
            if (!edge->isApproaching()) {
                edge->startApproaching();
            } else {
                edge->updateApproaching(pos);
            }
        } else {
            if (edge->isApproaching()) {
                edge->stopApproaching();
            }
        }
        // always send event to all edges so that they can update their state
        if (edge->check(pos.toPoint(), timestamp)) {
            if (edge->client()) {
                activatedForClient = true;
            }
        }
    }
    if (activatedForClient) {
        for (const auto &edge : m_edges) {
            if (edge->client()) {
                edge->markAsTriggered(pos.toPoint(), timestamp);
            }
        }
    }
}

void ScreenEdges::setRemainActiveOnFullscreen(bool remainActive)
{
    m_remainActiveOnFullscreen = remainActive;
}

const std::vector<std::unique_ptr<Edge>> &ScreenEdges::edges() const
{
    return m_edges;
}

void ScreenEdges::checkBlocking()
{
    for (const auto &edge : m_edges) {
        edge->checkBlocking();
    }
}

} // namespace

#include "moc_screenedge.cpp"
