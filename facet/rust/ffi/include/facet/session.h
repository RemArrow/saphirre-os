/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which window of the last session a new one is, as rust/ffi/src/session.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>

namespace KWin::Facet
{

// What a new window says about itself.
struct SessionNewcomer
{
    bool id;
    bool role;
    bool command;
};

// What a saved window has in common with the new one.
struct SessionSaved
{
    bool id;
    bool role;
    bool roleless; // it had none itself
    bool resource; // name and class
    bool command;
    bool type;
};

extern "C" {
// The number of the saved window, or -1.
ptrdiff_t facet_session_find(SessionNewcomer window, const SessionSaved *saved, size_t len);
}

}
