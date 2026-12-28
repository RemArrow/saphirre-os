/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2026 David Edmundson <davidedmundson@kde.org>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "eisdevice.h"
#include "keyboard_input.h"
#include "keyboard_layout.h"

#include <libeis.h>

#include <QTimer>

namespace KWin
{

std::chrono::microseconds currentTime()
{
    return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch());
}

EisDevice::EisDevice(eis_device *device, QObject *parent)
    : InputDevice(parent)
    , m_device(device)
    , m_releaseTimer(std::make_unique<QTimer>())
{
    eis_device_set_user_data(device, this);
    eis_device_add(device);
    m_releaseTimer->setInterval(std::chrono::seconds(1));
    m_releaseTimer->setSingleShot(true);
    m_releaseTimer->callOnTimeout(this, &EisDevice::releasePressedAndTouches);
}

EisDevice::~EisDevice()
{
    releasePressedAndTouches();
    // Events that are already on their way would come here otherwise
    eis_device_set_user_data(m_device, nullptr);
    eis_device_remove(m_device);
    eis_device_unref(m_device);
}

void EisDevice::releasePressedAndTouches()
{
    quint32 button;
    bool clicked = false;
    while (Facet::facet_remote_let_go_button(*held, button)) {
        Q_EMIT pointerButtonChanged(button, PointerButtonState::Released, currentTime(), this);
        clicked = true;
    }
    if (clicked) {
        Q_EMIT pointerFrame(this); // other programs only look at the button then
    }
    releaseKeys();
    if (Facet::facet_remote_lift_all(*held)) {
        Q_EMIT touchCanceled(this);
    }
}

void EisDevice::releaseKeys()
{
    quint32 key;
    while (Facet::facet_remote_let_go_key(*held, key)) {
        Q_EMIT keyChanged(key, KeyboardKeyState::Released, currentTime(), this);
    }
}

void EisDevice::changeDevice(eis_device *device)
{
    // Whatever the program still sends for the old one doesn't count, so it couldn't let go of anything
    releasePressedAndTouches();
    eis_device_set_user_data(m_device, nullptr);
    eis_device_remove(m_device);
    eis_device_unref(m_device);
    m_device = device;
    eis_device_set_user_data(device, this);
    eis_device_add(device);
    if (m_enabled) {
        eis_device_resume(device);
    }
}

void EisDevice::setEmulating(bool emulating)
{
    if (emulating) {
        m_releaseTimer->stop();
    } else {
        m_releaseTimer->start();
    }
}

QString EisDevice::name() const
{
    return QString::fromUtf8(eis_device_get_name(m_device));
}

bool EisDevice::isEnabled() const
{
    return m_enabled;
}

void EisDevice::setEnabled(bool enabled)
{
    m_enabled = enabled;
    enabled ? eis_device_resume(m_device) : eis_device_pause(m_device);
}

bool EisDevice::isKeyboard() const
{
    return eis_device_has_capability(m_device, EIS_DEVICE_CAP_KEYBOARD);
}

bool EisDevice::isPointer() const
{
    return eis_device_has_capability(m_device, EIS_DEVICE_CAP_POINTER) || eis_device_has_capability(m_device, EIS_DEVICE_CAP_POINTER_ABSOLUTE);
}

bool EisDevice::isTouchpad() const
{
    return false;
}

bool EisDevice::isTouch() const
{
    return eis_device_has_capability(m_device, EIS_DEVICE_CAP_TOUCH);
}

bool EisDevice::isTabletTool() const
{
    return false;
}

bool EisDevice::isTabletPad() const
{
    return false;
}

bool EisDevice::isTabletModeSwitch() const
{
    return false;
}

bool EisDevice::isLidSwitch() const
{
    return false;
}

void EisDevice::sendKey(uint32_t keyCode, KeyboardKeyState state)
{
    if (Facet::facet_remote_press_key(*held, keyCode, state == KeyboardKeyState::Pressed)) {
        Q_EMIT keyChanged(keyCode, state, currentTime(), this);
    }
}

void EisDevice::sendKeySym(xkb_keysym_t keySym, KeyboardKeyState keyState)
{
    Xkb *const xkb = input()->keyboard()->xkb();
    const std::optional<Xkb::KeyCode> keyCode = xkb->keycodeFromKeysym(keySym);
    const auto typing = Facet::facet_remote_typing(keySym, keyState == KeyboardKeyState::Pressed, keyCode.has_value());
    if (typing == Facet::RemoteTyping::OwnKeymap) {
        releaseKeys(); // or modifiers of ours would come back below, and nobody would let go of them
    }
    // The modifiers are set to a known state for our key and then back to what they are now.
    xkb_state *state = xkb->state();
    const xkb_mod_mask_t depressed = xkb_state_serialize_mods(state, XKB_STATE_MODS_DEPRESSED);
    const xkb_mod_mask_t latched = xkb_state_serialize_mods(state, XKB_STATE_MODS_LATCHED);
    const xkb_mod_mask_t locked = xkb_state_serialize_mods(state, XKB_STATE_MODS_LOCKED);
    const xkb_layout_index_t layout = xkb_state_serialize_layout(state, XKB_STATE_LAYOUT_EFFECTIVE);
    switch (typing) {
    case Facet::RemoteTyping::Nothing:
        break;
    case Facet::RemoteTyping::Plain:
        sendKey(keyCode->keyCode, keyState);
        break;
    case Facet::RemoteTyping::WithModifiers:
        xkb->updateModifiers(depressed | keyCode->modifiers, latched, locked, layout);
        sendKey(keyCode->keyCode, keyState);
        xkb->updateModifiers(depressed, latched, locked, layout);
        break;
    case Facet::RemoteTyping::OwnKeymap:
        if (!xkb->updateToKeymapForKeySym(Xkb::scratchKeycode, keySym)) {
            break;
        }
        sendKey(Xkb::scratchKeycode, KeyboardKeyState::Pressed);
        releaseKeys();
        xkb->reconfigure();
        xkb->updateModifiers(depressed, latched, locked, layout);
        // Somebody else can hold some. A new state only lets go of a modifier if it has seen its key go down. XKB's numbers
        // for keys begin 8 later than Linux's.
        for (const uint32_t key : input()->keyboard()->pressedKeys()) {
            xkb_state_update_key(xkb->state(), key + 8, XKB_KEY_DOWN);
        }
        xkb->updateModifiers(depressed, latched, locked, layout);
        break;
    }
}

}
