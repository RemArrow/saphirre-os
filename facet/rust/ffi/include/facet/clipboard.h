/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Whose text is pasted, as rust/ffi/src/clipboard.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

// What a program made its source for.
enum class SourcePurpose : uint32_t {
    Pasting,
    Dragging,
    Window, // it drags a whole window along
};

extern "C" {
// Whether what a program copies comes in time, or somebody else has copied something later. The numbers are serials.
bool facet_clipboard_in_time(uint32_t serial, uint32_t last);
// Whether a clipboard manager may put something in. A reserve only fills an empty clipboard whose last owner is gone.
bool facet_clipboard_fills(bool reserve, bool taken, bool owner);
// The version is that of the source.
SourcePurpose facet_clipboard_purpose(uint32_t actions, uint32_t version, bool window);
}

}
