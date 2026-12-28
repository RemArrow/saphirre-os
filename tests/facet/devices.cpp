// Compares how KWin's original code handles input devices with ours: made-up devices appear with random abilities and random
// settings files, somebody changes every setting, screens come, go and turn, and the devices send every kind of event. Both
// sides have to tell libinput the same in the same order, send the same signals with the same values, show the same
// properties and write the same settings file. There is no real device: libinput is made up below. The files are whole,
// apart from the class that opens devices. See tests/facet/compare.sh.
//
// These things differ on purpose, and compare.sh repairs them in the original too:
// - a pressure curve with fewer than two points made the original read behind the end of a list when somebody asked for it
// - the original asked for the screen of a device before there is a desktop to ask
// - fingers and pens of a screen that is off were at 0, 0. Now such a finger is nowhere, and such a pen is on the screen in use
// - without a chosen screen, a finger could belong to one that is off, or to one outside that is as large as the one inside
// - on mirrored screens, everything was mirrored
// - the settings file made KWin forget the screen that libinput knows, or that was only chosen by its name
// - whenever the screens changed, the orientation from the settings file was gone, and the file said so too
// - the settings file could ask for two ways to scroll, click or speed up at once, but not for no way to scroll
// - libinput was asked to rotate devices that can't be, and an input area counted even if libinput didn't want it
// Not to be seen here: the original asks libinput for the device in udev three times and gives it back once, and a removed
// device leaves D-Bus at once in ours, see device_test.cpp. When libinput can't open the devices after somebody comes back to
// the session, ours tries again every second. The original leaves the session without a keyboard.
#include "devices-world.h"
#include "devices.h"

#include "compare.h"

#include <linux/input-event-codes.h>

// What a made-up device says. Whoever tells it something is refused now and then.
struct libinput_device
{
    void *user = nullptr;
    int number;
    QByteArray name, system, screen;
    uint vendor, product, bus;
    uint capabilities, buttons;
    quint64 keys;
    int lid, tabletMode;
    bool sized, touchpad, isVirtual;
    double width, height;
    int fingers, tap, tapMap, tapMapUsual, drag, lock, lockUsual;
    int dwtCan, dwt, dwtUsual, middleCan, middle, middleUsual, leftCan, left, leftUsual, naturalCan, natural, naturalUsual;
    uint modes, mode, modeUsual, methods, method, methodUsual, scrollButton, scrollButtonUsual, scrollLock, scrollLockUsual;
    uint clicks, click, clickUsual, profiles, profile, profileUsual;
    int speedCan;
    double speed, speedUsual;
    int matrixCan, matrixKnown, matrixUsualKnown;
    float matrix[6], matrixUsual[6];
    int areaCan, rotationCan;
    uint rotation, rotationUsual;
    int groups, padButtons, rings, strips, dials;
    uint stubborn;
    mutable uint told = 0;

    libinput_config_status hears(const char *what, std::initializer_list<double> values) const
    {
        const bool refused = stubborn >> told++ % 32 & 1;
        if (!quiet) {
            deeds.emplace_back(what).numbers[0] = number;
            std::ranges::transform(values, deeds.back().numbers.begin() + 1, ::number);
            deeds.back().numbers[13] = refused;
        }
        return refused ? LIBINPUT_CONFIG_STATUS_INVALID : LIBINPUT_CONFIG_STATUS_SUCCESS;
    }
};
struct libinput_tablet_tool
{
    int kind, abilities;
    bool pressureRange;
};
struct libinput_event
{
    libinput_event_type type;
    libinput_device *device;
    libinput_tablet_tool *tool;
    int group;
    double numbers[10];
    uint counts[4];
    quint64 time;
};
struct libinput_tablet_pad_mode_group
{
};
static libinput_tablet_pad_mode_group padGroups[4];

