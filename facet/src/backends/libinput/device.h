/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "core/backendoutput.h"
#include "core/inputdevice.h"
#include "facet/devices.h"

#include <libinput.h>

#include <KConfigGroup>
#include <QEasingCurve>

#include <QList>
#include <QMatrix4x4>
#include <QObject>
#include <QPointer>
#include <QSizeF>

struct libinput_device;

namespace KWin
{

class LogicalOutput;

namespace LibInput
{

class TabletTool : public InputDeviceTabletTool
{
    Q_OBJECT

public:
    explicit TabletTool(libinput_tablet_tool *handle);
    ~TabletTool() override;

    libinput_tablet_tool *handle() const;

    quint64 serialId() const override;
    quint64 uniqueId() const override;

    Type type() const override;
    QList<Capability> capabilities() const override;

private:
    libinput_tablet_tool *const m_handle;
};

class KWIN_EXPORT Device : public InputDevice
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.kde.KWin.InputDevice")
    //
    // general
    Q_PROPERTY(bool keyboard READ isKeyboard CONSTANT)
    Q_PROPERTY(bool alphaNumericKeyboard READ isAlphaNumericKeyboard CONSTANT)
    Q_PROPERTY(bool pointer READ isPointer CONSTANT)
    Q_PROPERTY(bool touchpad READ isTouchpad CONSTANT)
    Q_PROPERTY(bool touch READ isTouch CONSTANT)
    Q_PROPERTY(bool tabletTool READ isTabletTool CONSTANT)
    Q_PROPERTY(bool tabletPad READ isTabletPad CONSTANT)
    Q_PROPERTY(bool gestureSupport READ supportsGesture CONSTANT)
    Q_PROPERTY(QString name READ name CONSTANT)
    Q_PROPERTY(QString sysName READ sysName CONSTANT)
    Q_PROPERTY(QString outputName READ outputName WRITE setOutputName NOTIFY outputNameChanged)
    Q_PROPERTY(QSizeF size READ size CONSTANT)
    Q_PROPERTY(quint32 product READ product CONSTANT)
    Q_PROPERTY(quint32 vendor READ vendor CONSTANT)
    Q_PROPERTY(bool supportsDisableEvents READ supportsDisableEvents CONSTANT)
    Q_PROPERTY(bool enabled READ isEnabled WRITE setEnabled NOTIFY enabledChanged)
    Q_PROPERTY(bool enabledByDefault READ isEnabledByDefault CONSTANT)
    //
    // advanced
    Q_PROPERTY(int supportedButtons READ supportedButtons CONSTANT)
    Q_PROPERTY(bool supportsCalibrationMatrix READ supportsCalibrationMatrix CONSTANT)
    Q_PROPERTY(QString defaultCalibrationMatrix READ defaultCalibrationMatrix CONSTANT)
    Q_PROPERTY(QString calibrationMatrix READ serializedCalibrationMatrix WRITE setCalibrationMatrix NOTIFY calibrationMatrixChanged)
    Q_PROPERTY(Qt::ScreenOrientation orientation READ orientation WRITE setOrientation NOTIFY orientationChanged)
    Q_PROPERTY(int orientationDBus READ orientation WRITE setOrientationDBus NOTIFY orientationChanged)

    Q_PROPERTY(bool supportsLeftHanded READ supportsLeftHanded CONSTANT)
    Q_PROPERTY(bool leftHandedEnabledByDefault READ leftHandedEnabledByDefault CONSTANT)
    Q_PROPERTY(bool leftHanded READ isLeftHanded WRITE setLeftHanded NOTIFY leftHandedChanged)

    Q_PROPERTY(bool supportsDisableEventsOnExternalMouse READ supportsDisableEventsOnExternalMouse CONSTANT)
    Q_PROPERTY(bool disableEventsOnExternalMouseEnabledByDefault READ disableEventsOnExternalMouseEnabledByDefault CONSTANT)
    Q_PROPERTY(bool disableEventsOnExternalMouse READ isDisableEventsOnExternalMouse WRITE setDisableEventsOnExternalMouse NOTIFY disableEventsOnExternalMouseChanged)

