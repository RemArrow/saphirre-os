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
// The serial that counts for it. One that nobody has been given yet is no better than the newest.
uint32_t facet_clipboard_given(uint32_t serial, uint32_t newest);
// Whether a clipboard manager may put something in. A reserve only fills an empty clipboard whose last owner is gone.
bool facet_clipboard_fills(bool reserve, bool taken, bool owner);
// The version is that of the source.
SourcePurpose facet_clipboard_purpose(uint32_t actions, uint32_t version, bool window);
// How many milliseconds one of our own windows waits for the next piece of what is pasted, after so many bytes and
// milliseconds. 0 is to give up.
int facet_paste_patience(int64_t bytes, int64_t spent);
}

}