#define DEVICE(type, name, value) type libinput_device_##name(libinput_device *device) { return (type)(device->value); }
DEVICE(void *, get_user_data, user)
DEVICE(const char *, get_name, name.constData())
DEVICE(const char *, get_sysname, system.constData())
DEVICE(const char *, get_output_name, screen.constData())
DEVICE(unsigned int, get_id_product, product)
DEVICE(unsigned int, get_id_vendor, vendor)
DEVICE(unsigned int, get_id_bustype, bus)
DEVICE(int, config_tap_get_finger_count, fingers)
DEVICE(libinput_config_tap_state, config_tap_get_enabled, tap)
DEVICE(libinput_config_tap_button_map, config_tap_get_button_map, tapMap)
DEVICE(libinput_config_tap_button_map, config_tap_get_default_button_map, tapMapUsual)
DEVICE(libinput_config_drag_state, config_tap_get_drag_enabled, drag)
DEVICE(libinput_config_drag_lock_state, config_tap_get_drag_lock_enabled, lock)
DEVICE(libinput_config_drag_lock_state, config_tap_get_default_drag_lock_enabled, lockUsual)
DEVICE(int, config_dwt_is_available, dwtCan)
DEVICE(libinput_config_dwt_state, config_dwt_get_enabled, dwt)
DEVICE(libinput_config_dwt_state, config_dwt_get_default_enabled, dwtUsual)
DEVICE(int, config_middle_emulation_is_available, middleCan)
DEVICE(libinput_config_middle_emulation_state, config_middle_emulation_get_enabled, middle)
DEVICE(libinput_config_middle_emulation_state, config_middle_emulation_get_default_enabled, middleUsual)
DEVICE(int, config_left_handed_is_available, leftCan)
DEVICE(int, config_left_handed_get, left)
DEVICE(int, config_left_handed_get_default, leftUsual)
DEVICE(int, config_scroll_has_natural_scroll, naturalCan)
DEVICE(int, config_scroll_get_natural_scroll_enabled, natural)
DEVICE(int, config_scroll_get_default_natural_scroll_enabled, naturalUsual)
DEVICE(uint32_t, config_send_events_get_modes, modes)
DEVICE(uint32_t, config_send_events_get_mode, mode)
DEVICE(uint32_t, config_send_events_get_default_mode, modeUsual)
DEVICE(uint32_t, config_scroll_get_methods, methods)
DEVICE(libinput_config_scroll_method, config_scroll_get_method, method)
DEVICE(libinput_config_scroll_method, config_scroll_get_default_method, methodUsual)
DEVICE(uint32_t, config_scroll_get_button, scrollButton)
DEVICE(uint32_t, config_scroll_get_default_button, scrollButtonUsual)
DEVICE(libinput_config_scroll_button_lock_state, config_scroll_get_button_lock, scrollLock)
DEVICE(libinput_config_scroll_button_lock_state, config_scroll_get_default_button_lock, scrollLockUsual)
DEVICE(uint32_t, config_click_get_methods, clicks)
DEVICE(libinput_config_click_method, config_click_get_method, click)
DEVICE(libinput_config_click_method, config_click_get_default_method, clickUsual)
DEVICE(int, config_accel_is_available, speedCan)
DEVICE(double, config_accel_get_speed, speed)
DEVICE(double, config_accel_get_default_speed, speedUsual)
DEVICE(uint32_t, config_accel_get_profiles, profiles)
DEVICE(libinput_config_accel_profile, config_accel_get_profile, profile)
DEVICE(libinput_config_accel_profile, config_accel_get_default_profile, profileUsual)
DEVICE(int, config_calibration_has_matrix, matrixCan)
DEVICE(int, config_area_has_rectangle, areaCan)
DEVICE(int, config_rotation_is_available, rotationCan)
DEVICE(unsigned int, config_rotation_get_angle, rotation)
DEVICE(unsigned int, config_rotation_get_default_angle, rotationUsual)
DEVICE(int, tablet_pad_get_num_mode_groups, groups)
DEVICE(int, tablet_pad_get_num_buttons, padButtons)
DEVICE(int, tablet_pad_get_num_rings, rings)
DEVICE(int, tablet_pad_get_num_strips, strips)
DEVICE(int, tablet_pad_get_num_dials, dials)
void libinput_device_set_user_data(libinput_device *device, void *user) { device->user = user; }
libinput_device *libinput_device_ref(libinput_device *device) { return device; }
libinput_device *libinput_device_unref(libinput_device *device) { return device; }
// The same for both sides, because its name is made of the address
libinput_device_group *libinput_device_get_device_group(libinput_device *device) { return reinterpret_cast<libinput_device_group *>(quint64(0x1000 + device->number)); }
udev_device *libinput_device_get_udev_device(libinput_device *device) { return reinterpret_cast<udev_device *>(device); }
int libinput_device_has_capability(libinput_device *device, libinput_device_capability capability) { return device->capabilities >> capability & 1; }
int libinput_device_keyboard_has_key(libinput_device *device, uint32_t key) { return key < 64 && device->keys >> key & 1; }
int libinput_device_pointer_has_button(libinput_device *device, uint32_t button) { return button >= 0x100 && button < 0x120 && device->buttons >> (button - 0x100) & 1; }
int libinput_device_switch_has_switch(libinput_device *device, libinput_switch which) { return which == LIBINPUT_SWITCH_LID ? device->lid : device->tabletMode; }
int libinput_device_get_size(libinput_device *device, double *width, double *height)
{
    *width = device->width, *height = device->height;
    return device->sized ? 0 : -1;
}
void libinput_device_led_update(libinput_device *device, libinput_led leds) { did("lights", device->number, uint(leds)); }
int libinput_device_config_calibration_get_matrix(libinput_device *device, float matrix[6]) { return std::ranges::copy(device->matrix, matrix), device->matrixKnown; }
int libinput_device_config_calibration_get_default_matrix(libinput_device *device, float matrix[6]) { return std::ranges::copy(device->matrixUsual, matrix), device->matrixUsualKnown; }
#define TELL(name, type) libinput_config_status libinput_device_config_##name(libinput_device *device, type value) { return device->hears(#name, {double(value)}); }
TELL(send_events_set_mode, uint32_t)
TELL(left_handed_set, int)
TELL(dwt_set_enabled, libinput_config_dwt_state)
TELL(accel_set_speed, double)
TELL(accel_set_profile, libinput_config_accel_profile)
TELL(tap_set_enabled, libinput_config_tap_state)
TELL(tap_set_button_map, libinput_config_tap_button_map)
TELL(tap_set_drag_enabled, libinput_config_drag_state)
TELL(tap_set_drag_lock_enabled, libinput_config_drag_lock_state)
TELL(middle_emulation_set_enabled, libinput_config_middle_emulation_state)
TELL(scroll_set_natural_scroll_enabled, int)
TELL(scroll_set_method, libinput_config_scroll_method)
TELL(scroll_set_button, uint32_t)
TELL(scroll_set_button_lock, libinput_config_scroll_button_lock_state)
TELL(click_set_method, libinput_config_click_method)
libinput_config_status libinput_device_config_rotation_set_angle(libinput_device *device, unsigned int angle)
{
    const auto status = device->hears("rotation_set_angle", {double(angle)});
    if (status == LIBINPUT_CONFIG_STATUS_SUCCESS) {
        device->rotation = angle;
    }
    return status;
}
libinput_config_status libinput_device_config_calibration_set_matrix(libinput_device *device, const float matrix[6])
{
    return device->hears("calibration_set_matrix", {matrix[0], matrix[1], matrix[2], matrix[3], matrix[4], matrix[5]});
}
libinput_config_status libinput_device_config_area_set_rectangle(libinput_device *device, const libinput_config_area_rectangle *area)
{
    return device->hears("area_set_rectangle", {area->x1, area->y1, area->x2, area->y2});
}
libinput_tablet_pad_mode_group *libinput_device_tablet_pad_get_mode_group(libinput_device *, unsigned int index) { return &padGroups[index]; }
unsigned int libinput_tablet_pad_mode_group_get_index(libinput_tablet_pad_mode_group *group) { return group - padGroups; }
unsigned int libinput_tablet_pad_mode_group_get_mode(libinput_tablet_pad_mode_group *group) { return (group - padGroups) * 2 % 3; }
unsigned int libinput_tablet_pad_mode_group_get_num_modes(libinput_tablet_pad_mode_group *group) { return group - padGroups + 1; }
#define PAD(what, number) int libinput_tablet_pad_mode_group_has_##what(libinput_tablet_pad_mode_group *group, unsigned int index) { return (index * number + (group - padGroups)) % 3 == 0; }
PAD(button, 1)
PAD(ring, 2)
PAD(strip, 4)
PAD(dial, 5)
int libinput_tablet_pad_mode_group_button_is_toggle(libinput_tablet_pad_mode_group *group, unsigned int button) { return (group - padGroups + button) % 2; }