    Q_PROPERTY(bool supportsDisableWhileTyping READ supportsDisableWhileTyping CONSTANT)
    Q_PROPERTY(bool disableWhileTypingEnabledByDefault READ disableWhileTypingEnabledByDefault CONSTANT)
    Q_PROPERTY(bool disableWhileTyping READ isDisableWhileTyping WRITE setDisableWhileTyping NOTIFY disableWhileTypingChanged)
    //
    // acceleration speed and profile
    Q_PROPERTY(bool supportsPointerAcceleration READ supportsPointerAcceleration CONSTANT)
    Q_PROPERTY(qreal defaultPointerAcceleration READ defaultPointerAcceleration CONSTANT)
    Q_PROPERTY(qreal pointerAcceleration READ pointerAcceleration WRITE setPointerAcceleration NOTIFY pointerAccelerationChanged)

    Q_PROPERTY(bool supportsPointerAccelerationProfileFlat READ supportsPointerAccelerationProfileFlat CONSTANT)
    Q_PROPERTY(bool defaultPointerAccelerationProfileFlat READ defaultPointerAccelerationProfileFlat CONSTANT)
    Q_PROPERTY(bool pointerAccelerationProfileFlat READ pointerAccelerationProfileFlat WRITE setPointerAccelerationProfileFlat NOTIFY pointerAccelerationProfileChanged)

    Q_PROPERTY(bool supportsPointerAccelerationProfileAdaptive READ supportsPointerAccelerationProfileAdaptive CONSTANT)
    Q_PROPERTY(bool defaultPointerAccelerationProfileAdaptive READ defaultPointerAccelerationProfileAdaptive CONSTANT)
    Q_PROPERTY(bool pointerAccelerationProfileAdaptive READ pointerAccelerationProfileAdaptive WRITE setPointerAccelerationProfileAdaptive NOTIFY pointerAccelerationProfileChanged)
    //
    // tapping
    Q_PROPERTY(int tapFingerCount READ tapFingerCount CONSTANT)
    Q_PROPERTY(bool tapToClickEnabledByDefault READ tapToClickEnabledByDefault CONSTANT)
    Q_PROPERTY(bool tapToClick READ isTapToClick WRITE setTapToClick NOTIFY tapToClickChanged)

    Q_PROPERTY(bool supportsLmrTapButtonMap READ supportsLmrTapButtonMap CONSTANT)
    Q_PROPERTY(bool lmrTapButtonMapEnabledByDefault READ lmrTapButtonMapEnabledByDefault CONSTANT)
    Q_PROPERTY(bool lmrTapButtonMap READ lmrTapButtonMap WRITE setLmrTapButtonMap NOTIFY tapButtonMapChanged)

    Q_PROPERTY(bool tapAndDragEnabledByDefault READ tapAndDragEnabledByDefault CONSTANT)
    Q_PROPERTY(bool tapAndDrag READ isTapAndDrag WRITE setTapAndDrag NOTIFY tapAndDragChanged)
    Q_PROPERTY(bool tapDragLockEnabledByDefault READ tapDragLockEnabledByDefault CONSTANT)
    Q_PROPERTY(bool tapDragLock READ isTapDragLock WRITE setTapDragLock NOTIFY tapDragLockChanged)

    Q_PROPERTY(bool supportsMiddleEmulation READ supportsMiddleEmulation CONSTANT)
    Q_PROPERTY(bool middleEmulationEnabledByDefault READ middleEmulationEnabledByDefault CONSTANT)
    Q_PROPERTY(bool middleEmulation READ isMiddleEmulation WRITE setMiddleEmulation NOTIFY middleEmulationChanged)
    //
    // scrolling
    Q_PROPERTY(bool supportsNaturalScroll READ supportsNaturalScroll CONSTANT)
    Q_PROPERTY(bool naturalScrollEnabledByDefault READ naturalScrollEnabledByDefault CONSTANT)
    Q_PROPERTY(bool naturalScroll READ isNaturalScroll WRITE setNaturalScroll NOTIFY naturalScrollChanged)

    Q_PROPERTY(bool supportsScrollTwoFinger READ supportsScrollTwoFinger CONSTANT)
    Q_PROPERTY(bool scrollTwoFingerEnabledByDefault READ scrollTwoFingerEnabledByDefault CONSTANT)
    Q_PROPERTY(bool scrollTwoFinger READ isScrollTwoFinger WRITE setScrollTwoFinger NOTIFY scrollMethodChanged)

