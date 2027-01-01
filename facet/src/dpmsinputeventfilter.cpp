/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "dpmsinputeventfilter.h"
#include "core/backendoutput.h"
#include "core/outputbackend.h"
#include "facet/dwell.h"
#include "input_event.h"
#include "main.h"
#include "pointer_input.h"
#include "tablet_input.h"
#include "touch_input.h"
#include "utils/keys.h"
#include "utils/proximitysensor.h"
#include "wayland_server.h"
#include "workspace.h"

#include <QGuiApplication>
#include <QKeyEvent>

namespace KWin
{

DpmsInputEventFilter::DpmsInputEventFilter()
    : InputEventFilter(InputFilterOrder::Dpms)
{
    // Touch up events are swallowed while this filter is installed, so a touch sequence
    // that started before the screens turned off would never end and block pointer focus
    // updates. The filter is not installed yet, so the cancel reaches the seat.
    input()->touch()->cancel();

    KSharedConfig::Ptr kwinSettings = kwinApp()->config();
    m_enableDoubleTap = kwinSettings->group(QStringLiteral("Wayland")).readEntry<bool>("DoubleTapWakeup", true);

    if (m_enableDoubleTap) {
        m_sensor = std::make_unique<ProximitySensor>();
        m_sensor->setEnabled(true);

        updateProximitySensor();
        connect(m_sensor.get(), &ProximitySensor::readingReceived, this, &DpmsInputEventFilter::updateProximitySensor);
    }
}

DpmsInputEventFilter::~DpmsInputEventFilter()
{
}

void DpmsInputEventFilter::updateProximitySensor()
{
    if (m_sensor->reading()) {
        m_proximityClose = *m_sensor->reading();
    }
}

bool DpmsInputEventFilter::pointerMotion(PointerMotionEvent *event)
{
    if (!event->warp) {
        // The intention is to wake the screen on user interactions
        // warp events aren't user interactions, so ignore them.
        notify();
    }
    return true;
}

bool DpmsInputEventFilter::pointerButton(PointerButtonEvent *event)
{
    // A press only wakes, and then nobody may hear that the button went up. Whoever heard that one went down before the
    // screens turned off has to hear it, or it stays down for them.
    const bool isPress = event->state == PointerButtonState::Pressed;
    if (isPress) {
        input()->pointer()->onlyWoke(event->nativeButton);
    }
    notify();
    return isPress;
}

bool DpmsInputEventFilter::pointerAxis(PointerAxisEvent *event)
{
    notify();
    return true;
}

/// Is there nothing to type but a password or a name? The login screen has a compositor of its own, which can't lock. Its session
/// has systemd's class for login screens, from saphirre-login as from KDE's. Everywhere else, the waking key could do something
/// in a window that nobody sees yet.
static bool asksForPassword()
{
    return qgetenv("XDG_SESSION_CLASS") == "greeter" || waylandServer()->isScreenLocked();
}

bool DpmsInputEventFilter::keyboardKey(KeyboardKeyEvent *event)
{
    // Wakeup key is sent by either ACPI driver or other drivers when
    // system is resumed from sleep but that is not necessarily wakeup intended
    // to do full-scale dpms on event. Let system wake-up without display, only
    // wake system up if we get actual keyboard key.
    const auto answer = Facet::facet_dark_key(isMediaKey(event->key), event->key == Qt::Key::Key_WakeUp,
                                              event->state == KeyboardKeyState::Pressed, event->state == KeyboardKeyState::Released);
    if (answer == Facet::FilterAnswer::Act) {
        // Whoever types in front of a dark lock or login screen types the password, and it's wrong without its first letter.
        // Every other key only wakes: Space would end up in the password, Enter would try it, the power button would shut
        // down, and Escape would turn the screens off again. On the way to sleep they stay dark, and nothing gets through.
        const auto letters = event->text.toUcs4();
        const bool counts = asksForPassword() && Facet::facet_dark_types(event->nativeVirtualKey, letters.size() == 1 ? letters.first() : 0);
        notify(); // this filter is gone if the screens are on now
        return !counts || workspace()->dpmsState() != Workspace::DpmsState::On;
    }
    return answer != Facet::FilterAnswer::Pass;
}

qint64 DpmsInputEventFilter::sinceFirstTap() const
{
    return m_doubleTapTimer.isValid() ? m_doubleTapTimer.elapsed() : -1;
}

void DpmsInputEventFilter::setTaps(const Facet::Taps &taps)
{
    if (taps.first == Facet::FirstTap::Now) {
        m_doubleTapTimer.start();
    } else if (taps.first == Facet::FirstTap::Gone) {
        m_doubleTapTimer.invalidate();
    }
    m_secondTap = taps.isSecond;
}

bool DpmsInputEventFilter::touchDown(TouchDownEvent *event)
{
    if (m_enableDoubleTap) {
        setTaps(Facet::facet_dark_down(m_touchPoints.isEmpty(), sinceFirstTap(), m_secondTap, qApp->doubleClickInterval()));
        m_touchPoints << event->id;
    }
    return true;
}

bool DpmsInputEventFilter::touchUp(TouchUpEvent *event)
{
    if (m_enableDoubleTap) {
        m_touchPoints.removeAll(event->id);
        const auto taps = Facet::facet_dark_up(m_touchPoints.isEmpty(), sinceFirstTap(), m_secondTap, qApp->doubleClickInterval(), m_proximityClose);
        setTaps(taps);
        if (taps.lightsUp) {
            notify(); // destroys this filter
        }
    }
    return true;
}

bool DpmsInputEventFilter::touchMotion(TouchMotionEvent *event)
{
    // ignore the event
    return true;
}

bool DpmsInputEventFilter::touchCancel()
{
    // These fingers never leave, and a tap that was cancelled isn't one of two.
    m_touchPoints.clear();
    m_doubleTapTimer.invalidate();
    m_secondTap = false;
    return false;
}

bool DpmsInputEventFilter::tabletToolProximityEvent(TabletToolProximityEvent *event)
{
    return true;
}

bool DpmsInputEventFilter::tabletToolAxisEvent(TabletToolAxisEvent *event)
{
    return true;
}

bool DpmsInputEventFilter::tabletToolTipEvent(TabletToolTipEvent *event)
{
    if (event->type == TabletToolTipEvent::Press) {
        // Only wake when the tool is actually pressed down not just hovered over the tablet
        input()->tablet()->tipOnlyWoke();
        notify();
        return true;
    }
    // As with the mouse: whoever heard that it went down has to hear that it went up.
    return false;
}

bool DpmsInputEventFilter::tabletToolButtonEvent(TabletToolButtonEvent *event)
{
    const bool isPress = event->pressed;
    if (isPress) {
        input()->tablet()->toolButtonOnlyWoke(event->button);
        notify();
    }
    return isPress;
}

bool DpmsInputEventFilter::tabletPadButtonEvent(TabletPadButtonEvent *event)
{
    const bool isPress = event->pressed;
    if (isPress) {
        input()->tablet()->padButtonOnlyWoke(event->button);
        notify();
    }
    return isPress;
}

bool DpmsInputEventFilter::tabletPadStripEvent(TabletPadStripEvent *event)
{
    notify();
    return true;
}

bool DpmsInputEventFilter::tabletPadRingEvent(TabletPadRingEvent *event)
{
    notify();
    return true;
}

bool DpmsInputEventFilter::tabletPadDialEvent(TabletPadDialEvent *event)
{
    notify();
    return true;
}

bool DpmsInputEventFilter::switchEvent(SwitchEvent *event)
{
    if (event->device->isLidSwitch() && event->state == SwitchState::Off) {
        notify();
    }
    return false;
}

void DpmsInputEventFilter::notify()
{
    workspace()->requestDpmsState(Workspace::DpmsState::On);
}

}
#include "moc_dpmsinputeventfilter.cpp"
