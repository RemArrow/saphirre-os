/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2013, 2016 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2023 Harald Sitter <sitter@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "pointer_input.h"

#include "config-kwin.h"

#include "core/inputdevice.h"
#include "core/output.h"
#include "core/regionbridge.h"
#include "cursorsource.h"
#include "decorations/decoratedwindow.h"
#include "effect/effecthandler.h"
#include "facet/aim.h"
#include "facet/look.h"
#include "input_event.h"
#include "input_event_spy.h"
#include "mousebuttons.h"
#include "osd.h"
#include "screenedge.h"
#include "wayland/abstract_data_source.h"
#include "wayland/display.h"
#include "wayland/pointer.h"
#include "wayland/pointerconstraints_v1.h"
#include "wayland/pointerwarp_v1.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
// KDecoration
#include <KDecoration3/Decoration>
// screenlocker
#if KWIN_BUILD_SCREENLOCKER
#include "locker/locker.h"
#endif

#include <KLocalizedString>

#include <QHoverEvent>
#include <QVarLengthArray>
#include <QWindow>

#include <linux/input.h>

#include <cmath>

namespace KWin
{

static bool screenContainsPos(const QPointF &pos)
{
    const auto outputs = workspace()->outputs();
    return std::ranges::any_of(outputs, [at = flooredPoint(pos)](const LogicalOutput *output) {
        return output->geometry().contains(at);
    });
}

PointerInputRedirection::PointerInputRedirection(InputRedirection *parent)
    : InputDeviceHandler(parent)
    , m_cursor(nullptr)
    , m_barrier(std::make_unique<Facet::Barrier>())
{
}

PointerInputRedirection::~PointerInputRedirection() = default;

CursorTheme PointerInputRedirection::cursorTheme() const
{
    return m_cursor->theme();
}

void PointerInputRedirection::init()
{
    Q_ASSERT(!inited());
    waylandServer()->seat()->setHasPointer(input()->hasPointer());
    connect(input(), &InputRedirection::hasPointerChanged,
            waylandServer()->seat(), &SeatInterface::setHasPointer);

    m_cursor = new CursorImage(this);
    setInited(true);
    InputDeviceHandler::init();

    if (!input()->hasPointer()) {
        Cursors::self()->hideCursor();
    }
    connect(input(), &InputRedirection::hasPointerChanged, this, []() {
        if (input()->hasPointer()) {
            Cursors::self()->showCursor();
        } else {
            Cursors::self()->hideCursor();
        }
    });

    connect(m_cursor, &CursorImage::changed, Cursors::self()->mouse(), [this] {
        Cursors::self()->mouse()->setSource(m_cursor->source());
        m_cursor->updateCursorOutputs(m_pos);
    });
    Q_EMIT m_cursor->changed();

    connect(workspace(), &Workspace::outputsChanged, this, &PointerInputRedirection::updateAfterScreenChange);
#if KWIN_BUILD_SCREENLOCKER
    if (kwinApp()->supportsLockScreen()) {
        connect(ScreenLocker::Locker::self(), &ScreenLocker::Locker::lockStateChanged, this, [this]() {
            if (waylandServer()->seat()->hasPointer()) {
                waylandServer()->seat()->cancelPointerPinchGesture();
                waylandServer()->seat()->cancelPointerSwipeGesture();
            }
            update();
        });
    }
#endif
    connect(workspace(), &QObject::destroyed, this, [this] {
        setInited(false);
    });
    connect(waylandServer(), &QObject::destroyed, this, [this] {
        setInited(false);
    });
    connect(waylandServer()->seat(), &SeatInterface::dragEnded, this, [this]() {
        // need to force a focused pointer change
        setFocus(nullptr);
        update();
    });
    // connect the move resize of all window
    auto setupMoveResizeConnection = [this](Window *window) {
        connect(window, &Window::interactiveMoveResizeStarted, this, &PointerInputRedirection::updateOnStartMoveResize);
        connect(window, &Window::interactiveMoveResizeFinished, this, &PointerInputRedirection::update);
    };
    const auto clients = workspace()->windows();
    std::for_each(clients.begin(), clients.end(), setupMoveResizeConnection);
    connect(workspace(), &Workspace::windowAdded, this, setupMoveResizeConnection);

    // warp the cursor to center of screen containing the workspace center
    if (const LogicalOutput *output = workspace()->outputAt(workspace()->geometry().center())) {
        warp(output->geometry().center());
    }
    updateAfterScreenChange();

    connect(waylandServer()->pointerWarp(), &PointerWarpV1::warpRequested, this, [](SurfaceInterface *surface, PointerInterface *pointer, const QPointF &point, uint32_t serial) {
        if (serial != waylandServer()->seat()->pointer()->focusedSerial()) {
            return;
        }
        if (!surface->boundingRect().contains(point)) {
            return;
        }
        Window *window = waylandServer()->findWindow(surface->mainSurface());
        if (!window) {
            return;
        }
        input()->pointer()->warp(window->mapFromLocal(surface->mapToMainSurface(point)));
    });
}

void PointerInputRedirection::updateOnStartMoveResize()
{
    breakPointerConstraints(focus() ? focus()->surface() : nullptr);
    disconnectPointerConstraintsConnection();
    setFocus(nullptr);
}

void PointerInputRedirection::updateToReset()
{
    if (decoration()) {
        QHoverEvent event(QEvent::HoverLeave, QPointF(), QPointF());
        QCoreApplication::instance()->sendEvent(decoration()->decoration(), &event);
        setDecoration(nullptr);
    }
    if (focus()) {
        if (focus()->isClient()) {
            focus()->pointerLeaveEvent();
        }
        disconnect(m_focusGeometryConnection);
        m_focusGeometryConnection = QMetaObject::Connection();
        breakPointerConstraints(focus()->surface());
        disconnectPointerConstraintsConnection();
        setFocus(nullptr);
    }
}

class PositionUpdateBlocker
{
public:
    PositionUpdateBlocker(PointerInputRedirection *pointer)
        : m_pointer(pointer)
    {
        s_counter++;
    }
    ~PositionUpdateBlocker()
    {
        s_counter--;
        if (s_counter == 0) {
            if (!s_scheduledPositions.isEmpty()) {
                const auto pos = s_scheduledPositions.takeFirst();
                m_pointer->processMotionInternal(pos.pos, pos.delta, pos.deltaNonAccelerated, pos.time, nullptr, pos.type);
            }
        }
    }