    Q_PROPERTY(bool supportsScrollEdge READ supportsScrollEdge CONSTANT)
    Q_PROPERTY(bool scrollEdgeEnabledByDefault READ scrollEdgeEnabledByDefault CONSTANT)
    Q_PROPERTY(bool scrollEdge READ isScrollEdge WRITE setScrollEdge NOTIFY scrollMethodChanged)

    Q_PROPERTY(bool supportsScrollOnButtonDown READ supportsScrollOnButtonDown CONSTANT)
    Q_PROPERTY(bool scrollOnButtonDownEnabledByDefault READ scrollOnButtonDownEnabledByDefault CONSTANT)
    Q_PROPERTY(quint32 defaultScrollButton READ defaultScrollButton CONSTANT)
    Q_PROPERTY(bool scrollOnButtonDown READ isScrollOnButtonDown WRITE setScrollOnButtonDown NOTIFY scrollMethodChanged)
    Q_PROPERTY(quint32 scrollButton READ scrollButton WRITE setScrollButton NOTIFY scrollButtonChanged)

    Q_PROPERTY(bool scrollButtonLockEnabledByDefault READ scrollButtonLockEnabledByDefault CONSTANT)
    Q_PROPERTY(quint32 defaultScrollButtonLock READ defaultScrollButtonLock CONSTANT)
    Q_PROPERTY(bool scrollButtonLock READ isScrollButtonLock WRITE setScrollButtonLock NOTIFY scrollButtonLockChanged)

    Q_PROPERTY(qreal scrollFactor READ scrollFactor WRITE setScrollFactor NOTIFY scrollFactorChanged)
    //
    // switches
    Q_PROPERTY(bool switchDevice READ isSwitch CONSTANT)
    Q_PROPERTY(bool lidSwitch READ isLidSwitch CONSTANT)
    Q_PROPERTY(bool tabletModeSwitch READ isTabletModeSwitch CONSTANT)

    // Click Methods
    Q_PROPERTY(bool supportsClickMethodAreas READ supportsClickMethodAreas CONSTANT)
    Q_PROPERTY(bool defaultClickMethodAreas READ defaultClickMethodAreas CONSTANT)
    Q_PROPERTY(bool clickMethodAreas READ isClickMethodAreas WRITE setClickMethodAreas NOTIFY clickMethodChanged)

    Q_PROPERTY(bool supportsClickMethodClickfinger READ supportsClickMethodClickfinger CONSTANT)
    Q_PROPERTY(bool defaultClickMethodClickfinger READ defaultClickMethodClickfinger CONSTANT)
    Q_PROPERTY(bool clickMethodClickfinger READ isClickMethodClickfinger WRITE setClickMethodClickfinger NOTIFY clickMethodChanged)

    Q_PROPERTY(bool supportsOutputArea READ supportsOutputArea CONSTANT)
    Q_PROPERTY(QRectF defaultOutputArea READ defaultOutputArea CONSTANT)
    Q_PROPERTY(QRectF outputArea READ outputArea WRITE setOutputArea NOTIFY outputAreaChanged)
    Q_PROPERTY(bool defaultMapToWorkspace READ defaultMapToWorkspace CONSTANT)
    Q_PROPERTY(bool mapToWorkspace READ isMapToWorkspace WRITE setMapToWorkspace NOTIFY mapToWorkspaceChanged)
    Q_PROPERTY(QString deviceGroupId READ deviceGroupId CONSTANT)
    Q_PROPERTY(QString defaultPressureCurve READ defaultPressureCurve CONSTANT)
    Q_PROPERTY(QString pressureCurve READ serializedPressureCurve WRITE setPressureCurve NOTIFY pressureCurveChanged)
    Q_PROPERTY(quint32 tabletPadButtonCount READ tabletPadButtonCount CONSTANT)
    Q_PROPERTY(quint32 tabletPadDialCount READ tabletPadDialCount CONSTANT)
    Q_PROPERTY(quint32 tabletPadRingCount READ tabletPadRingCount CONSTANT)
    Q_PROPERTY(quint32 tabletPadStripCount READ tabletPadStripCount CONSTANT)
    Q_PROPERTY(bool supportsInputArea READ supportsInputArea CONSTANT)
    Q_PROPERTY(QRectF defaultInputArea READ defaultInputArea CONSTANT)
    Q_PROPERTY(QRectF inputArea READ inputArea WRITE setInputArea NOTIFY inputAreaChanged)
    Q_PROPERTY(QList<unsigned int> numModes READ numModes CONSTANT)
    Q_PROPERTY(QList<unsigned int> currentModes READ currentModes NOTIFY currentModesChanged)

