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

static uint64_t microseconds(std::chrono::nanoseconds time = std::chrono::steady_clock::now().time_since_epoch())
{
    return std::chrono::duration_cast<std::chrono::microseconds>(time).count();
}

void EisInputCaptureFilter::setPendingModifierChange(bool pendingModifierChange)
{
    m_hasPendingModifierChange = pendingModifierChange;
}

void EisInputCaptureFilter::letGo()
{
    const auto pointer = device(Facet::RemotePointer), keyboard = device(Facet::RemoteKeyboard);
    uint32_t code;
    while (Facet::facet_remote_let_go_button(*m_held, code)) {
        if (pointer) {
            eis_device_button_button(pointer, code, false);
        }
    }
    while (Facet::facet_remote_let_go_key(*m_held, code)) {
        if (keyboard) {
            eis_device_keyboard_key(keyboard, code, false);
        }
    }
    touchCancel();
    pointerFrame();
    touchFrame();
    if (keyboard) {
        eis_device_frame(keyboard, microseconds());
    }
    m_kept.reset(Facet::facet_remote_held_new());
    m_passesFrame = false;
}

// The device of the capture that is going on, if it has one
eis_device *EisInputCaptureFilter::device(Facet::RemoteDevice kind) const
{
    const auto capture = m_manager->activeCapture();
    return capture ? capture->device(kind) : nullptr;
}

bool EisInputCaptureFilter::pointerMotion(PointerMotionEvent *event)
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_pointer_motion(pointer, event->delta.x(), event->delta.y());
    }
    return isActive();
}

// Whoever has heard of a press has to hear of its end: what was pressed before the capture is let go here, too.

bool EisInputCaptureFilter::pointerButton(PointerButtonEvent *event)
{
    if (!isActive()) {
        return false;
    }
    const bool press = event->state == PointerButtonState::Pressed;
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_button_button(pointer, event->nativeButton, press);
        Facet::facet_remote_press_button(*m_held, event->nativeButton, press);
    }
    const bool stays = Facet::facet_remote_press_button(*m_kept, event->nativeButton, press) || press;
    m_passesFrame |= !stays;
    return stays;
}

bool EisInputCaptureFilter::pointerFrame()
{
    if (const auto pointer = device(Facet::RemotePointer)) {
        eis_device_frame(pointer, microseconds());
    }
    return isActive() && !std::exchange(m_passesFrame, false);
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
    if (!isActive()) {
        return false;
    }
    if (const auto keyboard = device(Facet::RemoteKeyboard)) {
        const bool down = event->state != KeyboardKeyState::Released;
        eis_device_keyboard_key(keyboard, event->nativeScanCode, down);
        Facet::facet_remote_press_key(*m_held, event->nativeScanCode, down);
        eis_device_frame(keyboard, microseconds(event->timestamp));
        if (m_hasPendingModifierChange) {
            m_manager->activeCapture()->sendModifiers();
        }
    }
    if (event->state == KeyboardKeyState::Repeated) {
        return true;
    }
    const bool press = event->state == KeyboardKeyState::Pressed;
    return Facet::facet_remote_press_key(*m_kept, event->nativeScanCode, press) || press;
}

bool EisInputCaptureFilter::touchDown(TouchDownEvent *event)
{
    if (!isActive()) {
        return false;
    }
    Facet::facet_remote_touch(*m_kept, event->id);
    if (const auto absolute = device(Facet::RemoteAbsolute)) {
        auto touch = eis_device_touch_new(absolute);
        m_touches.insert(event->id, touch);
        eis_touch_down(touch, event->pos.x(), event->pos.y());
    }
    return true;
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
    if (!isActive()) {
        return false;
    }
    if (auto touch = m_touches.take(event->id)) {
        eis_touch_up(touch);
        eis_touch_unref(touch);
    }
    const bool stays = Facet::facet_remote_lift(*m_kept, event->id);
    m_passesFrame |= !stays;
    return stays;
}

bool EisInputCaptureFilter::touchCancel()
{
    for (const auto touch : m_touches) {
        eis_touch_cancel(touch);
        eis_touch_unref(touch);
    }
    m_touches.clear();
    Facet::facet_remote_lift_all(*m_kept);
    return false; // here as well, for those from before the capture
}

bool EisInputCaptureFilter::touchFrame()
{
    if (const auto absolute = device(Facet::RemoteAbsolute)) {
        eis_device_frame(absolute, microseconds());
    }
    return isActive() && !std::exchange(m_passesFrame, false);
}

}
