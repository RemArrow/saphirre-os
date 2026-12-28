/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2025 Yelsin Sepulveda <yelsin.sepulveda@kdemail.net>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "emulatedinputdevice.h"
#include "facet/devices.h"
#include "gamecontroller_logging.h"
#include "inputmethod.h"
#include "main.h"
#include "xkb.h"

#include <QHash>
#include <QKeyCombination>

namespace KWin
{

static Facet::Gamepad *gamepad(libevdev *device)
{
    const auto range = [device](uint code) {
        return Facet::GamepadRange{libevdev_get_abs_minimum(device, code), libevdev_get_abs_maximum(device, code)};
    };
    return Facet::facet_gamepad_new({range(ABS_X), range(ABS_Y), range(ABS_RX), range(ABS_RY)});
}

// Several controllers can hold the same key or button. It goes down with the first one and up with the last one.
static bool counts(uint32_t code, bool pressed)
{
    static QHash<uint32_t, uint32_t> held;
    uint32_t &times = held[code];
    times += pressed ? 1 : -1;
    return Facet::facet_device_press_counts(pressed, times);
}

EmulatedInputDevice::EmulatedInputDevice(libevdev *device)
    : m_device(device)
    , m_gamepad(gamepad(device), Facet::facet_gamepad_free)
{
    m_timer.setSingleShot(false);
    m_timer.setInterval(5);
    m_timer.setTimerType(Qt::PreciseTimer);
    connect(&m_timer, &QTimer::timeout, this, &EmulatedInputDevice::handleAnalogStickInput);
}

EmulatedInputDevice::~EmulatedInputDevice()
{
}

void EmulatedInputDevice::emulateInputDevice(input_event &ev)
{
    if (ev.type != EV_KEY && ev.type != EV_ABS) {
        return;
    }
    const std::chrono::microseconds time = std::chrono::seconds(ev.input_event_sec) + std::chrono::microseconds(ev.input_event_usec);
    const int most = ev.type == EV_ABS ? libevdev_get_abs_maximum(m_device, ev.code) : 0;
    follow(Facet::facet_gamepad_event(m_gamepad.get(), ev.type, ev.code, ev.value, most), ev.code, time);
}

void EmulatedInputDevice::letGo()
{
    const auto now = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch());
    Facet::GamepadAnswer answer;
    while (Facet::facet_gamepad_let_go(m_gamepad.get(), answer)) {
        follow(answer, 0, now);
    }
}

void EmulatedInputDevice::follow(const Facet::GamepadAnswer &answer, uint16_t button, std::chrono::microseconds time)
{
    switch (answer.what) {
    case Facet::GamepadWhat::Nothing:
        break;
    case Facet::GamepadWhat::Codes:
        sendCodes(answer.before, false, time);
        sendCodes(answer.codes, answer.pressed, time);
        break;
    case Facet::GamepadWhat::Key:
        sendKey(answer.number, button, time);
        break;
    case Facet::GamepadWhat::Button:
        if (counts(answer.number, answer.pressed)) {
            Q_EMIT pointerButtonChanged(answer.number, answer.pressed ? PointerButtonState::Pressed : PointerButtonState::Released, time, this);
            Q_EMIT pointerFrame(this);
        }
        break;
    case Facet::GamepadWhat::Keyboard:
        // TO-DO
        // toggle Virtual Keyboard not working.. Activated but does not show on-screen
        toggleVirtualKeyboard();
        qCDebug(KWIN_GAMECONTROLLER) << "On-Screen Keyboard toggled:" << kwinApp()->inputMethod()->isActive();
        break;
    case Facet::GamepadWhat::Move:
        if (!answer.pressed) {
            m_timer.stop();
        } else if (!m_timer.isActive()) {
            m_timer.start();
        }
        break;
    }
}

void EmulatedInputDevice::handleAnalogStickInput()
{
    auto time = std::chrono::duration_cast<std::chrono::microseconds>(
        std::chrono::steady_clock::now().time_since_epoch());

    double step[2] = {};
    Facet::facet_gamepad_step(m_gamepad.get(), step);
    const QPointF delta(step[0], step[1]);
    if (!delta.isNull()) {
        Q_EMIT pointerMotion(delta, delta, time, this);
        Q_EMIT pointerFrame(this);
    }
}

void EmulatedInputDevice::sendCodes(const Facet::KeyCodes &codes, bool pressed, std::chrono::microseconds time)
{
    for (const uint32_t code : codes) {
        if (!counts(code, pressed)) {
            continue;
        }
        Q_EMIT keyChanged(code, pressed ? KeyboardKeyState::Pressed : KeyboardKeyState::Released, time, this);
    }
}

void EmulatedInputDevice::sendKey(uint32_t key, uint16_t button, std::chrono::microseconds time)
{
    uint32_t symbols[Facet::mostSymbols] = {};
    const size_t count = Facet::facet_rebinds_symbols(key, symbols);
    for (size_t i = 0; i < count; ++i) {
        if (const auto code = input()->keyboard()->xkb()->keycodeFromKeysym(symbols[i])) {
            const auto codes = Facet::facet_rebinds_codes(key, code->keyCode, code->level);
            Facet::facet_gamepad_hold(m_gamepad.get(), button, codes);
            sendCodes(codes, true, time);
            return;
        }
    }
    qCWarning(KWIN_GAMECONTROLLER) << "Could not convert" << QKeyCombination::fromCombined(key) << "to keycode";
}

void EmulatedInputDevice::toggleVirtualKeyboard()
{
    if (!kwinApp()->inputMethod()->isActive()) {
        kwinApp()->inputMethod()->forceActivate();
        return;
    }
    kwinApp()->inputMethod()->setActive(false);
}

QString EmulatedInputDevice::name() const
{
    return QStringLiteral("KWin Virtual Input Device: Game Controller Desktop Mode");
}

void EmulatedInputDevice::setEnabled(bool enabled)
{
}

bool EmulatedInputDevice::isEnabled() const
{
    return true;
}

bool EmulatedInputDevice::isKeyboard() const
{
    return true;
}

bool EmulatedInputDevice::isLidSwitch() const
{
    return false;
}

bool EmulatedInputDevice::isPointer() const
{
    return true;
}

bool EmulatedInputDevice::isTabletModeSwitch() const
{
    return false;
}

bool EmulatedInputDevice::isTabletPad() const
{
    return false;
}

bool EmulatedInputDevice::isTabletTool() const
{
    return false;
}

bool EmulatedInputDevice::isTouch() const
{
    return false;
}

bool EmulatedInputDevice::isTouchpad() const
{
    return false;
}

} // namespace KWin

#include "moc_emulatedinputdevice.cpp"
