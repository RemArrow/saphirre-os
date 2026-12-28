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
#include "facet/edgeuse.h"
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

// Says so if fingers can use the edge after the change and couldn't before, or the other way around.
static void changeForTouch(Edge *edge, const auto &change)
{
    const bool before = edge->activatesForTouchGesture();
    change();
    if (before != edge->activatesForTouchGesture()) {
        Q_EMIT edge->activatesForTouchGestureChanged();
    }
}

static bool hasAction(const QList<TouchCallback> &callbacks, QAction *action)
{
    return std::ranges::contains(callbacks, action, &TouchCallback::touchUpAction);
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
    reserveTouchCallBack(TouchCallback(action, callback));
}

void Edge::reserveTouchCallBack(const TouchCallback &callback)
{
    if (hasAction(m_touchCallbacks, callback.touchUpAction())) {
        return;
    }
    connect(callback.touchUpAction(), &QAction::destroyed, this, [this, callback]() {
        unreserveTouchCallBack(callback.touchUpAction());
    });
    changeForTouch(this, [&] {
        m_touchCallbacks << callback;
    });
    reserve();
}

void Edge::unreserveTouchCallBack(QAction *action)
{
    if (!hasAction(m_touchCallbacks, action)) {
        return;
    }
    changeForTouch(this, [&] {
        m_touchCallbacks.removeIf([action](const TouchCallback &callback) {
            return callback.touchUpAction() == action;
        });
    });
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
    const Window *held = workspace()->moveResizeWindow();
    const bool moving = held && !held->isInteractiveResize();
    const auto leadsOn = [this] {
        VirtualDesktopManager *vds = VirtualDesktopManager::self();
        VirtualDesktop *desktop = vds->currentDesktop(m_output);
        const bool wrap = options->isRollOverDesktops();
        return (isLeft() && vds->toLeft(desktop, wrap) != desktop)
            || (isRight() && vds->toRight(desktop, wrap) != desktop)
            || (isBottom() && vds->below(desktop, wrap) != desktop)
            || (isTop() && vds->above(desktop, wrap) != desktop);
    };
    return Facet::facet_edge_ready({
        .confined = input()->pointer()->isConstrained(),
        .dragging = waylandServer()->seat()->isDragPointer(),
        .pressed = input()->pointer()->areButtonsPressed(),
        .moving = moving,
        .switching = m_edges->isDesktopSwitching(),
        .leadsOn = (m_edges->isDesktopSwitching() || (m_edges->isDesktopSwitchingMovingClients() && moving)) && leadsOn(),
        .panel = m_client != nullptr,
        .callbacks = !m_callBacks.isEmpty(),
        .action = m_action,
    });
}

bool Edge::activatesForTouchGesture() const
{
    return Facet::facet_edge_touchable(m_border, m_blocked, m_client || !m_touchCallbacks.isEmpty(), m_touchAction);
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
    const Window *held = Workspace::self()->moveResizeWindow();
    auto use = Facet::facet_edge_use(held, held && held->isInteractiveResize(), edges()->isDesktopSwitchingMovingClients(), m_client);
    if (use == Facet::EdgeUse::Panel) {
        pushCursorBack(cursorPos);
        m_client->showOnScreenEdge();
        unreserve();
    } else if (use == Facet::EdgeUse::Action) {
        // Whoever has reserved the edge, for example a panel that hides, comes before other desktops.
        if (handlePointerAction() || handleByCallback()) {
            pushCursorBack(cursorPos);
        } else if (edges()->isDesktopSwitching()) {
            use = Facet::EdgeUse::Desktop;
        }
    }
    if (use == Facet::EdgeUse::Desktop) {
        switchDesktop(cursorPos);
    }
}

static bool callMethod(const QString &service, const QString &path, const QString &interface, const QString &method)
{
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(service, path, interface, method));
    return true;
}