libinput_tablet_tool *libinput_tablet_tool_ref(libinput_tablet_tool *tool) { return tool; }
libinput_tablet_tool *libinput_tablet_tool_unref(libinput_tablet_tool *tool) { return tool; }
libinput_tablet_tool_type libinput_tablet_tool_get_type(libinput_tablet_tool *tool) { return libinput_tablet_tool_type(tool->kind); }
uint64_t libinput_tablet_tool_get_serial(libinput_tablet_tool *tool) { return tool->kind; }
uint64_t libinput_tablet_tool_get_tool_id(libinput_tablet_tool *tool) { return tool->abilities; }
#define TOOL(what, bit) int libinput_tablet_tool_has_##what(libinput_tablet_tool *tool) { return tool->abilities >> bit & 1; }
TOOL(pressure, 0)
TOOL(distance, 1)
TOOL(rotation, 2)
TOOL(tilt, 3)
TOOL(slider, 4)
TOOL(wheel, 5)
int libinput_tablet_tool_config_pressure_range_is_available(libinput_tablet_tool *tool) { return tool->pressureRange; }
libinput_config_status libinput_tablet_tool_config_pressure_range_set(libinput_tablet_tool *tool, double least, double most)
{
    did("pressure range", tool->kind, least, most);
    return LIBINPUT_CONFIG_STATUS_SUCCESS;
}