    Q_PROPERTY(bool supportsPressureRange READ supportsPressureRange NOTIFY supportsPressureRangeChanged)
    Q_PROPERTY(double pressureRangeMin READ pressureRangeMin WRITE setPressureRangeMin NOTIFY pressureRangeMinChanged)
    Q_PROPERTY(double pressureRangeMax READ pressureRangeMax WRITE setPressureRangeMax NOTIFY pressureRangeMaxChanged)
    Q_PROPERTY(double defaultPressureRangeMin READ defaultPressureRangeMin CONSTANT)
    Q_PROPERTY(double defaultPressureRangeMax READ defaultPressureRangeMax CONSTANT)

    Q_PROPERTY(bool tabletToolIsRelative READ tabletToolIsRelative WRITE setTabletToolRelative NOTIFY tabletToolRelativeChanged)
    Q_PROPERTY(bool supportsRotation READ supportsRotation CONSTANT)
    /// rotation angle, as 0 to 360 degrees
    Q_PROPERTY(quint32 rotation READ rotation WRITE setRotation NOTIFY rotationChanged)
    Q_PROPERTY(quint32 defaultRotation READ defaultRotation CONSTANT)
    Q_PROPERTY(bool isVirtual READ isVirtual CONSTANT)

public:
    explicit Device(libinput_device *device, QObject *parent = nullptr);
    ~Device() override;
    /**
     * Takes the device off D-Bus, if it is there, so that one with the same name can take its place
     */
    void withdraw();

    bool isKeyboard() const override
    {
        return m_kinds.keyboard;
    }
    /**
     * Note that this has a lot of false positives
     */
    bool isAlphaNumericKeyboard() const
    {
        return m_kinds.alphaNumeric;
    }
    bool isPointer() const override
    {
        return m_kinds.pointer;
    }
    bool isTouchpad() const override
    {
        return m_kinds.touchpad;
    }
    bool isTouch() const override
    {
        return m_kinds.touch;
    }
    bool isTabletTool() const override
    {
        return m_kinds.tabletTool;
    }
    bool isTabletPad() const override
    {
        return m_kinds.tabletPad;
    }
    bool supportsGesture() const
    {
        return m_kinds.gestures;
    }
    bool isSwitch() const
    {
        return m_kinds.switches;
    }
    bool isLidSwitch() const override
    {
        return m_kinds.lid;
    }
    bool isTabletModeSwitch() const override
    {
        return m_kinds.tabletMode;
    }
    const Facet::DeviceKinds &kinds() const
    {
        return m_kinds;
    }
    QString name() const override
    {
        return m_name;
    }
    QString sysName() const
    {
        return m_sysName;
    }
    QString sysPath() const override
    {
        return m_sysPath;
    }
    QString outputName() const override
    {
        return m_outputName;
    }
    QString outputUuid() const
    {
        return m_outputUuid;
    }
    QSizeF size() const
    {
        return m_size;
    }
    quint32 product() const override
    {
        return m_product;
    }
    quint32 vendor() const override
    {
        return m_vendor;
    }
    quint32 busType() const override
    {
        return m_busType;
    }
    void *group() const override;
    Qt::MouseButtons supportedButtons() const
    {
        return m_supportedButtons;
    }

