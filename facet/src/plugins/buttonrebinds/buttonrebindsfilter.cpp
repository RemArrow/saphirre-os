/*
    SPDX-FileCopyrightText: 2022 David Redondo <kde@david-redono.de>
    SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "buttonrebindsfilter.h"
#include "buttonrebinds_debug.h"

#include "cursor.h"
#include "input_event.h"
#include "keyboard_input.h"
#include "xkb.h"

#include <QKeySequence>
#include <QMetaEnum>

namespace Facet = KWin::Facet;
using Facet::RebindSource;

// Tells us that we are already in a binding event
class RebindScope
{
    static uint s_scopes;

public:
    RebindScope()
    {
        s_scopes++;
    }
    ~RebindScope()
    {
        Q_ASSERT(s_scopes > 0);
        s_scopes--;
    }
    Q_DISABLE_COPY_MOVE(RebindScope)
    static bool isRebinding()
    {
        return s_scopes > 0;
    }
};
uint RebindScope::s_scopes = 0;

QString InputDevice::name() const
{
    return QStringLiteral("Button rebinding device");
}

void InputDevice::setEnabled(bool enabled)
{
}

bool InputDevice::isEnabled() const
{
    return true;
}

bool InputDevice::isKeyboard() const
{
    return true;
}

bool InputDevice::isLidSwitch() const
{
    return false;
}

bool InputDevice::isPointer() const
{
    return true;
}

bool InputDevice::isTabletModeSwitch() const
{
    return false;
}

bool InputDevice::isTabletPad() const
{
    return true;
}

bool InputDevice::isTabletTool() const
{
    return true;
}

bool InputDevice::isTouch() const
{
    return false;
}

bool InputDevice::isTouchpad() const
{
    return false;
}

ReleaseSpy::ReleaseSpy(ButtonRebindsFilter *filter)
    : m_filter(filter)
{
}

void ReleaseSpy::pointerButton(KWin::PointerButtonEvent *event)
{
    if (event->state == KWin::PointerButtonState::Released) {
        m_filter->goesUp(RebindSource::Pointer, {}, event->button, event->timestamp);
    }
}

void ReleaseSpy::tabletPadButtonEvent(KWin::TabletPadButtonEvent *event)
{
    if (!event->pressed) {
        m_filter->goesUp(RebindSource::Pad, event->device->name(), event->button, event->time);
    }
}

void ReleaseSpy::tabletToolButtonEvent(KWin::TabletToolButtonEvent *event)
{
    if (!event->pressed) {
        m_filter->goesUp(RebindSource::Tool, event->device->name(), event->button, event->time);
    }
}

ButtonRebindsFilter::ButtonRebindsFilter()
    : KWin::InputEventFilter(KWin::InputFilterOrder::ButtonRebind)
    , m_configWatcher(KConfigWatcher::create(KSharedConfig::openConfig("kcminputrc")))
{
    const QLatin1StringView groupName("ButtonRebinds");
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this, groupName](const KConfigGroup &group) {
        // We want to get the top-most parent in the config file, since our ButtonRebinds configs tend to be very nested
        auto parent = group.parent();
        while (parent.name() != "<default>") {
            if (parent.name() == groupName) {
                loadConfig(parent);
                return;
            }
            parent = parent.parent();
        }
    });
    loadConfig(m_configWatcher->config()->group(groupName));
}

ButtonRebindsFilter::~ButtonRebindsFilter()
{
    removeDevice();
}

void ButtonRebindsFilter::removeDevice()
{
    if (!m_inputDevice) {
        return;
    }
    // Whoever holds a button now can't let go of what went down instead later on.
    const auto now = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch());
    Facet::RebindAnswer held;
    while (Facet::facet_rebinds_let_go(m_rebinds.get(), held)) {
        follow(held, m_heldTool, false, 0, now);
    }
    KWin::input()->removeInputDevice(m_inputDevice.get());
    m_inputDevice.reset();
}

void ButtonRebindsFilter::loadConfig(const KConfigGroup &group)
{
    Q_ASSERT(QLatin1StringView("ButtonRebinds") == group.name());
    removeDevice();
    KWin::input()->uninstallInputEventFilter(this);
    KWin::input()->uninstallInputEventSpy(&m_spy);
    Facet::facet_rebinds_clear(m_rebinds.get());

    bool foundActions = false;
    const auto read = [&](RebindSource source, const QString &device, const QString &button, const QString &mode, const KConfigGroup &group, const QString &key) {
        const QStringList entry = group.readEntry(key, QStringList());
        const QList<Facet::Utf16> words(entry.begin(), entry.end());
        uint32_t keys[2] = {};
        for (int i = 0; i < 2 && i + 1 < entry.size(); ++i) {
            if (const auto sequence = QKeySequence::fromString(entry[i + 1], QKeySequence::PortableText); !sequence.isEmpty()) {
                keys[i] = sequence[0].toCombined();
            }
        }
        const auto [found, wrong] = Facet::facet_rebinds_add(m_rebinds.get(), source, device, button, mode, words.data(), words.size(), keys);
        foundActions |= found;
        if (wrong) {
            qCWarning(KWIN_BUTTONREBINDS) << "Failed to rebind to" << entry;
        }
    };
    const QString noMode = QStringLiteral("0");

    const auto mouseButtonEnum = QMetaEnum::fromType<Qt::MouseButtons>();
    const auto mouseGroup = group.group(QStringLiteral("Mouse"));
    const auto mouseGroupKeys = mouseGroup.keyList();
    for (const QString &configKey : mouseGroupKeys) {
        const int mappedButton = mouseButtonEnum.keyToValue(configKey.toLatin1());
        if (mappedButton != -1) {
            read(RebindSource::Pointer, QString(), QString::number(uint(mappedButton)), noMode, mouseGroup, configKey);
        }
    }

    const std::pair<QString, RebindSource> kinds[] = {
        {QStringLiteral("Tablet"), RebindSource::Pad},
        {QStringLiteral("TabletTool"), RebindSource::Tool},
        {QStringLiteral("TabletDial"), RebindSource::Dial},
        {QStringLiteral("TabletRing"), RebindSource::Ring},
    };
    for (const auto &[name, source] : kinds) {
        const auto kindGroup = group.group(name);
        const auto devices = kindGroup.groupList();
        for (const QString &device : devices) {
            const auto deviceGroup = kindGroup.group(device);
            // Rings have a group for each mode.
            const auto modes = source == RebindSource::Ring ? deviceGroup.groupList() : QStringList{noMode};
            for (const QString &mode : modes) {
                const auto buttonsGroup = source == RebindSource::Ring ? deviceGroup.group(mode) : deviceGroup;
                const auto buttons = buttonsGroup.keyList();
                for (const QString &button : buttons) {
                    read(source, device, button, mode, buttonsGroup, button);
                }
            }
        }
    }

    if (foundActions) {
        KWin::input()->installInputEventFilter(this);
        KWin::input()->installInputEventSpy(&m_spy);

        m_inputDevice = std::make_unique<InputDevice>();
        KWin::input()->addInputDevice(m_inputDevice.get());
    }
}

bool ButtonRebindsFilter::pointerButton(KWin::PointerButtonEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }

    return send(RebindSource::Pointer, {}, event->button, 0, event->state == KWin::PointerButtonState::Pressed, 0, event->timestamp);
}

bool ButtonRebindsFilter::tabletToolProximityEvent(KWin::TabletToolProximityEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    m_tabletCursorPos = event->position;
    return false;
}

bool ButtonRebindsFilter::tabletToolAxisEvent(KWin::TabletToolAxisEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    m_tabletCursorPos = event->position;
    return false;
}

bool ButtonRebindsFilter::tabletToolTipEvent(KWin::TabletToolTipEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    m_tabletCursorPos = event->position;
    return false;
}

bool ButtonRebindsFilter::tabletPadButtonEvent(KWin::TabletPadButtonEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    return send(RebindSource::Pad, event->device->name(), event->button, 0, event->pressed, 0, event->time);
}

bool ButtonRebindsFilter::tabletToolButtonEvent(KWin::TabletToolButtonEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    m_tabletTool = event->tool;
    return send(RebindSource::Tool, event->device->name(), event->button, 0, event->pressed, 0, event->time);
}

bool ButtonRebindsFilter::tabletPadDialEvent(KWin::TabletPadDialEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }
    return send(RebindSource::Dial, event->device->name(), event->number, 0, false, event->delta, event->time);
}

bool ButtonRebindsFilter::tabletPadRingEvent(KWin::TabletPadRingEvent *event)
{
    if (RebindScope::isRebinding()) {
        return false;
    }

    double turned = 0;
    if (!Facet::facet_rebinds_turn(m_initialRingPosition, event->position, turned)) {
        return false;
    }
    // It has to go on from where it was until it's far enough for something.
    const bool sent = send(RebindSource::Ring, event->device->name(), event->number, event->mode, false, turned, event->time);
    if (sent) {
        m_initialRingPosition = event->position;
    }
    return sent;
}

void ButtonRebindsFilter::goesUp(RebindSource source, const QString &device, uint button, std::chrono::microseconds timestamp)
{
    if (RebindScope::isRebinding()) {
        return;
    }
    if (m_missed.isEmpty()) {
        // By then all filters have had it.
        QMetaObject::invokeMethod(this, &ButtonRebindsFilter::letGoOfMissed, Qt::QueuedConnection);
    }
    m_missed.push_back({source, device, button, timestamp});
}

void ButtonRebindsFilter::letGoOfMissed()
{
    for (const auto &[source, device, button, time] : std::exchange(m_missed, {})) {
        if (Facet::RebindAnswer held; Facet::facet_rebinds_release(m_rebinds.get(), source, device, button, held)) {
            follow(held, m_heldTool, false, 0, time);
        }
    }
}

bool ButtonRebindsFilter::send(RebindSource source, const QString &device, uint button, uint mode, bool pressed, double delta, std::chrono::microseconds timestamp)
{
    m_missed.removeIf([&](const Release &release) {
        return release.source == source && release.button == button && release.device == device;
    });

    Facet::RebindAnswer held;
    if (Facet::facet_rebinds_release(m_rebinds.get(), source, device, button, held)) {
        // If it goes down once more, somebody before us kept the event with which it went up.
        follow(held, m_heldTool, false, 0, timestamp);
        if (!pressed) {
            return true;
        }
    }

    auto answer = Facet::facet_rebinds_answer(m_rebinds.get(), source, device, button, mode, pressed, delta);
    if (!findKey(answer) || !follow(answer, m_tabletTool, pressed, delta, timestamp)) {
        return false;
    }
    if (pressed) {
        Facet::facet_rebinds_hold(m_rebinds.get(), source, device, button, answer);
        if (answer.what == Facet::RebindWhat::ToolButton) {
            m_heldTool = m_tabletTool;
        }
    }
    return true;
}

bool ButtonRebindsFilter::follow(const Facet::RebindAnswer &answer, KWin::InputDeviceTabletTool *tool, bool pressed, double delta, std::chrono::microseconds timestamp)
{
    if (answer.place) {
        sendMousePosition(m_tabletCursorPos, timestamp);
    }
    switch (answer.what) {
    case Facet::RebindWhat::Pass:
        return false;
    case Facet::RebindWhat::Swallow:
        // Intentional, we don't want to anything to anybody
        return true;
    case Facet::RebindWhat::Key: {
        RebindScope scope;
        return sendCodes(answer.codes, pressed, timestamp);
    }
    case Facet::RebindWhat::Tap: {
        RebindScope scope;
        sendCodes(answer.codes, true, timestamp);
        return sendCodes(answer.codes, false, timestamp);
    }
    case Facet::RebindWhat::Button:
        sendCodes(answer.codes, pressed, timestamp);
        sendMouseButton(answer.number, pressed, timestamp);
        return sendMouseFrame();
    case Facet::RebindWhat::ToolButton:
        return sendTabletToolButton(answer.number, pressed, tool, timestamp);
    case Facet::RebindWhat::Scroll:
        sendScrollWheel(delta, timestamp);
        return sendMouseFrame();
    }
    return false;
}

// Where its key is on this keyboard, if it's about one
bool ButtonRebindsFilter::findKey(Facet::RebindAnswer &answer) const
{
    if (answer.what != Facet::RebindWhat::Key && answer.what != Facet::RebindWhat::Tap) {
        return true;
    }
    if (const uint32_t code = Facet::facet_rebinds_modifier(answer.number)) {
        answer.codes = {.all = {code}, .count = 1};
        return true;
    }

    uint32_t symbols[Facet::mostSymbols] = {};
    const size_t count = Facet::facet_rebinds_symbols(answer.number, symbols);
    for (size_t i = 0; i < count; ++i) {
        if (const auto code = KWin::input()->keyboard()->xkb()->keycodeFromKeysym(symbols[i])) {
            answer.codes = Facet::facet_rebinds_codes(answer.number, code->keyCode, code->level);
            return true;
        }
    }
    qCWarning(KWIN_BUTTONREBINDS) << "Could not convert" << QKeyCombination::fromCombined(answer.number) << "to keycode";
    return false;
}

bool ButtonRebindsFilter::sendCodes(const Facet::KeyCodes &codes, bool pressed, std::chrono::microseconds time)
{
    for (const uint32_t code : codes) {
        Q_EMIT m_inputDevice->keyChanged(code, pressed ? KWin::KeyboardKeyState::Pressed : KWin::KeyboardKeyState::Released, time, m_inputDevice.get());
    }
    return true;
}

bool ButtonRebindsFilter::sendMouseButton(quint32 button, bool pressed, std::chrono::microseconds time)
{
    RebindScope scope;
    Q_EMIT m_inputDevice->pointerButtonChanged(button, KWin::PointerButtonState(pressed), time, m_inputDevice.get());
    return true;
}

bool ButtonRebindsFilter::sendMousePosition(QPointF position, std::chrono::microseconds time)
{
    RebindScope scope;
    Q_EMIT m_inputDevice->pointerMotionAbsolute(position, time, m_inputDevice.get());
    return true;
}

bool ButtonRebindsFilter::sendMouseFrame()
{
    RebindScope scope;
    Q_EMIT m_inputDevice->pointerFrame(m_inputDevice.get());
    return true;
}

bool ButtonRebindsFilter::sendTabletToolButton(quint32 button, bool pressed, KWin::InputDeviceTabletTool *tool, std::chrono::microseconds time)
{
    if (!tool) {
        return false;
    }
    RebindScope scope;
    Q_EMIT m_inputDevice->tabletToolButtonEvent(button, pressed, tool, time, m_inputDevice.get());
    return true;
}

bool ButtonRebindsFilter::sendScrollWheel(double v120, std::chrono::microseconds time)
{
    RebindScope scope;
    Q_EMIT m_inputDevice->pointerAxisChanged(KWin::PointerAxis::Vertical, v120 > 0 ? 15 : -15, v120, KWin::PointerAxisSource::Wheel, false, false, time, m_inputDevice.get());
    Q_EMIT m_inputDevice->pointerFrame(m_inputDevice.get());
    return true;
}

#include "moc_buttonrebindsfilter.cpp"