    static bool isPositionBlocked()
    {
        return s_counter > 0;
    }

    static void schedulePosition(const QPointF &pos, const QPointF &delta, const QPointF &deltaNonAccelerated, std::chrono::microseconds time, PointerInputRedirection::MotionType type)
    {
        s_scheduledPositions.append({pos, delta, deltaNonAccelerated, time, type});
    }

private:
    static int s_counter;
    struct ScheduledPosition
    {
        QPointF pos;
        QPointF delta;
        QPointF deltaNonAccelerated;
        std::chrono::microseconds time;
        PointerInputRedirection::MotionType type;
    };
    static QList<ScheduledPosition> s_scheduledPositions;

    PointerInputRedirection *m_pointer;
};

int PositionUpdateBlocker::s_counter = 0;
QList<PositionUpdateBlocker::ScheduledPosition> PositionUpdateBlocker::s_scheduledPositions;

void PointerInputRedirection::processMotionAbsolute(const QPointF &pos, std::chrono::microseconds time, InputDevice *device)
{
    processMotionInternal(pos, QPointF(), QPointF(), time, device, MotionType::Motion);
}

void PointerInputRedirection::processWarp(const QPointF &pos, std::chrono::microseconds time, InputDevice *device)
{
    processMotionInternal(pos, QPointF(), QPointF(), time, device, MotionType::Warp);
}

void PointerInputRedirection::processMotion(const QPointF &delta, const QPointF &deltaNonAccelerated, std::chrono::microseconds time, InputDevice *device)
{
    if (input()->syncTabletWithMouse()) {
        if (const auto position = input()->takeLastPosition()) {
            m_pos = *position;
        }
    }
    processMotionInternal(m_pos + delta, delta, deltaNonAccelerated, time, device, MotionType::Motion);
}

void PointerInputRedirection::processMotionInternal(const QPointF &pos, const QPointF &delta, const QPointF &deltaNonAccelerated, std::chrono::microseconds time, InputDevice *device, MotionType type)
{
    input()->setLastInputHandler(this);
    if (!inited()) {
        return;
    }
    if (PositionUpdateBlocker::isPositionBlocked()) {
        PositionUpdateBlocker::schedulePosition(pos, delta, deltaNonAccelerated, time, type);
        return;
    }

    PositionUpdateBlocker blocker(this);
    updatePosition(pos, delta, time);

    PointerMotionEvent event{
        .device = device,
        .position = m_pos,
        .delta = delta,
        .deltaUnaccelerated = deltaNonAccelerated,
        .warp = type == MotionType::Warp,
        .buttons = m_qtButtons,
        .modifiers = input()->keyboardModifiers(),
        .modifiersRelevantForShortcuts = input()->modifiersRelevantForGlobalShortcuts(),
        .timestamp = time,
    };

    update();
    input()->processSpies(&InputEventSpy::pointerMotion, &event);
    input()->processFilters(&InputEventFilter::pointerMotion, &event);
}

void PointerInputRedirection::processButton(uint32_t button, PointerButtonState state, std::chrono::microseconds time, InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (!inited()) {
        return;
    }

    if (state == PointerButtonState::Pressed) {
        update();
    }

    updateButton(button, state);

    PointerButtonEvent event{
        .device = device,
        .position = m_pos,
        .state = state,
        .button = buttonToQtMouseButton(button),
        .nativeButton = button,
        .buttons = m_qtButtons,
        .modifiers = input()->keyboardModifiers(),
        .modifiersRelevantForShortcuts = input()->modifiersRelevantForGlobalShortcuts(),
        .timestamp = time,
    };

    input()->processSpies(&InputEventSpy::pointerButton, &event);
    // The release of a button that only woke dark screens is for nobody but the spies. A press forgets what was before.
    if (!m_wakeButtons.removeOne(button) || state == PointerButtonState::Pressed) {
        input()->processFilters(&InputEventFilter::pointerButton, &event);
    }
    if (state == PointerButtonState::Pressed) {
        const uint32_t serial = waylandServer()->seat()->display()->serial();
        input()->setLastInteractionSerial(serial);
        if (auto f = focus()) {
            f->setLastUsageSerial(serial);
        } else if (auto d = decoration()) {
            d->window()->setLastUsageSerial(serial);
        }
    }

    if (state == PointerButtonState::Released) {
        update();
    }
}

void PointerInputRedirection::processAxis(PointerAxis axis, qreal delta, qint32 deltaV120,
                                          PointerAxisSource source, bool inverted, bool autoscroll, std::chrono::microseconds time, InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (!inited()) {
        return;
    }

    update();

    Q_EMIT input()->pointerAxisChanged(axis, delta);

    PointerAxisEvent event{
        .device = device,
        .position = m_pos,
        .delta = delta,
        .deltaV120 = deltaV120,
        .orientation = (axis == PointerAxis::Horizontal) ? Qt::Horizontal : Qt::Vertical,
        .source = source,
        .buttons = m_qtButtons,
        .modifiers = input()->keyboardModifiers(),
        .modifiersRelevantForGlobalShortcuts = input()->modifiersRelevantForGlobalShortcuts(),
        .inverted = inverted,
        .timestamp = time,
        .autoscroll = autoscroll,
    };

    if (autoscroll) {
        m_autoscroll = delta != 0;
        m_cursor->updateScrollCursor(axis, delta);
    }

    input()->processSpies(&InputEventSpy::pointerAxis, &event);
    input()->processFilters(&InputEventFilter::pointerAxis, &event);
}

// Everybody who watches gets to know of a gesture, and then the filters, until one of them wants it.
static void passOn(PointerInputRedirection *pointer, auto spy, auto filter, auto event)
{
    pointer->update();
    input()->processSpies(spy, &event);
    input()->processFilters(filter, &event);
}

void PointerInputRedirection::processSwipeGestureBegin(int fingerCount, std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::swipeGestureBegin, &InputEventFilter::swipeGestureBegin, PointerSwipeGestureBeginEvent{.fingerCount = fingerCount, .time = time});
    }
}

