/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which windows are in front, and what people get hold of at a window's frame, as rust/ffi/src/front.rs offers it. Both
    files must say the same.
*/
#pragma once

#include "utils/gravity.h"

#include <QPointF>
#include <cstdint>

namespace KWin::Facet
{

// What a window is, as far as its layer depends on it. The first thing that is true decides.
struct LayerWindow
{
    bool outline;
    bool onItsOwn; // It takes care of itself, or belongs to the compositor.
    bool pictureInPicture;
    bool keyboard;
    bool overLock; // The screen is locked, and this may be seen all the same.
    bool desktop;
    bool splash;
    bool panel;
    bool popup;
    bool onScreenDisplay;
    bool notification;
    bool critical;
    bool keepBelow;
    bool activeFullScreen;
    bool keepAbove;
};

enum class FrameKey : int {
    Other,
    Step,
    Finish,
    Cancel,
};

extern "C" {
// As in Layer.
int facet_window_layer(const LayerWindow &window);
// The edges that move with the pointer at a part of the frame (Qt::WindowFrameSection).
Gravity::Kind facet_frame_held(uint32_t section);
// How the pointer looks then, as in CursorShape.
int facet_frame_pointer(Gravity::Kind gravity, bool moving);
// What a key (Qt::Key) does while somebody pulls a window. Steps move at.
FrameKey facet_frame_key(uint32_t key, bool control, bool alt, QPointF &at);
}

}