libinput_event_type libinput_event_get_type(libinput_event *event) { return event->type; }
libinput_device *libinput_event_get_device(libinput_event *event) { return event->device; }
void libinput_event_destroy(libinput_event *event) { delete event; }
#define KIND(kind) libinput_event_##kind *libinput_event_get_##kind##_event(libinput_event *event) { return reinterpret_cast<libinput_event_##kind *>(event); }
KIND(keyboard) KIND(pointer) KIND(touch) KIND(gesture) KIND(switch) KIND(tablet_tool) KIND(tablet_pad)
#define EVENT(type, kind, name, value) type libinput_event_##kind##_get_##name(libinput_event_##kind *it) { const auto *event = reinterpret_cast<libinput_event *>(it); return (type)(event->value); }
EVENT(uint32_t, keyboard, key, counts[0])
EVENT(libinput_key_state, keyboard, key_state, counts[1] % 2)
EVENT(uint32_t, keyboard, seat_key_count, counts[2] % 3)
EVENT(uint64_t, keyboard, time_usec, time)
EVENT(double, pointer, absolute_x, numbers[0])
EVENT(double, pointer, absolute_y, numbers[1])
EVENT(double, pointer, dx, numbers[0])
EVENT(double, pointer, dy, numbers[1])
EVENT(double, pointer, dx_unaccelerated, numbers[2])
EVENT(double, pointer, dy_unaccelerated, numbers[3])
EVENT(uint32_t, pointer, button, counts[0])
EVENT(libinput_button_state, pointer, button_state, counts[1] % 2)
EVENT(uint32_t, pointer, seat_button_count, counts[2] % 3)
EVENT(uint64_t, pointer, time_usec, time)
double libinput_event_pointer_get_absolute_x_transformed(libinput_event_pointer *event, uint32_t width) { return libinput_event_pointer_get_absolute_x(event) * width; }
double libinput_event_pointer_get_absolute_y_transformed(libinput_event_pointer *event, uint32_t height) { return libinput_event_pointer_get_absolute_y(event) * height; }
double libinput_event_pointer_get_scroll_value(libinput_event_pointer *event, libinput_pointer_axis axis) { return reinterpret_cast<libinput_event *>(event)->numbers[4 + axis]; }
double libinput_event_pointer_get_scroll_value_v120(libinput_event_pointer *event, libinput_pointer_axis axis) { return reinterpret_cast<libinput_event *>(event)->numbers[6 + axis] * 120; }
int libinput_event_pointer_has_axis(libinput_event_pointer *event, libinput_pointer_axis axis) { return reinterpret_cast<libinput_event *>(event)->counts[3] >> axis & 1; }
EVENT(int32_t, touch, seat_slot, counts[0])
EVENT(uint64_t, touch, time_usec, time)
EVENT(double, touch, x, numbers[0])
EVENT(double, touch, y, numbers[1])
double libinput_event_touch_get_x_transformed(libinput_event_touch *event, uint32_t width) { return libinput_event_touch_get_x(event) * width; }
double libinput_event_touch_get_y_transformed(libinput_event_touch *event, uint32_t height) { return libinput_event_touch_get_y(event) * height; }
EVENT(int, gesture, finger_count, counts[0])
EVENT(int, gesture, cancelled, counts[1] % 2)
EVENT(uint64_t, gesture, time_usec, time)
EVENT(double, gesture, dx_unaccelerated, numbers[0])
EVENT(double, gesture, dy_unaccelerated, numbers[1])
EVENT(double, gesture, scale, numbers[2])
EVENT(double, gesture, angle_delta, numbers[3])
EVENT(libinput_switch_state, switch, switch_state, counts[1] % 2)
EVENT(uint64_t, switch, time_usec, time)
EVENT(double, tablet_tool, x, numbers[0])
EVENT(double, tablet_tool, y, numbers[1])
EVENT(double, tablet_tool, dx, numbers[2])
EVENT(double, tablet_tool, dy, numbers[3])
EVENT(double, tablet_tool, pressure, numbers[4])
EVENT(double, tablet_tool, distance, numbers[5])
EVENT(double, tablet_tool, tilt_x, numbers[6])
EVENT(double, tablet_tool, tilt_y, numbers[7])
EVENT(double, tablet_tool, rotation, numbers[8])
EVENT(double, tablet_tool, slider_position, numbers[9])
EVENT(libinput_tablet_tool_tip_state, tablet_tool, tip_state, counts[1] % 2)
EVENT(libinput_tablet_tool_proximity_state, tablet_tool, proximity_state, counts[2] % 2)
EVENT(uint32_t, tablet_tool, button, counts[0])
EVENT(libinput_button_state, tablet_tool, button_state, counts[1] % 2)
EVENT(libinput_tablet_tool *, tablet_tool, tool, tool)
EVENT(uint64_t, tablet_tool, time_usec, time)
double libinput_event_tablet_tool_get_x_transformed(libinput_event_tablet_tool *event, uint32_t width) { return libinput_event_tablet_tool_get_x(event) * width; }
double libinput_event_tablet_tool_get_y_transformed(libinput_event_tablet_tool *event, uint32_t height) { return libinput_event_tablet_tool_get_y(event) * height; }
EVENT(uint32_t, tablet_pad, button_number, counts[0])
EVENT(libinput_button_state, tablet_pad, button_state, counts[1] % 2)
EVENT(unsigned int, tablet_pad, mode, counts[2])
EVENT(unsigned int, tablet_pad, ring_number, counts[0])
EVENT(unsigned int, tablet_pad, strip_number, counts[0])
EVENT(unsigned int, tablet_pad, dial_number, counts[0])
EVENT(double, tablet_pad, ring_position, numbers[0])
EVENT(double, tablet_pad, strip_position, numbers[0])
EVENT(double, tablet_pad, dial_delta_v120, numbers[0])
EVENT(libinput_tablet_pad_ring_axis_source, tablet_pad, ring_source, counts[1] % 3)
EVENT(libinput_tablet_pad_strip_axis_source, tablet_pad, strip_source, counts[1] % 3)
EVENT(uint64_t, tablet_pad, time_usec, time)
libinput_tablet_pad_mode_group *libinput_event_tablet_pad_get_mode_group(libinput_event_tablet_pad *event) { return &padGroups[reinterpret_cast<libinput_event *>(event)->group]; }

extern "C" {
const char *udev_device_get_property_value(udev_device *it, const char *)
{
    return reinterpret_cast<libinput_device *>(it)->touchpad ? "1" : nullptr;
}
const char *udev_device_get_syspath(udev_device *it) { return reinterpret_cast<libinput_device *>(it)->system.constData(); }
const char *udev_device_get_devpath(udev_device *it) { return reinterpret_cast<libinput_device *>(it)->isVirtual ? "/devices/virtual/input" : "/devices/pci"; }
udev_device *udev_device_unref(udev_device *) { return nullptr; }
}

template<typename T> static T pick(std::initializer_list<T> all) { return all.begin()[roll(all.size())]; }
static QString words(std::initializer_list<const char *> all) { return QString::fromLatin1(pick(all)); }