void PointerInputRedirection::processSwipeGestureUpdate(const QPointF &delta, std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::swipeGestureUpdate, &InputEventFilter::swipeGestureUpdate, PointerSwipeGestureUpdateEvent{.delta = delta, .time = time});
    }
}

void PointerInputRedirection::processSwipeGestureEnd(std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::swipeGestureEnd, &InputEventFilter::swipeGestureEnd, PointerSwipeGestureEndEvent{.time = time});
    }
}

void PointerInputRedirection::processSwipeGestureCancelled(std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::swipeGestureCancelled, &InputEventFilter::swipeGestureCancelled, PointerSwipeGestureCancelEvent{.time = time});
    }
}

void PointerInputRedirection::processPinchGestureBegin(int fingerCount, std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::pinchGestureBegin, &InputEventFilter::pinchGestureBegin, PointerPinchGestureBeginEvent{.fingerCount = fingerCount, .time = time});
    }
}

void PointerInputRedirection::processPinchGestureUpdate(qreal scale, qreal angleDelta, const QPointF &delta, std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::pinchGestureUpdate, &InputEventFilter::pinchGestureUpdate, PointerPinchGestureUpdateEvent{.scale = scale, .angleDelta = angleDelta, .delta = delta, .time = time});
    }
}

void PointerInputRedirection::processPinchGestureEnd(std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::pinchGestureEnd, &InputEventFilter::pinchGestureEnd, PointerPinchGestureEndEvent{.time = time});
    }
}

