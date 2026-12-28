/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2025 Yelsin Sepulveda <yelsin.sepulveda@kdemail.net>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "facet/gamepad.h"
#include "keyboard_input.h"
#include <libevdev/libevdev.h>

#include <QTimer>

namespace KWin
{

class EmulatedInputDevice : public InputDevice
{
    Q_OBJECT

public:
    explicit EmulatedInputDevice(libevdev *device);
    ~EmulatedInputDevice();

    QString name() const override;

    bool isEnabled() const override;
    void setEnabled(bool enabled) override;

    bool isKeyboard() const override;
    bool isPointer() const override;
    bool isTouchpad() const override;
    bool isTouch() const override;
    bool isTabletTool() const override;
    bool isTabletPad() const override;
    bool isTabletModeSwitch() const override;
    bool isLidSwitch() const override;

    void emulateInputDevice(input_event &ev);
    // Has to be called before this goes away. Nobody else would let go of anything.
    void letGo();

private:
    void handleAnalogStickInput();
    void follow(const Facet::GamepadAnswer &answer, uint16_t button, std::chrono::microseconds time);
    void sendCodes(const Facet::KeyCodes &codes, bool pressed, std::chrono::microseconds time);
    void sendKey(uint32_t key, uint16_t button, std::chrono::microseconds time);
    void toggleVirtualKeyboard();

    libevdev *const m_device;
    const std::unique_ptr<Facet::Gamepad, decltype(&Facet::facet_gamepad_free)> m_gamepad;
    QTimer m_timer;
};

} // namespace KWin
