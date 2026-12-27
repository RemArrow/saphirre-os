/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Switching to the window in a direction, as rust/ffi/src/toward.rs offers it. Both files must say the same.
*/
#pragma once

#include <QPoint>
#include <QSize>

namespace KWin::Facet
{

extern "C" {
// The number of the window to switch to, or -1 if there is none. The windows and from are middles, the topmost window comes
// first, and direction is one of Workspace::Direction.
ptrdiff_t facet_window_toward(const QPoint *windows, size_t len, QPoint from, QSize desk, int direction);
}

}