void PointerInputRedirection::processPinchGestureCancelled(std::chrono::microseconds time, KWin::InputDevice *device)
{
    input()->setLastInputHandler(this);
    if (inited()) {
        passOn(this, &InputEventSpy::pinchGestureCancelled, &InputEventFilter::pinchGestureCancelled, PointerPinchGestureCancelEvent{.time = time});
    }
}

void PointerInputRedirection::processHoldGestureBegin(int fingerCount, std::chrono::microseconds time, KWin::InputDevice *device)
{
    if (inited()) {
        passOn(this, &InputEventSpy::holdGestureBegin, &InputEventFilter::holdGestureBegin, PointerHoldGestureBeginEvent{.fingerCount = fingerCount, .time = time});
    }
}

void PointerInputRedirection::processHoldGestureEnd(std::chrono::microseconds time, KWin::InputDevice *device)
{
    if (inited()) {
        passOn(this, &InputEventSpy::holdGestureEnd, &InputEventFilter::holdGestureEnd, PointerHoldGestureEndEvent{.time = time});
    }
}

void PointerInputRedirection::processHoldGestureCancelled(std::chrono::microseconds time, KWin::InputDevice *device)
{
    if (inited()) {
        passOn(this, &InputEventSpy::holdGestureCancelled, &InputEventFilter::holdGestureCancelled, PointerHoldGestureCancelEvent{.time = time});
    }
}

void PointerInputRedirection::processFrame(KWin::InputDevice *device)
{
    if (!inited()) {
        return;
    }

    input()->processFilters(&InputEventFilter::pointerFrame);
}

bool PointerInputRedirection::areButtonsPressed() const
{
    return std::ranges::contains(m_buttons, PointerButtonState::Pressed);
}

bool PointerInputRedirection::focusUpdatesBlocked()
{
    const auto seat = waylandServer()->seat();
    return seat->isDragPointer() || seat->isTouchSequence() || input()->isSelectingWindow() || areButtonsPressed();
}

void PointerInputRedirection::cleanupDecoration(Decoration::DecoratedWindowImpl *old, Decoration::DecoratedWindowImpl *now)
{
    disconnect(m_decorationGeometryConnection);
    m_decorationGeometryConnection = QMetaObject::Connection();

    disconnect(m_decorationDestroyedConnection);
    m_decorationDestroyedConnection = QMetaObject::Connection();

    disconnect(m_decorationClosedConnection);
    m_decorationClosedConnection = QMetaObject::Connection();

    if (old) {
        // send leave event to old decoration
        QHoverEvent event(QEvent::HoverLeave, QPointF(-1, -1), QPointF());
        QCoreApplication::instance()->sendEvent(old->decoration(), &event);
    }
    if (!now) {
        // left decoration
        return;
    }

    auto pos = m_pos - now->window()->pos();
    QHoverEvent event(QEvent::HoverEnter, pos, QPointF(-1, -1));
    QCoreApplication::instance()->sendEvent(now->decoration(), &event);
    now->window()->processDecorationMove(pos, m_pos);

    m_decorationGeometryConnection = connect(decoration()->window(), &Window::frameGeometryChanged, this, [this]() {
        // ensure maximize button gets the leave event when maximizing/restore a window, see BUG 385140
        const auto oldDeco = decoration();
        update();
        if (oldDeco && oldDeco == decoration() && !decoration()->window()->isInteractiveMove() && !decoration()->window()->isInteractiveResize() && !areButtonsPressed()) {
            // position of window did not change, we need to send HoverMotion manually
            const QPointF p = m_pos - decoration()->window()->pos();
            QHoverEvent event(QEvent::HoverMove, p, p);
            QCoreApplication::instance()->sendEvent(decoration()->decoration(), &event);
        }
    });

    auto resetDecoration = [this]() {
        setDecoration(nullptr); // explicitly reset decoration if focus updates are blocked
        update();
    };

    m_decorationClosedConnection = connect(decoration()->window(), &Window::closed, this, resetDecoration);
    m_decorationDestroyedConnection = connect(now, &QObject::destroyed, this, resetDecoration);
}

void PointerInputRedirection::focusUpdate(Window *focusOld, Window *focusNow)
{
    if (focusOld && focusOld->isClient()) {
        focusOld->pointerLeaveEvent();
        breakPointerConstraints(focusOld->surface());
        disconnectPointerConstraintsConnection();
    }
    disconnect(m_focusGeometryConnection);
    m_focusGeometryConnection = QMetaObject::Connection();

    if (focusNow && focusNow->isClient()) {
        focusNow->pointerEnterEvent(m_pos);
    }

    auto seat = waylandServer()->seat();
    if (!focusNow || !focusNow->surface()) {
        seat->notifyPointerLeave();
        return;
    }

    seat->notifyPointerEnter(focusNow->surface(), m_pos, focusNow->inputTransformation());

    m_focusGeometryConnection = connect(focusNow, &Window::inputTransformationChanged, this, [this]() {
        waylandServer()->seat()->setFocusedPointerSurfaceTransformation(focus()->inputTransformation());
    });

    m_constraintsActivatedConnection = connect(workspace(), &Workspace::windowActivated,
                                               this, &PointerInputRedirection::updatePointerConstraints);
    updatePointerConstraints();
}