    // Setters only do something if the device supports it. libinput has to agree, and then it goes to the settings file.
    bool supportsDisableEvents() const
    {
        return can(Setting::Enabled);
    }
    bool isEnabledByDefault() const
    {
        return usual(Setting::Enabled) == 1;
    }
    bool isEnabled() const override
    {
        return m_setup.now[int(Setting::Enabled)] == 1;
    }
    void setEnabled(bool set) override
    {
        change(Setting::Enabled, set);
    }
    bool supportsDisableEventsOnExternalMouse() const
    {
        return can(Setting::OffWithMouse);
    }
    bool disableEventsOnExternalMouseEnabledByDefault() const
    {
        return usual(Setting::OffWithMouse) == 1;
    }
    bool isDisableEventsOnExternalMouse() const
    {
        return m_setup.now[int(Setting::OffWithMouse)] == 1;
    }
    void setDisableEventsOnExternalMouse(bool set)
    {
        change(Setting::OffWithMouse, set);
    }
    int tapFingerCount() const
    {
        return can(Setting::TapToClick);
    }
    bool tapToClickEnabledByDefault() const
    {
        return usual(Setting::TapToClick) == 1;
    }
    bool isTapToClick() const
    {
        return m_setup.now[int(Setting::TapToClick)] == 1;
    }
    void setTapToClick(bool set)
    {
        change(Setting::TapToClick, set);
    }
    bool tapAndDragEnabledByDefault() const
    {
        return usual(Setting::TapAndDrag) == 1;
    }
    bool isTapAndDrag() const
    {
        return m_setup.now[int(Setting::TapAndDrag)] == 1;
    }
    void setTapAndDrag(bool set)
    {
        change(Setting::TapAndDrag, set);
    }
    bool tapDragLockEnabledByDefault() const
    {
        return usual(Setting::TapDragLock) == 1;
    }
    bool isTapDragLock() const
    {
        return m_setup.now[int(Setting::TapDragLock)] == 1;
    }
    void setTapDragLock(bool set)
    {
        change(Setting::TapDragLock, set);
    }
    bool supportsLmrTapButtonMap() const
    {
        return can(Setting::LmrTapButtonMap);
    }
    bool lmrTapButtonMapEnabledByDefault() const
    {
        return usual(Setting::LmrTapButtonMap) == 1;
    }
    bool lmrTapButtonMap() const
    {
        return m_setup.now[int(Setting::LmrTapButtonMap)] == 1;
    }
    void setLmrTapButtonMap(bool set)
    {
        change(Setting::LmrTapButtonMap, set);
    }
    bool supportsDisableWhileTyping() const
    {
        return can(Setting::DisableWhileTyping);
    }
    bool disableWhileTypingEnabledByDefault() const
    {
        return usual(Setting::DisableWhileTyping) == 1;
    }
    bool isDisableWhileTyping() const
    {
        return m_setup.now[int(Setting::DisableWhileTyping)] == 1;
    }
    void setDisableWhileTyping(bool set)
    {
        change(Setting::DisableWhileTyping, set);
    }
    /**
     * In left handed mode, the left and the right button change places.
     */
    bool supportsLeftHanded() const
    {
        return can(Setting::LeftHanded);
    }
    bool leftHandedEnabledByDefault() const
    {
        return usual(Setting::LeftHanded) == 1;
    }
    bool isLeftHanded() const
    {
        return m_setup.now[int(Setting::LeftHanded)] == 1;
    }
    void setLeftHanded(bool set)
    {
        change(Setting::LeftHanded, set);
    }
    bool supportsMiddleEmulation() const
    {
        return can(Setting::MiddleEmulation);
    }
    bool middleEmulationEnabledByDefault() const
    {
        return usual(Setting::MiddleEmulation) == 1;
    }
    bool isMiddleEmulation() const
    {
        return m_setup.now[int(Setting::MiddleEmulation)] == 1;
    }
    void setMiddleEmulation(bool set)
    {
        change(Setting::MiddleEmulation, set);
    }
    bool supportsNaturalScroll() const
    {
        return can(Setting::NaturalScroll);
    }
    bool naturalScrollEnabledByDefault() const
    {
        return usual(Setting::NaturalScroll) == 1;
    }
    bool isNaturalScroll() const
    {
        return m_setup.now[int(Setting::NaturalScroll)] == 1;
    }
    void setNaturalScroll(bool set)
    {
        change(Setting::NaturalScroll, set);
    }
    bool supportsScrollTwoFinger() const
    {
        return can(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_2FG;
    }
    bool scrollTwoFingerEnabledByDefault() const
    {
        return int(usual(Setting::ScrollMethod)) == LIBINPUT_CONFIG_SCROLL_2FG;
    }
    bool isScrollTwoFinger() const
    {
        return chosen(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_2FG;
    }
    void setScrollTwoFinger(bool set)
    {
        change(Setting::ScrollMethod, LIBINPUT_CONFIG_SCROLL_2FG, set);
    }
    bool supportsScrollEdge() const
    {
        return can(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_EDGE;
    }
    bool scrollEdgeEnabledByDefault() const
    {
        return int(usual(Setting::ScrollMethod)) == LIBINPUT_CONFIG_SCROLL_EDGE;
    }
    bool isScrollEdge() const
    {
        return chosen(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_EDGE;
    }
    void setScrollEdge(bool set)
    {
        change(Setting::ScrollMethod, LIBINPUT_CONFIG_SCROLL_EDGE, set);
    }
    bool supportsScrollOnButtonDown() const
    {
        return can(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_ON_BUTTON_DOWN;
    }
    bool scrollOnButtonDownEnabledByDefault() const
    {
        return int(usual(Setting::ScrollMethod)) == LIBINPUT_CONFIG_SCROLL_ON_BUTTON_DOWN;
    }
    bool isScrollOnButtonDown() const
    {
        return chosen(Setting::ScrollMethod) & LIBINPUT_CONFIG_SCROLL_ON_BUTTON_DOWN;
    }
    void setScrollOnButtonDown(bool set)
    {
        change(Setting::ScrollMethod, LIBINPUT_CONFIG_SCROLL_ON_BUTTON_DOWN, set);
    }
    quint32 defaultScrollButton() const
    {
        return usual(Setting::ScrollButton);
    }
    quint32 scrollButton() const
    {
        return chosen(Setting::ScrollButton);
    }
    void setScrollButton(quint32 button)
    {
        change(Setting::ScrollButton, button);
    }
    quint32 defaultScrollButtonLock() const
    {
        return usual(Setting::ScrollButtonLock);
    }
    bool scrollButtonLockEnabledByDefault() const
    {
        return usual(Setting::ScrollButtonLock) == 1;
    }
    bool isScrollButtonLock() const
    {
        return m_setup.now[int(Setting::ScrollButtonLock)] == 1;
    }
    void setScrollButtonLock(bool set)
    {
        change(Setting::ScrollButtonLock, set);
    }
    qreal scrollFactor() const
    {
        return m_setup.now[int(Setting::ScrollFactor)];
    }
    void setScrollFactor(qreal factor)
    {
        change(Setting::ScrollFactor, factor);
    }

    bool supportsPointerAcceleration() const
    {
        return can(Setting::PointerAcceleration);
    }
    qreal defaultPointerAcceleration() const
    {
        return usual(Setting::PointerAcceleration);
    }
    qreal pointerAcceleration() const
    {
        return m_setup.now[int(Setting::PointerAcceleration)];
    }
    /**
     * @param acceleration mapped to range [-1,1] with -1 being the slowest, 1 being the fastest supported acceleration.
     */
    void setPointerAcceleration(qreal acceleration)
    {
        change(Setting::PointerAcceleration, acceleration);
    }
    bool supportsPointerAccelerationProfileFlat() const
    {
        return can(Setting::AccelerationProfile) & LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT;
    }
    bool defaultPointerAccelerationProfileFlat() const
    {
        return quint32(m_setup.usual[int(Setting::AccelerationProfile)]) & LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT;
    }
    bool pointerAccelerationProfileFlat() const
    {
        return chosen(Setting::AccelerationProfile) & LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT;
    }
    void setPointerAccelerationProfileFlat(bool set)
    {
        change(Setting::AccelerationProfile, LIBINPUT_CONFIG_ACCEL_PROFILE_FLAT, set);
    }
    bool supportsPointerAccelerationProfileAdaptive() const
    {
        return can(Setting::AccelerationProfile) & LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE;
    }
    bool defaultPointerAccelerationProfileAdaptive() const
    {
        return quint32(m_setup.usual[int(Setting::AccelerationProfile)]) & LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE;
    }
    bool pointerAccelerationProfileAdaptive() const
    {
        return chosen(Setting::AccelerationProfile) & LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE;
    }
    void setPointerAccelerationProfileAdaptive(bool set)
    {
        change(Setting::AccelerationProfile, LIBINPUT_CONFIG_ACCEL_PROFILE_ADAPTIVE, set);
    }
    bool supportsClickMethodAreas() const
    {
        return can(Setting::ClickMethod) & LIBINPUT_CONFIG_CLICK_METHOD_BUTTON_AREAS;
    }
    bool defaultClickMethodAreas() const
    {
        return int(usual(Setting::ClickMethod)) == LIBINPUT_CONFIG_CLICK_METHOD_BUTTON_AREAS;
    }
    bool isClickMethodAreas() const
    {
        return chosen(Setting::ClickMethod) == LIBINPUT_CONFIG_CLICK_METHOD_BUTTON_AREAS;
    }
    void setClickMethodAreas(bool set)
    {
        change(Setting::ClickMethod, LIBINPUT_CONFIG_CLICK_METHOD_BUTTON_AREAS, set);
    }
    bool supportsClickMethodClickfinger() const
    {
        return can(Setting::ClickMethod) & LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER;
    }
    bool defaultClickMethodClickfinger() const
    {
        return int(usual(Setting::ClickMethod)) == LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER;
    }
    bool isClickMethodClickfinger() const
    {
        return chosen(Setting::ClickMethod) == LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER;
    }
    void setClickMethodClickfinger(bool set)
    {
        change(Setting::ClickMethod, LIBINPUT_CONFIG_CLICK_METHOD_CLICKFINGER, set);
    }

    bool supportsCalibrationMatrix() const
    {
        return can(Setting::Orientation);
    }
    QString defaultCalibrationMatrix() const;
    QMatrix4x4 calibrationMatrix() const
    {
        return m_calibrationMatrix;
    }
    void setCalibrationMatrix(const QString &value);
    QString serializedCalibrationMatrix() const
    {
        return serializeMatrix(m_calibrationMatrix);
    }
    static QString serializeMatrix(const QMatrix4x4 &matrix);
    static QMatrix4x4 deserializeMatrix(const QString &matrix);
    Qt::ScreenOrientation orientation() const
    {
        return Qt::ScreenOrientation(int(m_setup.now[int(Setting::Orientation)]));
    }
    void setOrientation(Qt::ScreenOrientation orientation)
    {
        change(Setting::Orientation, int(orientation));
    }
    void setOrientationDBus(int orientation)
    {
        change(Setting::Orientation, orientation);
    }

    QString defaultPressureCurve() const;
    QEasingCurve pressureCurve() const
    {
        return m_pressureCurve;
    }
    QString serializedPressureCurve() const
    {
        return serializePressureCurve(m_pressureCurve);
    }
    void setPressureCurve(const QString &curve);
    static QString serializePressureCurve(const QEasingCurve &curve);
    static QEasingCurve deserializePressureCurve(const QString &curve);
    bool supportsPressureRange() const
    {
        return m_supportsPressureRange;
    }
    void setSupportsPressureRange(bool supported);
    double defaultPressureRangeMin() const
    {
        return usual(Setting::PressureRangeMin);
    }
    double pressureRangeMin() const
    {
        return m_setup.now[int(Setting::PressureRangeMin)];
    }
    void setPressureRangeMin(double value)
    {
        change(Setting::PressureRangeMin, value);
    }
    double defaultPressureRangeMax() const
    {
        return usual(Setting::PressureRangeMax);
    }
    double pressureRangeMax() const
    {
        return m_setup.now[int(Setting::PressureRangeMax)];
    }
    void setPressureRangeMax(double value)
    {
        change(Setting::PressureRangeMax, value);
    }

    /**
     * Sets the @p config to load the Device configuration from and to store each
     * successful Device configuration.
     */
    void setConfig(const KConfigGroup &config)
    {
        m_config = config;
    }
    void setDefaultConfig(const KConfigGroup &config)
    {
        m_defaultConfig = config;
    }
    /**
     * Loads the configuration and applies it to the Device
     */
    void loadConfiguration();

    /**
     * Sets the output name, and if a matching output is found,
     * also the UUID of that output
     */
    void setOutputName(const QString &name) override;
    void setOutputUuid(const QString &uuid);
    BackendOutput *output() const
    {
        return m_output;
    }
    void setOutput(BackendOutput *output)
    {
        m_output = output;
    }
    QRectF defaultOutputArea() const
    {
        return QRectF(0, 0, 1, 1);
    }
    bool supportsOutputArea() const
    {
        return m_kinds.tabletTool;
    }
    QRectF outputArea() const
    {
        return m_outputArea;
    }
    void setOutputArea(const QRectF &outputArea);
    bool defaultMapToWorkspace() const
    {
        return usual(Setting::MapToWorkspace) == 1;
    }
    bool isMapToWorkspace() const
    {
        return m_setup.now[int(Setting::MapToWorkspace)] == 1;
    }
    void setMapToWorkspace(bool set)
    {
        change(Setting::MapToWorkspace, set);
    }
    bool supportsInputArea() const;
    QRectF defaultInputArea() const
    {
        return QRectF(0, 0, 1, 1);
    }
    QRectF inputArea() const
    {
        return m_inputArea;
    }
    void setInputArea(const QRectF &inputArea);
    bool tabletToolIsRelative() const override
    {
        return m_setup.now[int(Setting::TabletToolRelative)] == 1;
    }
    void setTabletToolRelative(bool set)
    {
        change(Setting::TabletToolRelative, set);
    }
    bool supportsRotation() const
    {
        return can(Setting::Rotation);
    }
    quint32 defaultRotation() const
    {
        return usual(Setting::Rotation);
    }
    quint32 rotation() const
    {
        return chosen(Setting::Rotation);
    }
    void setRotation(quint32 degrees_cw)
    {
        change(Setting::Rotation, degrees_cw);
    }

    int tabletPadButtonCount() const override;
    int tabletPadDialCount() const override;
    int tabletPadRingCount() const override;
    int tabletPadStripCount() const override;
    QList<InputDeviceTabletPadModeGroup> modeGroups() const override;
    QList<unsigned int> numModes() const;
    QList<unsigned int> currentModes() const
    {
        return m_currentModes;
    }

    LEDs leds() const override
    {
        return m_leds;
    }
    void setLeds(LEDs leds) override;

    QString deviceGroupId() const
    {
        return m_deviceGroupId;
    }
    bool isVirtual() const
    {
        return m_isVirtual;
    }
    libinput_device *device() const
    {
        return m_device;
    }

    /**
     * Gets the Device for @p native. @c null if there is no Device for @p native.
     */
    static Device *get(libinput_device *native);

Q_SIGNALS:
    void tapButtonMapChanged();
    void calibrationMatrixChanged();
    void orientationChanged();
    void outputNameChanged();
    void leftHandedChanged();
    void disableWhileTypingChanged();
    void pointerAccelerationChanged();
    void pointerAccelerationProfileChanged();
    void enabledChanged();
    void disableEventsOnExternalMouseChanged();
    void tapToClickChanged();
    void tapAndDragChanged();
    void tapDragLockChanged();
    void middleEmulationChanged();
    void naturalScrollChanged();
    void scrollMethodChanged();
    void scrollButtonChanged();
    void scrollButtonLockChanged();
    void scrollFactorChanged();
    void clickMethodChanged();
    void outputAreaChanged();
    void mapToWorkspaceChanged();
    void pressureCurveChanged();
    void supportsPressureRangeChanged();
    void pressureRangeMinChanged();
    void pressureRangeMaxChanged();
    void inputAreaChanged();
    void tabletToolRelativeChanged();
    void rotationChanged();
    void currentModesChanged();

private:
    using Setting = Facet::Setting;

    quint32 can(Setting setting) const
    {
        return m_setup.can[int(setting)];
    }
    quint32 chosen(Setting setting) const
    {
        return m_setup.now[int(setting)];
    }
    // What the device has if the settings file says nothing about it. The file can say something for all devices of a kind.
    double usual(Setting setting) const;
    void change(Setting setting, double value, bool wanted = true);
    void load(Setting setting);
    void write(Setting setting, const auto &value);
    bool tellMatrix(const QMatrix4x4 &matrix, int orientation);
    QString ownOutputName() const;
    BackendOutput *takeOutput(auto &&fits);

    template<typename T>
    T defaultValue(const char *key, const T &fallback) const
    {
        if (m_defaultConfig.isValid() && m_defaultConfig.hasKey(key)) {
            return m_defaultConfig.readEntry(key, fallback);
        }

        return fallback;
    }

    libinput_device *m_device;
    Facet::DeviceKinds m_kinds{};
    Facet::DeviceSetup m_setup{};
    QString m_name;
    QString m_sysName;
    QString m_sysPath;
    QString m_outputName;
    QString m_outputUuid;
    QSizeF m_size;
    quint32 m_product;
    quint32 m_vendor;
    quint32 m_busType;
    Qt::MouseButtons m_supportedButtons = Qt::NoButton;

    KConfigGroup m_config;
    KConfigGroup m_defaultConfig;
    bool m_loading = false;

    QPointer<BackendOutput> m_output;
    QMatrix4x4 m_defaultCalibrationMatrix;
    QMatrix4x4 m_calibrationMatrix;
    QEasingCurve m_pressureCurve;
    bool m_supportsPressureRange = false;
    QRectF m_outputArea;
    QRectF m_inputArea;

    LEDs m_leds;
    QString m_deviceGroupId;
    QList<unsigned int> m_currentModes;
    bool m_isVirtual = false;
};

}
}

Q_DECLARE_METATYPE(KWin::LibInput::Device *)
