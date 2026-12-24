/*
    SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "mousekeys.h"
#include "mousekeys_debug.h"

QString MouseKeysInputDevice::name() const
{
    return QStringLiteral("Mouse keys device");
}

void MouseKeysInputDevice::setEnabled(bool enabled)
{
}

bool MouseKeysInputDevice::isEnabled() const
{
    return true;
}

bool MouseKeysInputDevice::isKeyboard() const
{
    return false;
}

bool MouseKeysInputDevice::isLidSwitch() const
{
    return false;
}

bool MouseKeysInputDevice::isPointer() const
{
    return true;
}

bool MouseKeysInputDevice::isTabletModeSwitch() const
{
    return false;
}

bool MouseKeysInputDevice::isTabletPad() const
{
    return false;
}

bool MouseKeysInputDevice::isTabletTool() const
{
    return false;
}

bool MouseKeysInputDevice::isTouch() const
{
    return false;
}

bool MouseKeysInputDevice::isTouchpad() const
{
    return false;
}

MouseKeysFilter::MouseKeysFilter()
    : KWin::Plugin()
    , KWin::InputEventFilter(KWin::InputFilterOrder::MouseKeys)
    , m_configWatcher(KConfigWatcher::create(KSharedConfig::openConfig("kaccessrc")))
{
    const QLatin1StringView groupName("Mouse");
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this, groupName](const KConfigGroup &group) {
        if (group.name() == groupName) {
            loadConfig(group);
        }
    });
    loadConfig(m_configWatcher->config()->group(groupName));

    m_delayTimer.setSingleShot(true);
    connect(&m_delayTimer, &QTimer::timeout, this, [this] {
        m_repeatTimer.start();
        movePointer(false);
    });
    connect(&m_repeatTimer, &QTimer::timeout, this, [this] {
        movePointer(true);
    });
}

MouseKeysFilter::~MouseKeysFilter()
{
    if (m_inputDevice) {
        KWin::input()->removeInputDevice(m_inputDevice.get());
    }
}

void MouseKeysFilter::loadConfig(const KConfigGroup &group)
{
    const bool newEnabled = group.readEntry<bool>("MouseKeys", false);

    if (m_keys.enabled && !newEnabled) {
        KWin::input()->uninstallInputEventFilter(this);
        KWin::input()->removeInputDevice(m_inputDevice.get());
        m_inputDevice = nullptr;
        m_delayTimer.stop();
        m_repeatTimer.stop();
    }

    if (!m_keys.enabled && newEnabled) {
        m_inputDevice = std::make_unique<MouseKeysInputDevice>();
        KWin::input()->addInputDevice(m_inputDevice.get());
        KWin::input()->installInputEventFilter(this);
    }

    KWin::Facet::facet_mouse_configure(m_keys, newEnabled, group.readEntry<int>("MKTimeToMax", 30), group.readEntry<int>("MKCurve", 0), group.readEntry<int>("MKMaxSpeed", 30));
    if (newEnabled) {
        m_delayTimer.setInterval(group.readEntry<int>("MKDelay", 160));
        m_repeatTimer.setInterval(group.readEntry<int>("MKInterval", 40));
    }
}

static std::chrono::microseconds currentTime()
{
    return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch());
}

void MouseKeysFilter::movePointer(bool repeat)
{
    const QPointF delta = KWin::Facet::facet_mouse_motion(m_keys, repeat);
    Q_EMIT m_inputDevice->pointerMotion(delta, delta, currentTime(), m_inputDevice.get());
    Q_EMIT m_inputDevice->pointerFrame(m_inputDevice.get());
}

void MouseKeysFilter::clickPointer(KWin::PointerButtonState state)
{
    Q_EMIT m_inputDevice->pointerButtonChanged(m_keys.button, state, currentTime(), m_inputDevice.get());
    Q_EMIT m_inputDevice->pointerFrame(m_inputDevice.get());
}

bool MouseKeysFilter::keyboardKey(KWin::KeyboardKeyEvent *event)
{
    using KWin::Facet::MouseAction;
    const auto action = KWin::Facet::facet_mouse_key(m_keys, event->nativeScanCode, event->state);
    switch (action) {
    case MouseAction::Delay:
        m_delayTimer.start();
        movePointer(false);
        break;
    case MouseAction::Move:
        movePointer(false);
        break;
    case MouseAction::Stop:
        m_delayTimer.stop();
        m_repeatTimer.stop();
        break;
    case MouseAction::Click:
        clickPointer(event->state == KWin::KeyboardKeyState::Pressed ? KWin::PointerButtonState::Pressed : KWin::PointerButtonState::Released);
        break;
    case MouseAction::Pass:
    case MouseAction::Consume:
        break;
    }
    return action != MouseAction::Pass;
}