void PointerInputRedirection::breakPointerConstraints(SurfaceInterface *surface)
{
    // cancel pointer constraints
    if (surface) {
        auto c = surface->confinedPointer();
        if (c && c->isConfined()) {
            c->setConfined(false);
        }
        auto l = surface->lockedPointer();
        if (l && l->isLocked()) {
            l->setLocked(false);
        }
    }
    disconnectConfinedPointerRegionConnection();
    m_confined = false;
    m_locked = false;
}

void PointerInputRedirection::disconnectConfinedPointerRegionConnection()
{
    disconnect(m_surfaceCommittedConnection);
    m_surfaceCommittedConnection = QMetaObject::Connection();
    disconnect(m_surfaceConfinementConnection);
    m_surfaceConfinementConnection = QMetaObject::Connection();
}

void PointerInputRedirection::disconnectPointerConstraintsConnection()
{
    disconnect(m_constraintsActivatedConnection);
    m_constraintsActivatedConnection = QMetaObject::Connection();
}

void PointerInputRedirection::setEnableConstraints(bool set)
{
    if (m_enableConstraints == set) {
        return;
    }
    m_enableConstraints = set;
    updatePointerConstraints();
}

void PointerInputRedirection::updatePointerConstraints()
{
    if (!supportsWarping()) {
        return;
    }
    const bool canConstrain = m_enableConstraints
        && focus()
        && focus()->surface()
        && focus() == workspace()->activeWindow()
        && focus()->surface() == waylandServer()->seat()->focusedPointerSurface();
    if (!canConstrain || focus()->surface() != m_constrainedSurface) {
        disconnectConfinedPointerRegionConnection();
        m_confined = false;
        m_locked = false;
        if (m_constrainedSurface) {
            m_constrainedSurface->setPointerConfined(false);
            m_constrainedSurface->setPointerLocked(false);
            m_constrainedSurface = nullptr;
        }
    }
    if (!canConstrain) {
        return;
    }

    SurfaceInterface *s = focus()->surface();
    m_constrainedSurface = s;
    if (!m_surfaceCommittedConnection) {
        m_surfaceCommittedConnection = connect(s, &SurfaceInterface::committed,
                                               this, &PointerInputRedirection::updatePointerConstraints);
        m_surfaceConfinementConnection = connect(s, &SurfaceInterface::pointerConfinementChangedWithoutCommit,
                                                 this, &PointerInputRedirection::updatePointerConstraints);
    }

    // NOTE the lifetime of the confined pointer interfaces
    // don't necessarily match the confinement region,
    // since Wayland commits are applied asynchronously

    const QPointF localPos = focus()->mapToLocal(m_pos);
    const auto confinement = s->confinedPointerRegion();
    const bool shouldConfine = confinement && confinement->contains(localPos);
    if (m_confined != shouldConfine) {
        m_confined = shouldConfine;
        s->setPointerConfined(m_confined);
    }

    const auto lock = s->lockedPointerRegion();
    const bool shouldLock = lock && lock->contains(localPos);
    if (m_locked != shouldLock) {
        m_locked = shouldLock;
        s->setPointerLocked(m_locked);
        if (!shouldLock) {
            const auto hint = s->lockedPointerHint();
            if (hint && focus() && RectF(QPointF(), focus()->size()).contains(*hint)) {
                processWarp(focus()->mapFromLocal(*hint), waylandServer()->seat()->timestamp());
            }
        }
    }
}