bool Edge::handleAction(ElectricBorderAction action)
{
    switch (action) {
    case ElectricActionShowDesktop:
        Workspace::self()->setShowingDesktop(!Workspace::self()->showingDesktop());
        return true;
    case ElectricActionLockScreen: {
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
    case ElectricActionKRunner:
        return callMethod(QStringLiteral("org.kde.krunner"), QStringLiteral("/App"), QStringLiteral("org.kde.krunner.App"), QStringLiteral("display"));
    case ElectricActionActivityManager:
        return callMethod(QStringLiteral("org.kde.plasmashell"), QStringLiteral("/PlasmaShell"), QStringLiteral("org.kde.PlasmaShell"), QStringLiteral("toggleActivityManager"));
    case ElectricActionApplicationLauncher:
        return callMethod(QStringLiteral("org.kde.plasmashell"), QStringLiteral("/PlasmaShell"), QStringLiteral("org.kde.PlasmaShell"), QStringLiteral("activateLauncherMenu"));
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
    changeForTouch(this, [&] {
        m_blocked = newValue;
        if (m_blocked) {
            stopApproaching();
        }
    });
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
    // Fingers can't use corners.
    if (const auto direction = SwipeDirection(Facet::facet_edge_swipe(border)); direction != SwipeDirection::Invalid) {
        m_gesture->setDirection(direction);
    }
}

void Edge::setTouchAction(ElectricBorderAction action)
{
    changeForTouch(this, [&] {
        m_touchAction = action;
    });
}

void Edge::setClient(Window *client)
{
    changeForTouch(this, [&] {
        m_client = client;
    });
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

static ElectricBorderAction electricBorderAction(const KConfigGroup &config, const char *border)
{
    return ElectricBorderAction(Facet::facet_edge_action(config.readEntry(border, "None")));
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
    Facet::EdgeSettings settings{.always = m_desktopSwitching, .withWindows = m_desktopSwitchingMovingClients};
    Facet::facet_edge_settings(settings, windowsConfig.readEntry("ElectricBorderDelay", 75), windowsConfig.readEntry("ElectricBorderCooldown", 350), windowsConfig.readEntry("ElectricBorders", 0));
    setTimeThreshold(std::chrono::milliseconds(settings.delay));
    setReActivationThreshold(std::chrono::milliseconds(settings.cooldown));
    setDesktopSwitching(settings.always);
    setDesktopSwitchingMovingClients(settings.withWindows);
    const int pushBack = windowsConfig.readEntry("ElectricBorderPushbackPixels", 1);
    m_cursorPushBackDistance = QSize(pushBack, pushBack);
    setAllScreenCorners(windowsConfig.readEntry("ElectricBorderAllScreenCorner", true));

    const std::tuple<ElectricBorder, const char *, ElectricBorderAction &> borders[]{
        {ElectricTopLeft, "TopLeft", m_actionTopLeft},
        {ElectricTop, "Top", m_actionTop},
        {ElectricTopRight, "TopRight", m_actionTopRight},
        {ElectricRight, "Right", m_actionRight},
        {ElectricBottomRight, "BottomRight", m_actionBottomRight},
        {ElectricBottom, "Bottom", m_actionBottom},
        {ElectricBottomLeft, "BottomLeft", m_actionBottomLeft},
        {ElectricLeft, "Left", m_actionLeft},
    };
    const KConfigGroup pointer = m_config->group(QStringLiteral("ElectricBorders")), touch = m_config->group(QStringLiteral("TouchEdges"));
    for (const auto &[border, name, action] : borders) {
        setActionForBorder(border, &action, electricBorderAction(pointer, name));
    }
    for (const auto &[border, name, action] : borders) {
        if (Facet::facet_edge_swipe(border)) {
            setActionForTouchBorder(border, electricBorderAction(touch, name));
        }
    }
}

// An edge with an action is reserved, one without isn't.
static void changeAction(const std::vector<std::unique_ptr<Edge>> &edges, ElectricBorder border, ElectricBorderAction oldValue, ElectricBorderAction newValue, void (Edge::*setAction)(ElectricBorderAction))
{
    // First that is true for the edge of every screen, and only then they get their action.
    for (const bool reserving : {true, false}) {
        for (const auto &edge : edges) {
            if (edge->border() != border) {
                continue;
            }
            if (!reserving) {
                (edge.get()->*setAction)(newValue);
            } else if (oldValue == ElectricActionNone) {
                edge->reserve();
            } else if (newValue == ElectricActionNone) {
                edge->unreserve();
            }
        }
    }
}

void ScreenEdges::setActionForBorder(ElectricBorder border, ElectricBorderAction *oldValue, ElectricBorderAction newValue)
{
    if (const auto old = std::exchange(*oldValue, newValue); old != newValue) {
        changeAction(m_edges, border, old, newValue, &Edge::setAction);
    }
}

void ScreenEdges::setActionForTouchBorder(ElectricBorder border, ElectricBorderAction newValue)
{
    const ElectricBorderAction oldValue = m_touchCallbacks.value(border, ElectricActionNone);
    if (oldValue == newValue) {
        return;
    }
    if (newValue == ElectricActionNone) {
        m_touchCallbacks.remove(border);
    } else {
        m_touchCallbacks.insert(border, newValue);
    }
    changeAction(m_edges, border, oldValue, newValue, &Edge::setTouchAction);
}

void ScreenEdges::updateLayout()
{
    const QSize grid = VirtualDesktopManager::self()->grid().size();
    const auto newLayout = Qt::Orientations().setFlag(Qt::Horizontal, grid.width() > 1).setFlag(Qt::Vertical, grid.height() > 1);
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

static bool leadsToDesktops(ElectricBorder border, Qt::Orientations layout)
{
    return Facet::facet_edge_switches(border, layout & Qt::Horizontal, layout & Qt::Vertical);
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
    if (isDesktopSwitching() && leadsToDesktops(border, m_virtualDesktopLayout)) {
        edge->reserve();
    }
    edge->checkBlocking();
    connect(edge.get(), &Edge::approaching, this, &ScreenEdges::approaching);
    return edge;
}

ElectricBorderAction ScreenEdges::actionForEdge(Edge *edge) const
{
    const ElectricBorderAction actions[]{m_actionTop, m_actionTopRight, m_actionRight, m_actionBottomRight, m_actionBottom, m_actionBottomLeft, m_actionLeft, m_actionTopLeft};
    return edge->border() < ELECTRIC_COUNT ? actions[edge->border()] : ElectricActionNone;
}

ElectricBorderAction ScreenEdges::actionForTouchEdge(Edge *edge) const
{
    return actionForTouchBorder(edge->border());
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
        if (leadsToDesktops(edge->border(), m_virtualDesktopLayout)) {
            isToReserve ? edge->reserve() : edge->unreserve();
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
    return std::ranges::any_of(m_edges, [&pos](const auto &edge) {
        return edge->approachGeometry().contains(pos);
    });
}

void ScreenEdges::handlePointerMotion(const QPointF &pos, std::chrono::microseconds timestamp)
{
    bool activatedForClient = false;
    for (const auto &edge : m_edges) {
        if (!edge->isReserved() || edge->isBlocked()) {
            continue;
        }
        if (!edge->activatesForPointer() || (edge->client() && effects && effects->activeFullScreenEffect())) {
            edge->stopApproaching();
            continue;
        }
        if (!edge->approachGeometry().contains(pos.toPoint())) {
            edge->stopApproaching();
        } else if (!edge->isApproaching()) {
            edge->startApproaching();
        } else {
            edge->updateApproaching(pos);
        }
        // always send event to all edges so that they can update their state
        if (edge->check(pos.toPoint(), timestamp) && edge->client()) {
            activatedForClient = true;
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