static QString numbers(int count, const char *between)
{
    QStringList all;
    for (int i = 0; i < count; ++i) {
        all << (roll(12) ? QString::number(roll(-1.5, 1.5), 'g', 3) : words({"0", "1", "-1", " 1 ", "", "abc", "1e40", "nan", "1.0e-7"}));
    }
    return all.join(QLatin1String(between));
}
static QString matrix() { return roll(5) ? words({"1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1", "0,1,0,0,-1,0,1,0,0,0,1,0,0,0,0,1"}) : numbers(roll(6) ? 16 : roll(20), ","); }
static QString curve()
{
    QStringList all;
    for (int i = roll(4); i >= 0; --i) {
        all << numbers(roll(8) ? 2 : roll(4), ",");
    }
    return all.join(u';') + (roll(2) ? QStringLiteral(";") : QString());
}
static QString area() { return roll(3) ? words({"0,0,1,1", "0.25,0,0.5,1", "0,0,1,1.0000000000001", "0,0,0,0"}) : numbers(4, ","); }

static QString valueFor(const QString &name)
{
    if (name == u"OutputName" || name == u"OutputUuid") {
        return roll(6) || world.screens.empty() ? words({"", "HDMI", "a"}) : roll(2) ? world.screens[roll(world.screens.size())].name : world.screens[roll(world.screens.size())].uuid;
    } else if (name == u"CalibrationMatrix") {
        return matrix();
    } else if (name.endsWith(u"Area")) {
        return area();
    } else if (name.endsWith(u"Curve")) {
        return curve();
    } else if (name.endsWith(u"Factor") || name.endsWith(u"Min") || name.endsWith(u"Max") || name == u"PointerAcceleration") {
        return roll(8) ? QString::number(roll(-1.2, 1.2), 'f', 4) : words({"", "nan", "1e9", "abc", "0.5", "1", "-0"});
    }
    return words({"true", "false", "0", "1", "2", "4", "8", "3", "-1", "", "abc", "4294967295", "90", "274", "0.5", "on"});
}
static Settings settings(const std::vector<libinput_device> &devices)
{
    static const QStringList names = {
        "Enabled", "DisableEventsOnExternalMouse", "LeftHanded", "DisableWhileTyping", "PointerAcceleration", "PointerAccelerationProfile", "TapToClick", "LmrTapButtonMap",
        "TapAndDrag", "TapDragLock", "MiddleButtonEmulation", "NaturalScroll", "ScrollMethod", "ScrollButton", "ClickMethod", "ScrollFactor", "Orientation", "CalibrationMatrix",
        "OutputName", "OutputArea", "MapToWorkspace", "TabletToolPressureCurve", "TabletToolPressureRangeMin", "TabletToolPressureRangeMax", "InputArea", "TabletToolRelativeMode",
        "Rotation", "OutputUuid", "ScrollButtonLock",
    };
    Settings all;
    std::vector<QStringList> places{{"Libinput", "Defaults"}, {"Libinput", "Defaults", "Keyboard"}, {"Libinput", "Defaults", "Touchpad"}, {"Libinput", "Defaults", "Pointer"}};
    for (const libinput_device &device : devices) {
        places.push_back({"Libinput", QString::number(device.vendor), QString::number(device.product), QString::fromLocal8Bit(device.name)});
    }
    for (const QStringList &place : places) {
        for (int i = roll(3) ? roll(30) : 0; i > 0; --i) {
            const QString name = names[roll(names.size())];
            all.push_back({place, name, valueFor(name)});
        }
    }
    return all;
}

static libinput_device makeDevice(int number)
{
    libinput_device it;
    it.number = number;
    it.name = pick({"Touchpad", "Pen", "K\xc3\xa4se", "Keys"}), it.system = "event" + QByteArray::number(number), it.screen = pick({"", "", "DP-1", "eDP-1"});
    it.vendor = roll(3), it.product = roll(3), it.bus = roll(7);
    it.capabilities = pick({1u, 2u, 2u | 32, 4u, 8u, 16u, 64u, 3u, uint(roll(128))});
    it.buttons = dice();
    it.keys = roll(3) ? ~0ull : ~(1ull << roll(64));
    const bool switches = it.capabilities & 64;
    it.lid = switches ? roll(2) : -1, it.tabletMode = switches ? roll(2) : -1;
    it.sized = roll(4), it.touchpad = roll(2), it.isVirtual = roll(2);
    it.width = pick({309.4, 600., 0., 294.5}), it.height = pick({173.6, 340., 0., 165.4});
    it.fingers = roll(4), it.tap = roll(2), it.tapMap = roll(2), it.tapMapUsual = roll(2), it.drag = roll(2), it.lock = roll(3), it.lockUsual = roll(3);
    for (int *value : {&it.dwtCan, &it.dwt, &it.dwtUsual, &it.middleCan, &it.middle, &it.middleUsual, &it.leftCan, &it.left, &it.leftUsual, &it.naturalCan, &it.natural, &it.naturalUsual, &it.speedCan, &it.matrixCan, &it.matrixKnown, &it.matrixUsualKnown, &it.areaCan, &it.rotationCan}) {
        *value = roll(4) != 0;
    }
    it.modes = roll(4) ? 3 : roll(4), it.mode = roll(4), it.modeUsual = roll(4);
    it.methods = roll(3) ? 7 : roll(16), it.method = pick({0u, 1u, 2u, 4u}), it.methodUsual = pick({0u, 1u, 2u, 4u});
    it.scrollButton = roll(300), it.scrollButtonUsual = roll(300), it.scrollLock = roll(2), it.scrollLockUsual = roll(2);
    it.clicks = roll(4), it.click = roll(3), it.clickUsual = roll(3), it.profiles = roll(8), it.profile = pick({0u, 1u, 2u, 4u}), it.profileUsual = pick({0u, 1u, 2u, 4u});
    it.speed = roll(-1., 1.), it.speedUsual = roll(3) ? 0 : roll(-1., 1.);
    for (float *matrix : {it.matrix, it.matrixUsual}) {
        for (int i = 0; i < 6; ++i) {
            matrix[i] = roll(3) ? i % 4 == 0 : roll(-2., 2.);
        }
    }
    it.rotation = roll(3) ? 0 : roll(360), it.rotationUsual = roll(3) ? 0 : roll(360);
    it.groups = roll(5), it.padButtons = roll(10), it.rings = roll(4), it.strips = roll(4), it.dials = roll(4);
    it.stubborn = roll(2) ? 0 : dice() & dice();
    return it;
}