void PointerInputRedirection::updatePosition(const QPointF &pos, const QPointF &relativeMotion, std::chrono::microseconds time)
{
    const auto elapsed = time - std::exchange(m_lastMoveTime, time);
    if (m_locked) {
        // locked pointer should not move
        return;
    }

    const auto outputs = workspace()->outputs();
    QVarLengthArray<RectF, 8> screens;
    for (const LogicalOutput *output : outputs) {
        screens.append(output->geometryF());
    }
    const Window *pulled = workspace()->moveResizeWindow();
    const Facet::Motion motion{
        .from = m_pos,
        .to = pos,
        .relative = !relativeMotion.isNull(),
        .seconds = std::chrono::duration<double>(elapsed).count(),
        .resistance = double(options->edgeBarrier()),
        .corners = bool(options->cornerBarrier()),
        .pulled = pulled && pulled->isInteractiveMove() ? Facet::Pulled::Window
            : pulled && pulled->isInteractiveResize()   ? Facet::Pulled::Border
                                                        : Facet::Pulled::Nothing,
    };
    const auto region = m_confined && focus() && focus()->surface() ? focus()->surface()->confinedPointerRegion() : std::nullopt;
    const Facet::Cage cage = region ? Facet::Cage{RegionBridge::view(*region), focus()->mapFromLocal(QPointF())} : Facet::Cage{};
    const auto hidden = [](const QPointF &at) {
        return workspace()->screenEdges()->inApproachGeometry(at.toPoint());
    };
    if (!Facet::facet_aim(motion, *m_barrier, screens.constData(), screens.size(), region ? &cage : nullptr, hidden, m_pos)) {
        return;
    }

    workspace()->setActiveOutput(m_pos);
    m_cursor->updateCursorOutputs(m_pos);
    Cursors::self()->mouse()->setPos(m_pos);
    input()->setLastPosition(m_pos);

    Q_EMIT input()->globalPointerChanged(m_pos);
}

void PointerInputRedirection::updateButton(uint32_t button, PointerButtonState state)
{
    m_buttons[button] = state;

    // update Qt buttons
    m_qtButtons = Qt::NoButton;
    for (auto it = m_buttons.constBegin(); it != m_buttons.constEnd(); ++it) {
        if (it.value() == PointerButtonState::Released) {
            continue;
        }
        m_qtButtons |= buttonToQtMouseButton(it.key());
    }

    Q_EMIT input()->pointerButtonStateChanged(button, state);
}

void PointerInputRedirection::warp(const QPointF &pos)
{
    if (supportsWarping()) {
        processWarp(pos, waylandServer()->seat()->timestamp());
    }
}

bool PointerInputRedirection::supportsWarping() const
{
    return inited();
}

void PointerInputRedirection::updateAfterScreenChange()
{
    if (!inited()) {
        return;
    }

    LogicalOutput *output = nullptr;
    if (m_lastOutputWasPlaceholder) {
        // previously we've positioned our pointer on a placeholder screen, try
        // to get us onto the real "primary" screen instead.
        output = workspace()->outputOrder().at(0);
    } else {
        if (screenContainsPos(m_pos)) {
            // pointer still on a screen
            return;
        }

        // pointer no longer on a screen, reposition to closes screen
        output = workspace()->outputAt(m_pos);
    }

    m_lastOutputWasPlaceholder = output->isPlaceholder();
    warp(output->geometry().center());
}

QPointF PointerInputRedirection::position() const
{
    return m_pos;
}

void PointerInputRedirection::setEffectsOverrideCursor(Qt::CursorShape shape)
{
    if (!inited()) {
        return;
    }
    // current pointer focus window should get a leave event
    update();
    m_cursor->setEffectsOverrideCursor(shape);
}

void PointerInputRedirection::removeEffectsOverrideCursor()
{
    if (!inited()) {
        return;
    }
    // cursor position might have changed while there was an effect in place
    update();
    m_cursor->removeEffectsOverrideCursor();
}

void PointerInputRedirection::setWindowSelectionCursor(const QByteArray &shape)
{
    if (!inited()) {
        return;
    }
    // send leave to current pointer focus window
    updateToReset();
    m_cursor->setWindowSelectionCursor(shape);
}

void PointerInputRedirection::removeWindowSelectionCursor()
{
    if (!inited()) {
        return;
    }
    update();
    m_cursor->removeWindowSelectionCursor();
}

