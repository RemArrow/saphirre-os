/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Input devices, as rust/ffi/src/devices.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/text.h"

#include <QPoint>
#include <QSize>

#include <cstdint>

namespace KWin::Facet
{

// What libinput and udev say about a device.
struct DeviceTraits
{
    uint32_t capabilities; // one bit for each of libinput's
    bool touchpad; // for udev
    int lid; // whether there are such switches, or -1
    int tabletMode;
    uint64_t keys; // one bit for each key up to KEY_M
};

// What it counts as.
struct DeviceKinds
{
    bool keyboard;
    bool alphaNumeric;
    bool pointer;
    bool touchpad;
    bool touch;
    bool tabletTool;
    bool tabletPad;
    bool gestures;
    bool switches;
    bool lid;
    bool tabletMode;
};

// In the order in which a new device gets them.
enum class Setting : uint32_t {
    Enabled,
    OffWithMouse,
    LeftHanded,
    DisableWhileTyping,
    PointerAcceleration,
    AccelerationProfile,
    TapToClick,
    LmrTapButtonMap,
    TapAndDrag,
    TapDragLock,
    MiddleEmulation,
    NaturalScroll,
    ScrollMethod,
    ScrollButton,
    ClickMethod,
    ScrollFactor,
    Orientation,
    CalibrationMatrix,
    OutputName,
    OutputArea,
    MapToWorkspace,
    PressureCurve,
    PressureRangeMin,
    PressureRangeMax,
    InputArea,
    TabletToolRelative,
    Rotation,
    OutputUuid,
    ScrollButtonLock,
    Count,
};

// How the settings file says something.
enum class SettingForm : uint32_t {
    Other, // not as a number
    Switch,
    Number,
    Signed, // a number that can be negative
    Fraction,
    Digits, // a fraction with three digits, as a text
};

struct SettingEntry
{
    const char *name;
    SettingForm form;
    SettingForm shared; // for all devices of a kind, or Other if the file can't say it for them
    bool toldFirst; // others hear of a change before it's written down
};

// How a device is set up. Switches are 0 or 1, choices have libinput's numbers.
struct DeviceSetup
{
    uint32_t can[int(Setting::Count)]; // what the device supports: 0 if nothing, and one bit for each possible choice
    double usual[int(Setting::Count)];
    double now[int(Setting::Count)];
};

struct DeviceWish
{
    enum class Step : uint32_t {
        Nothing,
        Tell, // tell libinput, and keep it if libinput agrees
        Keep,
    } step;
    double tell; // for libinput
    double keep; // for us and for the settings file
};

// A device that is about places on a screen. The texts are empty if nobody chose one.
struct DeviceSurface
{
    Utf16 uuid;
    Utf16 name;
    bool touch;
    QSizeF size; // in millimetres
};

struct DeviceScreen
{
    Utf16 uuid;
    Utf16 name;
    bool internal;
    bool used; // the desktop is on it
    QSizeF size;
};

// A screen, to find places on it.
struct DeviceGround
{
    uint32_t turned; // as in OutputTransform::Kind
    QSize mode; // before it is turned
    QPoint offset;
    double scale;
    RectF area; // on the desktop
};

extern "C" {
DeviceKinds facet_device_kinds(const DeviceTraits &traits);
// Which part of the settings file is for this device, out of those that are there: 0 for keyboards, 1 for touchpads, 2 for
// pointers, or -1.
int facet_device_group(const DeviceKinds &kinds, const bool (&there)[3]);
// Whether a key or button that several devices have really changed. It's down on this many of them now.
bool facet_device_press_counts(bool pressed, uint32_t held);
// A tool for tablets, from libinput's number to that of InputDeviceTabletTool::Type.
uint32_t facet_device_tool(uint32_t number);

SettingEntry facet_setting_entry(Setting setting);
// Makes sense of what libinput says. For what it knows nothing about, everything is 0.
void facet_setup_tidy(DeviceSetup &setup);
// What to do if somebody wants a value, or doesn't want this choice any more.
DeviceWish facet_setup_wish(const DeviceSetup &setup, Setting setting, double value, bool wanted);
// Keeps a value, and says whether it's a new one.
bool facet_setup_keep(DeviceSetup &setup, Setting setting, double value);
// Turns what a device reports along with its screen. From a matrix of Qt's to the six numbers that libinput wants.
void facet_device_turned(const float *matrix, int orientation, float (&to)[6]);

// Which screen a device belongs to, or -1. A tablet may have none: then it's for the one in use.
ptrdiff_t facet_device_screen(const DeviceSurface &device, const DeviceScreen *screens, size_t len);
// Where on the desktop something is that a device reports for a pixel of a screen. Always on the screen.
QPointF facet_device_place(const DeviceGround &ground, QPointF at);
}

}