static void makeScreens()
{
    world.screens.clear();
    for (int i = roll(8) ? 1 + roll(4) : 0; i > 0; --i) {
        const QSize mode = pick({QSize(1920, 1080), QSize(2560, 1440), QSize(1, 1), QSize(1080, 1920)});
        world.screens.push_back({
            .name = words({"eDP-1", "DP-1", "HDMI-A-1", "DP-2", ""}),
            .uuid = words({"a", "b", "c", "d", ""}),
            .internal = roll(3) == 0,
            .used = roll(5) != 0,
            .millimeters = pick({QSize(309, 174), QSize(600, 340), QSize(0, 0), QSize(-1, -1), QSize(295, 165)}),
            .mode = mode,
            .turned = roll(8),
            .offset = roll(3) ? QPoint() : QPoint(roll(200) - 50, roll(200) - 50),
            .scale = pick({1., 1.25, 2., 1.7}),
            .place = QRectF(roll(3000) / 4., roll(3000) / 4., 1 + roll(3000) / 3., 1 + roll(3000) / 3.),
        });
    }
    if (!world.screens.empty()) {
        world.active = roll(world.screens.size());
        world.screens[world.active].used = true;
    }
    world.desktop = QRect(roll(100) - 50, roll(100) - 50, 1 + roll(5000), 1 + roll(3000));
    world.there = true;
}

// Something that happens, the same on both sides.
struct Action
{
    enum { Set, SetUuid, Lights, Events, Screens, Settings_, Suspend, KINDS } kind;
    int device, property;
    QVariant value;
    std::vector<libinput_event> events;
    World world;
    Settings settings;
    int type, arg;
};

static constexpr libinput_event_type EVENTS[] = {
    LIBINPUT_EVENT_DEVICE_REMOVED, LIBINPUT_EVENT_KEYBOARD_KEY, LIBINPUT_EVENT_KEYBOARD_KEY, LIBINPUT_EVENT_POINTER_MOTION, LIBINPUT_EVENT_POINTER_MOTION, LIBINPUT_EVENT_POINTER_MOTION,
    LIBINPUT_EVENT_POINTER_MOTION_ABSOLUTE, LIBINPUT_EVENT_POINTER_BUTTON, LIBINPUT_EVENT_POINTER_BUTTON, LIBINPUT_EVENT_POINTER_SCROLL_WHEEL, LIBINPUT_EVENT_POINTER_SCROLL_FINGER,
    LIBINPUT_EVENT_POINTER_SCROLL_CONTINUOUS, LIBINPUT_EVENT_TOUCH_DOWN, LIBINPUT_EVENT_TOUCH_UP, LIBINPUT_EVENT_TOUCH_MOTION, LIBINPUT_EVENT_TOUCH_CANCEL, LIBINPUT_EVENT_TOUCH_FRAME,
    LIBINPUT_EVENT_TABLET_TOOL_AXIS, LIBINPUT_EVENT_TABLET_TOOL_PROXIMITY, LIBINPUT_EVENT_TABLET_TOOL_TIP, LIBINPUT_EVENT_TABLET_TOOL_BUTTON, LIBINPUT_EVENT_TABLET_PAD_BUTTON,
    LIBINPUT_EVENT_TABLET_PAD_RING, LIBINPUT_EVENT_TABLET_PAD_STRIP, LIBINPUT_EVENT_TABLET_PAD_DIAL, LIBINPUT_EVENT_GESTURE_SWIPE_BEGIN, LIBINPUT_EVENT_GESTURE_SWIPE_UPDATE,
    LIBINPUT_EVENT_GESTURE_SWIPE_END, LIBINPUT_EVENT_GESTURE_PINCH_BEGIN, LIBINPUT_EVENT_GESTURE_PINCH_UPDATE, LIBINPUT_EVENT_GESTURE_PINCH_END, LIBINPUT_EVENT_GESTURE_HOLD_BEGIN,
    LIBINPUT_EVENT_GESTURE_HOLD_END, LIBINPUT_EVENT_SWITCH_TOGGLE,
};
static libinput_tablet_tool tools[] = {{1, 0, false}, {2, 63, true}, {3, 21, false}, {4, 42, true}, {5, 1, false}, {6, 2, true}, {7, 4, false}, {8, 8, false}, {9, 16, true}};

