/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "device.h"

#include "config-kwin.h"

#include "core/output.h"
#include "core/outputbackend.h"
#include "libinput_logging.h"
#include "main.h"
#include "mousebuttons.h"
#include "pointer_input.h"

#include <QCryptographicHash>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMetaType>

#include <linux/input.h>

#ifndef KWIN_BUILD_TESTING
#include "workspace.h"
#endif

namespace KWin
{
namespace LibInput
{

TabletTool::TabletTool(libinput_tablet_tool *handle)
    : m_handle(libinput_tablet_tool_ref(handle))
{
}

TabletTool::~TabletTool()
{
    libinput_tablet_tool_unref(m_handle);
}

libinput_tablet_tool *TabletTool::handle() const
{
    return m_handle;
}

quint64 TabletTool::serialId() const
{
    return libinput_tablet_tool_get_serial(m_handle);
}

quint64 TabletTool::uniqueId() const
{
    return libinput_tablet_tool_get_tool_id(m_handle);
}

TabletTool::Type TabletTool::type() const
{
    return Type(Facet::facet_device_tool(libinput_tablet_tool_get_type(m_handle)));
}

QList<TabletTool::Capability> TabletTool::capabilities() const
{
    QList<Capability> capabilities;
    if (libinput_tablet_tool_has_pressure(m_handle)) {
        capabilities << Capability::Pressure;
    }
    if (libinput_tablet_tool_has_distance(m_handle)) {
        capabilities << Capability::Distance;
    }
    if (libinput_tablet_tool_has_rotation(m_handle)) {
        capabilities << Capability::Rotation;
    }
    if (libinput_tablet_tool_has_tilt(m_handle)) {
        capabilities << Capability::Tilt;
    }
    if (libinput_tablet_tool_has_slider(m_handle)) {
        capabilities << Capability::Slider;
    }
    if (libinput_tablet_tool_has_wheel(m_handle)) {
        capabilities << Capability::Wheel;
    }
    return capabilities;
}

// How libinput is asked about a setting: whether a device supports it, what it usually has and what it has now. Then how
// libinput is told, and who hears of a change. Where it knows nothing about something, there is nothing here.
struct Way
{
    double (*can)(libinput_device *);
    double (*usual)(libinput_device *);
    double (*now)(libinput_device *);
    bool (*tell)(libinput_device *, double);
    void (Device::*changed)();
};

template<auto function>
static double ask(libinput_device *device)
{
    return function(device);
}

template<auto function>
static bool tell(libinput_device *device, double value)
{
    // All switches of libinput's are 0 or 1 as well
    const auto call = [device, value]<typename T>(libinput_config_status (*told)(libinput_device *, T)) {
        return told(device, T(value));
    };
    return call(function) == LIBINPUT_CONFIG_STATUS_SUCCESS;
}

static Way way(Facet::Setting setting)
{
    using enum Facet::Setting;
#define ASK(name) ask<libinput_device_config_##name>
#define TELL(name) tell<libinput_device_config_##name>
    switch (setting) {
    case Enabled:
        return {ASK(send_events_get_modes), ASK(send_events_get_default_mode), ASK(send_events_get_mode), TELL(send_events_set_mode), &Device::enabledChanged};
    case OffWithMouse:
        return {nullptr, nullptr, nullptr, TELL(send_events_set_mode), &Device::disableEventsOnExternalMouseChanged};
    case LeftHanded:
        return {ASK(left_handed_is_available), ASK(left_handed_get_default), ASK(left_handed_get), TELL(left_handed_set), &Device::leftHandedChanged};
    case DisableWhileTyping:
        return {ASK(dwt_is_available), ASK(dwt_get_default_enabled), ASK(dwt_get_enabled), TELL(dwt_set_enabled), &Device::disableWhileTypingChanged};
    case PointerAcceleration:
        return {ASK(accel_is_available), ASK(accel_get_default_speed), ASK(accel_get_speed), TELL(accel_set_speed), &Device::pointerAccelerationChanged};
    case AccelerationProfile:
        return {ASK(accel_get_profiles), ASK(accel_get_default_profile), ASK(accel_get_profile), TELL(accel_set_profile), &Device::pointerAccelerationProfileChanged};
    case TapToClick:
        return {ASK(tap_get_finger_count), nullptr, ASK(tap_get_enabled), TELL(tap_set_enabled), &Device::tapToClickChanged};
    case LmrTapButtonMap:
        return {nullptr, ASK(tap_get_default_button_map), ASK(tap_get_button_map), TELL(tap_set_button_map), &Device::tapButtonMapChanged};
    case TapAndDrag:
        return {nullptr, nullptr, ASK(tap_get_drag_enabled), TELL(tap_set_drag_enabled), &Device::tapAndDragChanged};
    case TapDragLock:
        return {nullptr, ASK(tap_get_default_drag_lock_enabled), ASK(tap_get_drag_lock_enabled), TELL(tap_set_drag_lock_enabled), &Device::tapDragLockChanged};
    case MiddleEmulation:
        return {ASK(middle_emulation_is_available), ASK(middle_emulation_get_default_enabled), ASK(middle_emulation_get_enabled), TELL(middle_emulation_set_enabled), &Device::middleEmulationChanged};
    case NaturalScroll:
        return {ASK(scroll_has_natural_scroll), ASK(scroll_get_default_natural_scroll_enabled), ASK(scroll_get_natural_scroll_enabled), TELL(scroll_set_natural_scroll_enabled), &Device::naturalScrollChanged};
    case ScrollMethod:
        return {ASK(scroll_get_methods), ASK(scroll_get_default_method), ASK(scroll_get_method), TELL(scroll_set_method), &Device::scrollMethodChanged};
    case ScrollButton:
        return {nullptr, ASK(scroll_get_default_button), ASK(scroll_get_button), TELL(scroll_set_button), &Device::scrollButtonChanged};
    case ScrollButtonLock:
        return {nullptr, ASK(scroll_get_default_button_lock), ASK(scroll_get_button_lock), TELL(scroll_set_button_lock), &Device::scrollButtonLockChanged};
    case ClickMethod:
        return {ASK(click_get_methods), ASK(click_get_default_method), ASK(click_get_method), TELL(click_set_method), &Device::clickMethodChanged};
    case Rotation:
        return {ASK(rotation_is_available), ASK(rotation_get_default_angle), ASK(rotation_get_angle), TELL(rotation_set_angle), &Device::rotationChanged};
    case Orientation:
        return {ASK(calibration_has_matrix), nullptr, nullptr, nullptr, &Device::orientationChanged};
    case ScrollFactor:
        return {.changed = &Device::scrollFactorChanged};
    case MapToWorkspace:
        return {.changed = &Device::mapToWorkspaceChanged};
    case PressureRangeMin:
        return {.changed = &Device::pressureRangeMinChanged};
    case PressureRangeMax:
        return {.changed = &Device::pressureRangeMaxChanged};
    case TabletToolRelative:
        return {.changed = &Device::tabletToolRelativeChanged};
    default:
        return {};
    }
#undef ASK
#undef TELL
}

static QMatrix4x4 getMatrix(libinput_device *device, int (*getter)(libinput_device *, float[6]))
{
    float matrix[6];
    if (!getter(device, matrix)) {
        return {};
    }
    return QMatrix4x4{
        matrix[0], matrix[1], matrix[2], 0.0f,
        matrix[3], matrix[4], matrix[5], 0.0f,
        0.0f, 0.0f, 1.0f, 0.0f,
        0.0f, 0.0f, 0.0f, 1.0f};
}

Device::Device(libinput_device *device, QObject *parent)
    : InputDevice(parent)
    , m_device(device)
    , m_name(QString::fromLocal8Bit(libinput_device_get_name(m_device)))
    , m_sysName(QString::fromLocal8Bit(libinput_device_get_sysname(m_device)))
    , m_outputName(ownOutputName())
    , m_product(libinput_device_get_id_product(m_device))
    , m_vendor(libinput_device_get_id_vendor(m_device))
    , m_busType(libinput_device_get_id_bustype(m_device))
    , m_defaultCalibrationMatrix(getMatrix(m_device, &libinput_device_config_calibration_get_default_matrix))
    , m_calibrationMatrix(getMatrix(m_device, &libinput_device_config_calibration_get_matrix))
    , m_pressureCurve(deserializePressureCurve(defaultPressureCurve()))
    , m_outputArea(defaultOutputArea())
    , m_inputArea(defaultInputArea())
{
    libinput_device_ref(m_device);
    libinput_device_set_user_data(m_device, this);

    udev_device *const udevDevice = libinput_device_get_udev_device(m_device);
    m_sysPath = QString::fromLocal8Bit(udev_device_get_syspath(udevDevice));

    Facet::DeviceTraits traits{};
    for (int i = LIBINPUT_DEVICE_CAP_KEYBOARD; i <= LIBINPUT_DEVICE_CAP_SWITCH; ++i) {
        traits.capabilities |= quint32(libinput_device_has_capability(m_device, libinput_device_capability(i)) != 0) << i;
    }
    if (traits.capabilities & 1 << LIBINPUT_DEVICE_CAP_KEYBOARD) {
        for (uint key = KEY_1; key <= KEY_M; ++key) {
            traits.keys |= quint64(libinput_device_keyboard_has_key(m_device, key) != 0) << key;
        }
    }
    if (traits.capabilities & 1 << LIBINPUT_DEVICE_CAP_SWITCH) {
        traits.lid = libinput_device_switch_has_switch(m_device, LIBINPUT_SWITCH_LID);
        traits.tabletMode = libinput_device_switch_has_switch(m_device, LIBINPUT_SWITCH_TABLET_MODE);
    }
    traits.touchpad = udev_device_get_property_value(udevDevice, "ID_INPUT_TOUCHPAD") != nullptr;
    m_kinds = Facet::facet_device_kinds(traits);

    for (int i = 0; i < int(Setting::Count); ++i) {
        const Way way = LibInput::way(Setting(i));
        m_setup.can[i] = way.can ? way.can(m_device) : 0;
        m_setup.usual[i] = way.usual ? way.usual(m_device) : 0;
        m_setup.now[i] = way.now ? way.now(m_device) : 0;
    }
    Facet::facet_setup_tidy(m_setup);

    qreal width = 0;
    qreal height = 0;
    if (libinput_device_get_size(m_device, &width, &height) == 0) {
        m_size = QSizeF(width, height);
    }
    if (m_kinds.pointer) {
        // 0x120 is the first joystick Button
        for (int button = BTN_LEFT; button < 0x120; ++button) {
            if (libinput_device_pointer_has_button(m_device, button)) {
                m_supportedButtons |= buttonToQtMouseButton(button);
            }
        }
    }

    m_deviceGroupId = QCryptographicHash::hash(QString::asprintf("%p", group()).toLatin1(), QCryptographicHash::Sha1).toBase64();

    const int numGroups = libinput_device_tablet_pad_get_num_mode_groups(m_device);
    m_currentModes.reserve(numGroups);

    for (int groupIndex = 0; groupIndex < numGroups; ++groupIndex) {
        const auto modeGroup = libinput_device_tablet_pad_get_mode_group(m_device, groupIndex);
        m_currentModes.push_back(libinput_tablet_pad_mode_group_get_mode(modeGroup));
    }

    connect(this, &Device::tabletPadButtonEvent, this, [this](uint, bool, quint32 group, quint32 mode, bool isModeSwitch, std::chrono::microseconds, InputDevice *) {
        Q_ASSERT(group < m_currentModes.length());
        m_currentModes[group] = mode;
        Q_EMIT currentModesChanged();
    });

    if (udevDevice) {
        // In UDev, all virtual uinput devices have a devpath start with /devices/virtual
        const char *devPath = udev_device_get_devpath(udevDevice);
        m_isVirtual = devPath && strstr(devPath, "/devices/virtual/");
        udev_device_unref(udevDevice);
    }

    QDBusConnection::sessionBus().registerObject(QStringLiteral("/org/kde/KWin/InputDevice/") + m_sysName,
                                                 QStringLiteral("org.kde.KWin.InputDevice"),
                                                 this,
                                                 QDBusConnection::ExportAllProperties);
}

Device::~Device()
{
    withdraw();
    libinput_device_set_user_data(m_device, nullptr);
    libinput_device_unref(m_device);
}

void Device::withdraw()
{
    const QString path = QStringLiteral("/org/kde/KWin/InputDevice/") + m_sysName;
    if (QDBusConnection::sessionBus().objectRegisteredAt(path) == this) {
        QDBusConnection::sessionBus().unregisterObject(path);
    }
}

Device *Device::get(libinput_device *native)
{
    return static_cast<Device *>(libinput_device_get_user_data(native));
}

void Device::write(Setting setting, const auto &value)
{
    if (m_config.isValid() && !m_loading) {
        m_config.writeEntry(Facet::facet_setting_entry(setting).name, value);
        m_config.sync();
    }
}

static QString digits(double value)
{
    return QString::number(value, 'f', 3);
}

double Device::usual(Setting setting) const
{
    const Facet::SettingEntry entry = Facet::facet_setting_entry(setting);
    const double own = m_setup.usual[int(setting)];
    switch (entry.shared) {
    case Facet::SettingForm::Switch:
        return defaultValue(entry.name, own == 1);
    case Facet::SettingForm::Number:
        return defaultValue(entry.name, quint32(own));
    case Facet::SettingForm::Fraction:
        return defaultValue(entry.name, own);
    default:
        return own;
    }
}

void Device::change(Setting setting, double value, bool wanted)
{
    const Facet::DeviceWish wish = Facet::facet_setup_wish(m_setup, setting, value, wanted);
    if (wish.step == Facet::DeviceWish::Step::Nothing) {
        return;
    }
    const Way way = LibInput::way(setting);
    if (wish.step == Facet::DeviceWish::Step::Tell && !(way.tell ? way.tell(m_device, wish.tell) : tellMatrix(m_calibrationMatrix, wish.tell))) {
        return;
    }
    if (!Facet::facet_setup_keep(m_setup, setting, wish.keep)) {
        return;
    }
    const Facet::SettingEntry entry = Facet::facet_setting_entry(setting);
    if (entry.toldFirst) {
        Q_EMIT(this->*way.changed)();
    }
    switch (entry.form) {
    case Facet::SettingForm::Switch:
        write(setting, wish.keep == 1);
        break;
    case Facet::SettingForm::Number:
        write(setting, quint32(wish.keep));
        break;
    case Facet::SettingForm::Signed:
        write(setting, int(wish.keep));
        break;
    case Facet::SettingForm::Digits:
        write(setting, digits(wish.keep));
        break;
    default:
        write(setting, wish.keep);
    }
    if (!entry.toldFirst) {
        Q_EMIT(this->*way.changed)();
    }
}

void Device::loadConfiguration()
{
    if (!m_config.isValid() && !m_defaultConfig.isValid()) {
        return;
    }

    m_loading = true;
    for (int i = 0; i < int(Setting::Count); ++i) {
        load(Setting(i));
    }
    m_loading = false;
}

void Device::load(Setting setting)
{
    const Facet::SettingEntry entry = Facet::facet_setting_entry(setting);
    const auto read = [&](const auto &usual) {
        return m_config.readEntry(entry.name, usual);
    };
    switch (entry.form) {
    case Facet::SettingForm::Switch:
        return change(setting, read(usual(setting) == 1));
    case Facet::SettingForm::Number:
        return change(setting, read(quint32(usual(setting))));
    case Facet::SettingForm::Signed:
        return change(setting, read(int(quint32(usual(setting)))));
    case Facet::SettingForm::Fraction:
        return change(setting, read(usual(setting)));
    case Facet::SettingForm::Digits:
        return change(setting, read(digits(m_setup.now[int(setting)])).toDouble());
    case Facet::SettingForm::Other:
        break;
    }
    switch (setting) {
    case Setting::CalibrationMatrix:
        return setCalibrationMatrix(read(defaultCalibrationMatrix()));
    case Setting::OutputName:
        // Together with the other name of the screen
        return;
    case Setting::OutputUuid: {
        // Only this one gets written, and an empty one is a choice as well. Otherwise the file may still have the name from
        // before, or libinput may know one.
        const QString uuid = read(QString());
        const QString name = m_config.hasKey(entry.name) ? QString() : m_config.readEntry(Facet::facet_setting_entry(Setting::OutputName).name, ownOutputName());
        if (name.isEmpty()) {
            setOutputUuid(uuid);
        }
        if (uuid.isEmpty()) {
            setOutputName(name);
        }
        return;
    }
    case Setting::OutputArea:
        return setOutputArea(read(defaultOutputArea()));
    case Setting::InputArea:
        return setInputArea(read(defaultInputArea()));
    default:
        return setPressureCurve(read(defaultPressureCurve()));
    }
}

void *Device::group() const
{
    return libinput_device_get_device_group(m_device);
}

int Device::tabletPadButtonCount() const
{
    return libinput_device_tablet_pad_get_num_buttons(m_device);
}

int Device::tabletPadDialCount() const
{
    return libinput_device_tablet_pad_get_num_dials(m_device);
}

int Device::tabletPadRingCount() const
{
    return libinput_device_tablet_pad_get_num_rings(m_device);
}

int Device::tabletPadStripCount() const
{
    return libinput_device_tablet_pad_get_num_strips(m_device);
}

QList<InputDeviceTabletPadModeGroup> Device::modeGroups() const
{
    QList<InputDeviceTabletPadModeGroup> result;

    int numGroups = libinput_device_tablet_pad_get_num_mode_groups(m_device);

    for (int groupIndex = 0; groupIndex < numGroups; ++groupIndex) {
        libinput_tablet_pad_mode_group *group = libinput_device_tablet_pad_get_mode_group(m_device, groupIndex);
        const auto own = [group](int count, int (*has)(libinput_tablet_pad_mode_group *, unsigned int)) {
            QList<int> all;
            for (int i = 0; i < count; ++i) {
                if (has(group, i)) {
                    all << i;
                }
            }
            return all;
        };
        result << InputDeviceTabletPadModeGroup{
            .modeCount = int(libinput_tablet_pad_mode_group_get_num_modes(group)),
            .buttons = own(tabletPadButtonCount(), libinput_tablet_pad_mode_group_has_button),
            .rings = own(tabletPadRingCount(), libinput_tablet_pad_mode_group_has_ring),
            .strips = own(tabletPadStripCount(), libinput_tablet_pad_mode_group_has_strip),
            .dials = own(tabletPadDialCount(), libinput_tablet_pad_mode_group_has_dial),
        };
    }
    return result;
}

bool Device::tellMatrix(const QMatrix4x4 &matrix, int orientation)
{
    float turned[6];
    Facet::facet_device_turned(matrix.constData(), orientation, turned);
    return libinput_device_config_calibration_set_matrix(m_device, turned) == LIBINPUT_CONFIG_STATUS_SUCCESS;
}

QString Device::defaultCalibrationMatrix() const
{
    const auto list = defaultValue("CalibrationMatrix", QList<float>{});
    return serializeMatrix(list.size() == 16 ? QMatrix4x4{list.constData()} : m_defaultCalibrationMatrix);
}

void Device::setCalibrationMatrix(const QString &value)
{
    const auto matrix = deserializeMatrix(value);
    if (!supportsCalibrationMatrix() || m_calibrationMatrix == matrix) {
        return;
    }

    if (tellMatrix(matrix, orientation())) {
        QList<float> list(16);
        matrix.copyDataTo(list.data());
        write(Setting::CalibrationMatrix, list);
        m_calibrationMatrix = matrix;
        Q_EMIT calibrationMatrixChanged();
    }
}

QString Device::defaultPressureCurve() const
{
    QEasingCurve curve(QEasingCurve::Type::BezierSpline);
    curve.addCubicBezierSegment(QPointF{0.0f, 0.0f}, QPointF{1.0f, 1.0f}, QPointF{1.0f, 1.0f});
    return serializePressureCurve(curve);
}

void Device::setPressureCurve(const QString &curve)
{
    const auto easingCurve = deserializePressureCurve(curve);
    if (m_pressureCurve != easingCurve) {
        write(Setting::PressureCurve, curve);
        m_pressureCurve = easingCurve;
        Q_EMIT pressureCurveChanged();
    }
}

QString Device::serializePressureCurve(const QEasingCurve &curve)
{
    // We only care about the first two points. toCubicSpline adds the end point as the third, but to us that's always (1,1).
    // A curve that was read from nonsense has none.
    const auto points = curve.toCubicSpline().mid(0, 2);
    QString serializedString;
    for (const QPointF &pair : points) {
        serializedString += QString::number(pair.x());
        serializedString += ',';
        serializedString += QString::number(pair.y());
        serializedString += ';';
    }

    return serializedString;
}

QEasingCurve Device::deserializePressureCurve(const QString &curve)
{
    const QStringList data = curve.split(';');

    QList<QPointF> points;
    for (const QString &pair : data) {
        if (pair.indexOf(',') > -1) {
            points.append({pair.section(',', 0, 0).toDouble(),
                           pair.section(',', 1, 1).toDouble()});
        }
    }

    auto easingCurve = QEasingCurve(QEasingCurve::Type::BezierSpline);

    // We only support 2 points
    if (points.size() >= 2) {
        easingCurve.addCubicBezierSegment(points.at(0), points.at(1), QPointF{1.0f, 1.0f});
    }
    return easingCurve;
}

QString Device::ownOutputName() const
{
    return QString::fromLocal8Bit(libinput_device_get_output_name(m_device));
}

// Takes the first screen that fits, if the desktop is on it, or none.
BackendOutput *Device::takeOutput(auto &&fits)
{
#ifndef KWIN_BUILD_TESTING
    const auto outputs = kwinApp()->outputBackend()->outputs();
    const auto it = std::ranges::find_if(outputs, [&fits](BackendOutput *output) {
        return fits(output) && workspace() && workspace()->findOutput(output) != nullptr;
    });
    setOutput(it == outputs.end() ? nullptr : *it);
#endif
    return m_output;
}

void Device::setOutputName(const QString &name)
{
#ifndef KWIN_BUILD_TESTING
    if (name == m_outputName) {
        return;
    }
    m_outputName = name;
    const BackendOutput *output = takeOutput([&name](BackendOutput *output) {
        return output->name() == name;
    });
    m_outputUuid = output ? output->uuid() : QString();
    write(Setting::OutputUuid, m_outputUuid);
    Q_EMIT outputNameChanged();
#endif
}

void Device::setOutputUuid(const QString &uuid)
{
#ifndef KWIN_BUILD_TESTING
    if (uuid == m_outputUuid) {
        return;
    }
    m_outputUuid = uuid;
    const BackendOutput *output = takeOutput([&uuid](BackendOutput *output) {
        return output->uuid() == uuid;
    });
    m_outputName = output ? output->name() : QString();
    Q_EMIT outputNameChanged();
    write(Setting::OutputUuid, uuid);
#endif
}

void Device::setLeds(LEDs leds)
{
    static_assert(int(LED::NumLock) == LIBINPUT_LED_NUM_LOCK && int(LED::CapsLock) == LIBINPUT_LED_CAPS_LOCK && int(LED::ScrollLock) == LIBINPUT_LED_SCROLL_LOCK);
    static_assert(int(LED::Compose) == LIBINPUT_LED_COMPOSE && int(LED::Kana) == LIBINPUT_LED_KANA);
    if (m_leds != leds) {
        m_leds = leds;
        libinput_device_led_update(m_device, libinput_led(m_leds.toInt()));
    }
}

void Device::setOutputArea(const QRectF &outputArea)
{
    if (m_outputArea != outputArea) {
        m_outputArea = outputArea;
        write(Setting::OutputArea, m_outputArea);
        Q_EMIT outputAreaChanged();
    }
}

void Device::setSupportsPressureRange(const bool supported)
{
    if (m_supportsPressureRange != supported) {
        m_supportsPressureRange = supported;
        Q_EMIT supportsPressureRangeChanged();
    }
}

bool Device::supportsInputArea() const
{
    return libinput_device_config_area_has_rectangle(m_device);
}

void Device::setInputArea(const QRectF &inputArea)
{
    const libinput_config_area_rectangle rect{
        .x1 = inputArea.left(),
        .y1 = inputArea.top(),
        .x2 = inputArea.right(),
        .y2 = inputArea.bottom(),
    };
    if (m_inputArea != inputArea && libinput_device_config_area_set_rectangle(m_device, &rect) == LIBINPUT_CONFIG_STATUS_SUCCESS) {
        m_inputArea = inputArea;
        write(Setting::InputArea, m_inputArea);
        Q_EMIT inputAreaChanged();
    }
}

QString Device::serializeMatrix(const QMatrix4x4 &matrix)
{
    QString result;

    for (int i = 0; i < 4; ++i) {
        for (int j = 0; j < 4; ++j) {
            if (!result.isEmpty()) {
                result.append(QLatin1Char(','));
            }
            result.append(QString::number(matrix(i, j)));
        }
    }

    return result;
}

QMatrix4x4 Device::deserializeMatrix(const QString &matrix)
{
    const auto items = QStringView(matrix).split(QLatin1Char(','));
    if (items.size() != 16) {
        return {};
    }
    float data[16];
    std::ranges::transform(items, data, [](const QStringView &item) {
        return item.toFloat();
    });
    return QMatrix4x4{data};
}

QList<unsigned int> Device::numModes() const
{
    const int numGroups = libinput_device_tablet_pad_get_num_mode_groups(m_device);

    QList<unsigned int> numModes;
    numModes.reserve(numGroups);

    for (int groupIndex = 0; groupIndex < numGroups; ++groupIndex) {
        numModes.push_back(libinput_tablet_pad_mode_group_get_num_modes(libinput_device_tablet_pad_get_mode_group(m_device, groupIndex)));
    }
    return numModes;
}

}
}

#include "moc_device.cpp"