CursorImage::CursorImage(PointerInputRedirection *parent)
    : QObject(parent)
    , m_pointer(parent)
{
    m_effectsCursor = std::make_unique<ShapeCursorSource>();
    m_fallbackCursor = std::make_unique<ShapeCursorSource>();
    m_moveResizeCursor = std::make_unique<ShapeCursorSource>();
    m_windowSelectionCursor = std::make_unique<ShapeCursorSource>();
    m_decoration.cursor = std::make_unique<ShapeCursorSource>();
    m_serverCursor.surface = std::make_unique<SurfaceCursorSource>();
    m_serverCursor.shape = std::make_unique<ShapeCursorSource>();
    m_dragCursor = std::make_unique<ShapeCursorSource>();
    m_scrollCursor.shape = std::make_unique<ShapeCursorSource>();

#if KWIN_BUILD_SCREENLOCKER
    if (kwinApp()->supportsLockScreen()) {
        connect(ScreenLocker::Locker::self(), &ScreenLocker::Locker::lockStateChanged, this, &CursorImage::reevaluteSource);
    }
#endif
    connect(m_pointer, &PointerInputRedirection::decorationChanged, this, &CursorImage::updateDecoration);
    // connect the move resize of all window
    auto setupMoveResizeConnection = [this](Window *window) {
        connect(window, &Window::moveResizedChanged, this, &CursorImage::updateMoveResize);
        connect(window, &Window::moveResizeCursorChanged, this, &CursorImage::updateMoveResize);
    };
    const auto clients = workspace()->windows();
    std::for_each(clients.begin(), clients.end(), setupMoveResizeConnection);
    connect(workspace(), &Workspace::windowAdded, this, setupMoveResizeConnection);

    m_fallbackCursor->setShape(Qt::ArrowCursor);

    const auto updateTheme = [this] {
        for (ShapeCursorSource *cursor : {m_effectsCursor.get(), m_fallbackCursor.get(), m_moveResizeCursor.get(), m_windowSelectionCursor.get(),
                                          m_decoration.cursor.get(), m_serverCursor.shape.get(), m_dragCursor.get(), m_scrollCursor.shape.get()}) {
            cursor->setTheme(m_waylandImage.theme());
        }
    };
    updateTheme();
    connect(&m_waylandImage, &WaylandCursorImage::themeChanged, this, updateTheme);

    connect(waylandServer()->seat(), &SeatInterface::dragStarted, this, [this]() {
        m_dragCursor->setShape(Qt::ForbiddenCursor);
        connect(waylandServer()->seat()->dragSource(), &AbstractDataSource::dndActionChanged, this, &CursorImage::updateDragCursor);
        connect(waylandServer()->seat()->dragSource(), &AbstractDataSource::acceptedChanged, this, &CursorImage::updateDragCursor);
        reevaluteSource();
    });

    PointerInterface *pointer = waylandServer()->seat()->pointer();

    connect(pointer, &PointerInterface::focusedSurfaceChanged,
            this, &CursorImage::handleFocusedSurfaceChanged);

    reevaluteSource();
}

CursorImage::~CursorImage() = default;

void CursorImage::updateCursorOutputs(const QPointF &pos)
{
    if (m_currentSource == m_serverCursor.surface.get()) {
        auto cursorSurface = m_serverCursor.surface->surface();
        if (cursorSurface) {
            const RectF cursorGeometry(pos - m_currentSource->hotspot(), m_currentSource->size());
            cursorSurface->setOutputs(waylandServer()->display()->outputsIntersecting(cursorGeometry.toAlignedRect()));
        }
    }
}

void CursorImage::handleFocusedSurfaceChanged()
{
    PointerInterface *pointer = waylandServer()->seat()->pointer();
    disconnect(m_serverCursor.connection);

    if (pointer->focusedSurface()) {
        m_serverCursor.connection = connect(pointer, &PointerInterface::cursorChanged,
                                            this, &CursorImage::updateServerCursor);
    } else {
        m_serverCursor.connection = QMetaObject::Connection();
        reevaluteSource();
    }
}

void CursorImage::updateDecoration()
{
    disconnect(m_decoration.connection);
    auto deco = m_pointer->decoration();
    Window *window = deco ? deco->window() : nullptr;
    if (window) {
        m_decoration.connection = connect(window, &Window::moveResizeCursorChanged, this, &CursorImage::updateDecorationCursor);
    } else {
        m_decoration.connection = QMetaObject::Connection();
    }
    updateDecorationCursor();
}

void CursorImage::updateDecorationCursor()
{
    auto deco = m_pointer->decoration();
    if (Window *window = deco ? deco->window() : nullptr) {
        m_decoration.cursor->setShape(window->interactiveMoveResizeCursor().name());
    }
    reevaluteSource();
}

void CursorImage::updateMoveResize()
{
    if (Window *window = workspace()->moveResizeWindow()) {
        m_moveResizeCursor->setShape(window->interactiveMoveResizeCursor().name());
    }
    reevaluteSource();
}

void CursorImage::updateDragCursor()
{
    const AbstractDataSource *dragSource = waylandServer()->seat()->dragSource();
    const bool accepted = dragSource && dragSource->isAccepted();
    m_dragCursor->setShape(Qt::CursorShape(Facet::facet_look_drag(accepted, accepted ? uint32_t(dragSource->selectedDndAction()) : 0)));
    reevaluteSource();
}

void CursorImage::updateServerCursor(const PointerCursor &cursor)
{
    if (auto surfaceCursor = std::get_if<PointerSurfaceCursor *>(&cursor)) {
        m_serverCursor.surface->update((*surfaceCursor)->surface(), (*surfaceCursor)->hotspot());
        m_serverCursor.cursor = m_serverCursor.surface.get();
    } else if (auto shapeCursor = std::get_if<QByteArray>(&cursor)) {
        m_serverCursor.shape->setShape(*shapeCursor);
        m_serverCursor.cursor = m_serverCursor.shape.get();
    }
    reevaluteSource();
}

