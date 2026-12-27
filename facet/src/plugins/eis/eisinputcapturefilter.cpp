/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "eisinputcapturefilter.h"

#include "eisinputcapture.h"
#include "eisinputcapturemanager.h"

#include "input_event.h"
#include "keyboard_input.h"
#include "xkb.h"

#include <libeis.h>

namespace KWin
{

EisInputCaptureFilter::EisInputCaptureFilter(EisInputCaptureManager *manager)
    : InputEventFilter(InputFilterOrder::EisInput)
    , m_manager(manager)
{
}

void EisInputCaptureFilter::setPendingModifierChange(bool pendingModifierChange)
{
    m_hasPendingModifierChange = pendingModifierChange;
}

void EisInputCaptureFilter::clearTouches()
{
    for (const auto touch : m_touches) {
        eis_touch_unref(touch);
    }
    m_touches.clear();
}

// The device of the capture that is going on, if it has one
eis_device *EisInputCaptureFilter::device(Facet::RemoteDevice kind) const
{
    const auto capture = m_manager->activeCapture();
    return capture ? capture->device(kind) : nullptr;
}

static uint64_t milliseconds(std::chrono::nanoseconds time = std::chrono::steady_clock::now().time_since_epoch())
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(time).count();
}

bool EisInputCaptureFilter::pointerMotion(PointerMotionEvent *event)
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_pointer_motion(pointer, event->delta.x(), event->delta.y());
    }
    return isActive();
}

bool EisInputCaptureFilter::pointerButton(PointerButtonEvent *event)
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_button_button(pointer, event->nativeButton, event->state == PointerButtonState::Pressed);
    }
    return isActive();
}

bool EisInputCaptureFilter::pointerFrame()
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_frame(pointer, milliseconds());
    }
    return isActive();
}

bool EisInputCaptureFilter::pointerAxis(PointerAxisEvent *event)
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        const auto [how, amount] = Facet::facet_remote_scroll(event->delta, event->deltaV120);
        const double x = event->orientation == Qt::Horizontal ? amount : 0;
        const double y = event->orientation == Qt::Horizontal ? 0 : amount;
        switch (how) {
        case Facet::RemoteHow::Smooth:
            eis_device_scroll_delta(pointer, x, y);
            break;
        case Facet::RemoteHow::Wheel:
            eis_device_scroll_discrete(pointer, x, y);
            break;
        case Facet::RemoteHow::Stop:
            eis_device_scroll_stop(pointer, x, y);
            break;
        }
    }
    return isActive();
}

bool EisInputCaptureFilter::keyboardKey(KeyboardKeyEvent *event)
{
    if (const auto keyboard = device(Facet::RemoteKeyboard)) {
        eis_device_keyboard_key(keyboard, event->nativeScanCode, event->state != KeyboardKeyState::Released);
        eis_device_frame(keyboard, milliseconds(event->timestamp));
        if (m_hasPendingModifierChange) {
            m_manager->activeCapture()->sendModifiers();
        }
    }
    return isActive();
}

bool EisInputCaptureFilter::touchDown(TouchDownEvent *event)
{
    if (const auto absolute = device(Facet::RemoteAbsolute)) {
        auto touch = eis_device_touch_new(absolute);
        m_touches.insert(event->id, touch);
        eis_touch_down(touch, event->pos.x(), event->pos.y());
    }
    return isActive();
}

// Without a capture there are no touches

bool EisInputCaptureFilter::touchMotion(TouchMotionEvent *event)
{
    if (auto touch = m_touches.value(event->id)) {
        eis_touch_motion(touch, event->pos.x(), event->pos.y());
    }
    return isActive();
}

bool EisInputCaptureFilter::touchUp(TouchUpEvent *event)
{
    if (auto touch = m_touches.take(event->id)) {
        eis_touch_up(touch);
        eis_touch_unref(touch);
    }
    return isActive();
}

bool EisInputCaptureFilter::touchCancel()
{
    for (const auto touch : m_touches) {
        eis_touch_cancel(touch);
        eis_touch_unref(touch);
    }
    m_touches.clear();
    return isActive();
}

bool EisInputCaptureFilter::touchFrame()
{
    if (const auto absolute = device(Facet::RemoteAbsolute)) {
        eis_device_frame(absolute, milliseconds());
    }
    return isActive();
}

}
