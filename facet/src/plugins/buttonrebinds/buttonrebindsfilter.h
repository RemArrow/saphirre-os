/*
    SPDX-FileCopyrightText: 2022 David Redondo <kde@david-redono.de>
    SPDX-FileCopyrightText: 2022 Harald Sitter <sitter@kde.org>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include "core/inputdevice.h"
#include "facet/rebinds.h"
#include "input.h"
#include "input_event.h"
#include "input_event_spy.h"
#include "plugin.h"

class InputDevice : public KWin::InputDevice
{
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

class ButtonRebindsFilter;

// Other filters keep some events for themselves, such as the one for dark screens. This one sees every button that goes up.
class ReleaseSpy : public KWin::InputEventSpy
{
public:
    explicit ReleaseSpy(ButtonRebindsFilter *filter);
    void pointerButton(KWin::PointerButtonEvent *event) override;
    void tabletPadButtonEvent(KWin::TabletPadButtonEvent *event) override;
    void tabletToolButtonEvent(KWin::TabletToolButtonEvent *event) override;

private:
    ButtonRebindsFilter *const m_filter;
};

class ButtonRebindsFilter : public KWin::Plugin, public KWin::InputEventFilter
{
    Q_OBJECT

public:
    explicit ButtonRebindsFilter();
    ~ButtonRebindsFilter() override;
    bool pointerButton(KWin::PointerButtonEvent *event) override;
    bool tabletToolProximityEvent(KWin::TabletToolProximityEvent *event) override;
    bool tabletToolAxisEvent(KWin::TabletToolAxisEvent *event) override;
    bool tabletToolTipEvent(KWin::TabletToolTipEvent *event) override;
    bool tabletPadButtonEvent(KWin::TabletPadButtonEvent *event) override;
    bool tabletToolButtonEvent(KWin::TabletToolButtonEvent *event) override;
    bool tabletPadDialEvent(KWin::TabletPadDialEvent *event) override;
    bool tabletPadRingEvent(KWin::TabletPadRingEvent *event) override;

    void goesUp(KWin::Facet::RebindSource source, const QString &device, uint button, std::chrono::microseconds timestamp);

private:
    void letGoOfMissed();
    void loadConfig(const KConfigGroup &group);
    void removeDevice();
    bool send(KWin::Facet::RebindSource source, const QString &device, uint button, uint mode, bool pressed, double delta, std::chrono::microseconds timestamp);
    bool findKey(KWin::Facet::RebindAnswer &answer) const;
    bool follow(const KWin::Facet::RebindAnswer &answer, KWin::InputDeviceTabletTool *tool, bool pressed, double delta, std::chrono::microseconds time);
    bool sendCodes(const KWin::Facet::KeyCodes &codes, bool pressed, std::chrono::microseconds time);
    bool sendMouseButton(quint32 button, bool pressed, std::chrono::microseconds time);
    bool sendMousePosition(QPointF position, std::chrono::microseconds time);
    bool sendMouseFrame();
    bool sendTabletToolButton(quint32 button, bool pressed, KWin::InputDeviceTabletTool *tool, std::chrono::microseconds time);
    bool sendScrollWheel(double v120, std::chrono::microseconds time);

    struct Release
    {
        KWin::Facet::RebindSource source;
        QString device;
        uint button;
        std::chrono::microseconds time;
    };

    std::unique_ptr<InputDevice> m_inputDevice;
    const std::unique_ptr<KWin::Facet::Rebinds, decltype(&KWin::Facet::facet_rebinds_free)> m_rebinds{KWin::Facet::facet_rebinds_new(), KWin::Facet::facet_rebinds_free};
    KConfigWatcher::Ptr m_configWatcher;
    QPointer<KWin::InputDeviceTabletTool> m_tabletTool;
    QPointer<KWin::InputDeviceTabletTool> m_heldTool; // whose button went down last because of another button
    ReleaseSpy m_spy{this};
    QList<Release> m_missed; // or not yet here
    QPointF m_tabletCursorPos;
    qreal m_initialRingPosition = -1;
};