static libinput_event makeEvent(int device)
{
    libinput_event event{.type = EVENTS[roll(std::size(EVENTS))], .device = nullptr, .tool = &tools[roll(std::size(tools))]};
    event.group = device; // replaced by the device, and then by the group
    for (double &value : event.numbers) {
        value = roll(-0.2, 1.2);
    }
    for (uint &count : event.counts) {
        count = roll(40);
    }
    event.time = dice();
    return event;
}

static Action makeAction(const QMetaObject *meta, const std::vector<libinput_device> &devices)
{
    Action action{.kind = decltype(Action::kind)(roll(3) ? (roll(2) ? Action::Set : Action::Events) : roll(Action::KINDS)), .device = roll(devices.size())};
    switch (action.kind) {
    case Action::Set: {
        do {
            action.property = roll(meta->propertyCount());
        } while (!meta->property(action.property).isWritable());
        const QMetaProperty property = meta->property(action.property);
        const QByteArray name = property.name();
        switch (property.typeId()) {
        case QMetaType::Bool:
            action.value = roll(2) == 1;
            break;
        case QMetaType::UInt:
            action.value = uint(roll(2) ? roll(5) : roll(360));
            break;
        case QMetaType::Double:
            action.value = roll(5) ? roll(-1.5, 1.5) : pick({0., 1., -1., -0., double(NAN), 0.5});
            break;
        case QMetaType::QRectF:
            action.value = roll(3) ? QRectF(0, 0, 1, pick({1., 1 + 1e-13, 0.5})) : QRectF(roll(0., 1.), roll(0., 1.), roll(0., 1.), roll(0., 1.));
            break;
        case QMetaType::QString:
            action.value = name == "calibrationMatrix" ? matrix() : name == "outputName" ? valueFor(QStringLiteral("OutputName")) : name == "objectName" ? QString() : curve();
            break;
        default:
            action.value = pick({0, 1, 2, 4, 8, 3, -1});
        }
        break;
    }
    case Action::SetUuid:
        action.value = valueFor(QStringLiteral("OutputUuid"));
        break;
    case Action::Lights:
        action.value = roll(32);
        break;
    case Action::Events:
        for (int i = 1 + roll(5); i > 0; --i) {
            action.events.push_back(makeEvent(roll(devices.size())));
        }
        break;
    case Action::Settings_:
        action.type = roll(5) ? 3 : roll(5), action.arg = roll(5) ? 0 : roll(3);
        action.settings = settings(devices);
        break;
    default:
        break;
    }
    return action;
}

struct Found
{
    std::vector<Deed> deeds;
    std::vector<std::vector<QVariant>> looks;
    std::vector<int> counts; // how many deeds there were after each action
    QString file;
};

static Found run(Side &side, std::vector<libinput_device> devices, const World &start, const Settings &file, const std::vector<Action> &actions)
{
    Found found;
    deeds.clear();
    world = start;
    side.begin(file);
    for (libinput_device &device : devices) {
        side.event(new libinput_event{.type = LIBINPUT_EVENT_DEVICE_ADDED, .device = &device});
        side.process();
    }
    std::vector<bool> gone(devices.size());
    const auto look = [&] {
        for (size_t i = 0; i < devices.size(); ++i) {
            found.looks.push_back(gone[i] ? std::vector<QVariant>() : side.look(i));
        }
        found.counts.push_back(deeds.size());
    };
    look();
    if (!world.there) {
        world.there = true;
        side.screens();
        look();
    }
    for (const Action &action : actions) {
        if (gone[action.device] && action.kind != Action::Events) {
            continue;
        }
        switch (action.kind) {
        case Action::Set:
            side.set(action.device, action.property, action.value);
            break;
        case Action::SetUuid:
            side.setUuid(action.device, action.value.toString());
            break;
        case Action::Lights:
            side.setLeds(action.device, action.value.toUInt());
            break;
        case Action::Events:
            for (libinput_event event : action.events) {
                const int device = event.group;
                if (gone[device] || (event.type == LIBINPUT_EVENT_DEVICE_REMOVED && action.events.size() < 5)) {
                    continue;
                }
                // Without any screen, there is no place for a tablet to point to
                if (world.screens.empty() && event.type >= LIBINPUT_EVENT_TABLET_TOOL_AXIS && event.type <= LIBINPUT_EVENT_TABLET_TOOL_TIP) {
                    continue;
                }
                event.device = &devices[device];
                event.group = devices[device].groups ? event.counts[3] % devices[device].groups : 0;
                if (event.type == LIBINPUT_EVENT_TABLET_PAD_BUTTON && !devices[device].groups) {
                    continue;
                }
                gone[device] = event.type == LIBINPUT_EVENT_DEVICE_REMOVED;
                side.event(new libinput_event(event));
            }
            side.process();
            break;
        case Action::Screens:
            world = action.world;
            side.screens();
            break;
        case Action::Settings_:
            side.globalChange(action.type, action.arg, action.settings);
            break;
        default:
            side.suspend(action.device == 0);
        }
        look();
    }
    found.file = side.file();
    side.end();
    found.deeds = std::move(deeds);
    return found;
}

