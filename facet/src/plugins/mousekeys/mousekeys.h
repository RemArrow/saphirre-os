/*
    SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include "plugin.h"

#include "core/inputdevice.h"
#include "facet/keys.h"
#include "input.h"
#include "input_event.h"

#include <QTimer>

class MouseKeysInputDevice : public KWin::InputDevice
{
    Q_OBJECT

public:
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
};

class MouseKeysFilter : public KWin::Plugin, public KWin::InputEventFilter
{
    Q_OBJECT

public:
    explicit MouseKeysFilter();
    ~MouseKeysFilter() override;

    bool keyboardKey(KWin::KeyboardKeyEvent *event) override;

private:
    void loadConfig(const KConfigGroup &group);
    void movePointer(bool repeat);
    void clickPointer(KWin::PointerButtonState state);

    std::unique_ptr<MouseKeysInputDevice> m_inputDevice;
    KConfigWatcher::Ptr m_configWatcher;
    KWin::Facet::MouseKeys m_keys;
    QTimer m_delayTimer;
    QTimer m_repeatTimer;
};
