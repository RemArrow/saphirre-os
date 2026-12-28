/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What clicks and the wheel do to windows, as rust/ffi/src/click.rs offers it. Both files must say the same.
    Commands and operations have the numbers from Options, and buttons, sections and edges those from Qt.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

struct FramePress
{
    uint32_t command;
    bool pulls; // someone may start to pull the window
    bool handled; // the frame has nothing to do with it any more
};

// One thing that a command does with a window.
enum class ClickStep : uint8_t {
    Nothing,
    Raise,
    RaiseLater, // when the button is let go
    Lower,
    RaiseOrLower,
    Focus,
    FocusBelow, // the window under the pointer
    Display, // new windows open on the one with the pointer
    Menu,
    Maximize,
    Minimize,
    KeepAbove,
    KeepBelow,
    PreviousDesktop,
    NextDesktop,
    Opacity,
    Close,
    Move,
    Resize,
};

struct ClickedWindow
{
    bool above;
    bool below;
    bool desktop;
    double opacity;
};

struct ClickPlan
{
    ClickStep steps[4];
    bool on; // to maximize it, or to keep it above or below others
    bool free; // it may be pulled off the screen
    double opacity;
};

// Commands for the left, the middle and the right button.
using Commands = const uint32_t[3];

extern "C" {
// The command for a button, or -1.
int facet_click_chosen(uint32_t button, const Commands &commands);
// The same for a click inside a window. It is behind if it is active and clicks should bring it to the front.
int facet_click_press(uint32_t button, bool active, bool behind, const Commands &commands);
// Whether the commands for clicks anywhere in a window count, because of the held modifiers.
bool facet_click_everywhere(uint32_t held, uint32_t wanted, bool shortcutsOff, bool constrained);
// Whether the program doesn't hear of the click.
bool facet_click_consumes(uint32_t command, bool active, bool focusable, bool movable);
// What a command does, in this order.
ClickPlan facet_click_plan(uint32_t command, ClickedWindow window);
FramePress facet_click_frame(uint32_t button, const Commands &commands);
// The operation for a double click on a frame.
int facet_click_double(uint32_t section, int titleBar, bool borders);
bool facet_click_on_title_bar(uint32_t section, uint32_t edge);
// Adds up small turns of the wheel, and returns the whole steps.
double facet_wheel_steps(double &turned, double delta, int v120);
uint32_t facet_wheel_direction(bool sideways, double delta);
}

}
