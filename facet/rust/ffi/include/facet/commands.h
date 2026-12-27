/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What clicks and the wheel do to a window, as rust/ffi/src/commands.rs offers it. Both files must say the same.
    All the numbers are those of Options: MouseCommand, WindowOperation and MouseWheelCommand.
*/
#pragma once

#include "facet/text.h"

namespace KWin::Facet
{

extern "C" {
// What a name in the settings file means. Something restricted keeps the window where people can reach it again.
int facet_command_named(Utf16 name, bool restricted);
int facet_command_operation(Utf16 name, bool restricted);
int facet_command_wheel(Utf16 name);
// What the wheel does when somebody turns it.
int facet_command_turned(int wheel, bool up);
}

}