void CursorImage::updateScrollCursor(PointerAxis axis, qreal delta)
{
    Facet::PointerScroll scroll{m_scrollCursor.lastHorizontalDelta, m_scrollCursor.lastVerticalDelta};
    m_scrollCursor.shape->setShape(Qt::CursorShape(Facet::facet_look_scroll(scroll, axis == PointerAxis::Horizontal, delta)));
    m_scrollCursor.lastHorizontalDelta = scroll.horizontal;
    m_scrollCursor.lastVerticalDelta = scroll.vertical;
    reevaluteSource();
}

void CursorImage::setEffectsOverrideCursor(Qt::CursorShape shape)
{
    m_effectsCursor->setShape(shape);
    reevaluteSource();
}

void CursorImage::removeEffectsOverrideCursor()
{
    reevaluteSource();
}

void CursorImage::setWindowSelectionCursor(const QByteArray &shape)
{
    if (shape.isEmpty()) {
        m_windowSelectionCursor->setShape(Qt::CrossCursor);
    } else {
        m_windowSelectionCursor->setShape(shape);
    }
    reevaluteSource();
}

void CursorImage::removeWindowSelectionCursor()
{
    reevaluteSource();
}

WaylandCursorImage::WaylandCursorImage(QObject *parent)
    : QObject(parent)
{
    Cursor *pointerCursor = Cursors::self()->mouse();
    updateCursorTheme();

    connect(pointerCursor, &Cursor::themeChanged, this, &WaylandCursorImage::updateCursorTheme);
    connect(workspace(), &Workspace::outputsChanged, this, &WaylandCursorImage::updateCursorTheme);
}

CursorTheme WaylandCursorImage::theme() const
{
    return m_cursorTheme;
}

void WaylandCursorImage::updateCursorTheme()
{
    const Cursor *pointerCursor = Cursors::self()->mouse();
    qreal targetDevicePixelRatio = 1;
    const auto outputs = workspace()->outputs();
    for (const LogicalOutput *output : outputs) {
        targetDevicePixelRatio = std::max(targetDevicePixelRatio, output->scale());
    }

    m_cursorTheme = CursorTheme(pointerCursor->themeName(), pointerCursor->themeSize(), targetDevicePixelRatio);
    if (m_cursorTheme.isEmpty()) {
        qCWarning(KWIN_CORE) << "Failed to load cursor theme" << pointerCursor->themeName();
        m_cursorTheme = CursorTheme(Cursor::defaultThemeName(), Cursor::defaultThemeSize(), targetDevicePixelRatio);

        if (m_cursorTheme.isEmpty()) {
            qCWarning(KWIN_CORE) << "Failed to load cursor theme" << Cursor::defaultThemeName();
            m_cursorTheme = CursorTheme(Cursor::fallbackThemeName(), Cursor::defaultThemeSize(), targetDevicePixelRatio);
        }
    }

    if (m_cursorTheme.isEmpty()) {
        qCWarning(KWIN_CORE) << "Unable to load any cursor theme";
    }

    Q_EMIT themeChanged();
}

void CursorImage::reevaluteSource()
{
    const SeatInterface *seat = waylandServer()->seat();
    // In the order of PointerSource.
    CursorSource *const sources[]{m_serverCursor.cursor, m_dragCursor.get(), m_windowSelectionCursor.get(), m_effectsCursor.get(),
                                  m_moveResizeCursor.get(), m_decoration.cursor.get(), m_scrollCursor.shape.get(), m_fallbackCursor.get()};
    setSource(sources[int(Facet::facet_look_source({
        .locked = waylandServer()->isScreenLocked(),
        .dragging = seat->isDrag(),
        .selecting = input()->isSelectingWindow(),
        .effects = effects && effects->isMouseInterception(),
        .pulling = workspace() && workspace()->moveResizeWindow(),
        .frame = m_pointer->decoration() != nullptr,
        .scrolling = m_pointer->isAutoScroll(),
        .program = seat->pointer() && seat->pointer()->focusedSurface(),
    }))]);
}

CursorSource *CursorImage::source() const
{
    return m_currentSource;
}

void CursorImage::setSource(CursorSource *source)
{
    if (m_currentSource == source) {
        return;
    }
    m_currentSource = source;
    Q_EMIT changed();
}

CursorTheme CursorImage::theme() const
{
    return m_waylandImage.theme();
}

}

#include "moc_pointer_input.cpp"