static bool same(const QVariant &a, const QVariant &b)
{
    if (a.typeId() == QMetaType::Double) {
        return number(a.toDouble()) == number(b.toDouble());
    } else if (a.typeId() == QMetaType::QRectF) {
        const QRectF one = a.toRectF(), two = b.toRectF();
        return number(one.x()) == number(two.x()) && number(one.y()) == number(two.y()) && number(one.width()) == number(two.width()) && number(one.height()) == number(two.height());
    }
    return a == b;
}
static int currentRound = 0;
static void report(const char *what, const QString &before, const QString &after)
{
    if (++differences <= 10) {
        printf("  round %d: %s differs\n    original: %s\n    ours:     %s\n", currentRound, what, qPrintable(before.left(1500)), qPrintable(after.left(1500)));
    }
}
int main(int count, char **arguments)
{
    qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere");
    QCoreApplication application(count, arguments);
    QLoggingCategory::setFilterRules(QStringLiteral("*=false"));
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &) {});
    const int rounds = count > 1 ? atoi(arguments[1]) : 20000;
    const auto before = makeBefore(), after = makeAfter();
    const QMetaObject *meta = after->meta();
    if (meta->propertyCount() != before->meta()->propertyCount()) {
        report("the number of properties", QString::number(before->meta()->propertyCount()), QString::number(meta->propertyCount()));
    }
    size_t all = 0, looked = 0, taken = 0;
    std::map<std::string_view, int> kinds;
    for (int round = 0; round < rounds; ++round) {
        currentRound = round;
        makeScreens();
        world.there = roll(6);
        const World start = world;
        std::vector<libinput_device> devices;
        for (int i = 1 + roll(3); i > 0; --i) {
            devices.push_back(makeDevice(devices.size()));
        }
        const Settings file = settings(devices);
        std::vector<Action> actions;
        for (int i = roll(12); i > 0; --i) {
            actions.push_back(makeAction(meta, devices));
            if (actions.back().kind == Action::Screens) {
                makeScreens();
                actions.back().world = world;
            }
        }
        const Found old = run(*before, devices, start, file, actions), ours = run(*after, devices, start, file, actions);
        all += old.deeds.size(), looked += old.looks.size(), taken += actions.size();
        for (const Deed &deed : old.deeds) {
            ++kinds[deed.what];
        }
        if (old.deeds != ours.deeds) {
            size_t i = 0;
            while (i < old.deeds.size() && i < ours.deeds.size() && old.deeds[i] == ours.deeds[i]) {
                ++i;
            }
            report("what happened", said(old.deeds, i), said(ours.deeds, i));
        } else if (old.counts != ours.counts) {
            report("when it happened", {}, {});
        }
        for (size_t i = 0; i < old.looks.size(); ++i) {
            for (size_t p = 0; p < old.looks[i].size(); ++p) {
                if (!same(old.looks[i][p], ours.looks[i][p])) {
                    QString a, b;
                    QDebug(&a) << old.looks[i][p], QDebug(&b) << ours.looks[i][p];
                    report(int(p) < meta->propertyCount() ? meta->property(p).name() : "another property", a, b);
                }
            }
        }
        if (old.file != ours.file) {
            report("the settings file", old.file, ours.file);
        }
    }
    printf("%d rounds with %zu actions, %zu calls and signals of %zu kinds, %zu looks at a device\n", rounds, taken, all, kinds.size(), looked);
    for (const auto &[side, tries, works] : {std::tuple(before.get(), 0, true), std::tuple(before.get(), 1, false), std::tuple(after.get(), 0, true), std::tuple(after.get(), 2, true)}) {
        side->begin({});
        refusals = tries;
        if (side->comeBack(works ? 10000 : 1500) != works) {
            report("coming back to the session", {}, {});
        }
        side->end();
    }
    refusals = 0;
    printf("%d differ\n", differences);

    quiet = true;
    makeScreens();
    world.screens = {{"eDP-1", "a", true, true, {309, 174}, {1920, 1080}, 1, {}, 1.5, {0, 0, 720, 1280}}};
    world.active = 0;
    std::vector<libinput_device> devices(1, makeDevice(0));
    devices[0].capabilities = 2 | 4 | 32, devices[0].stubborn = 0, devices[0].clicks = 3, devices[0].leftCan = true;
    const Settings file = settings(devices);
    printTimesHeader();
    double times[2][5];
    for (Side *side : {before.get(), after.get()}) {
        double *time = times[side == after.get()];
        *time++ = nanoseconds([&] {
            side->begin(file);
            side->event(new libinput_event{.type = LIBINPUT_EVENT_DEVICE_ADDED, .device = &devices[0]});
            side->process();
            side->end();
        });
        side->begin(file);
        side->event(new libinput_event{.type = LIBINPUT_EVENT_DEVICE_ADDED, .device = &devices[0]});
        side->process();
        const int property = meta->indexOfProperty("leftHanded");
        bool on = false;
        *time++ = nanoseconds([&] {
            side->set(0, property, on = !on);
        });
        for (libinput_event_type type : {LIBINPUT_EVENT_POINTER_MOTION, LIBINPUT_EVENT_TOUCH_MOTION, LIBINPUT_EVENT_POINTER_SCROLL_FINGER}) {
            *time++ = nanoseconds([&] {
                side->event(new libinput_event{.type = type, .device = &devices[0], .numbers = {0.5, 0.5}, .counts = {1, 1, 1, 3}});
                side->process();
            });
        }
        side->end();
    }
    const char *names[] = {"a device appears", "change a setting", "pointer motion", "touch motion", "scrolling"};
    for (int i = 0; i < 5; ++i) {
        printTimes(names[i], times[0][i], times[1][i]);
    }
    return differences != 0;
}
