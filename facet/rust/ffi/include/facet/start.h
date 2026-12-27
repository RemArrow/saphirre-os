/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What the compositor draws to and what programs get to see, as rust/ffi/src/start.rs offers it. Both files must say the same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct StartOptions
{
    bool drm;
    bool x11;
    bool wayland;
    bool nothing;
    bool inWayland; // there is a server already
    bool inX11;
};

enum class StartBackend : int {
    Drm,
    X11,
    Wayland,
    Virtual,
};

struct ProtocolClient
{
    bool xwayland;
    bool inputMethod;
    bool sandboxed;
};

extern "C" {
StartBackend facet_start_backend(StartOptions options);
// Whether a program gets to see a part of the Wayland protocol.
bool facet_start_sees(ProtocolClient client, const char *protocol, size_t len);
// Whether this Linux has timelines that work, for linux-drm-syncobj.
bool facet_start_timelines(uint32_t major, uint32_t minor, uint32_t patch);
}

}
