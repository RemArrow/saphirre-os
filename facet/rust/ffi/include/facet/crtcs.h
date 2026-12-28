/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which screen gets which CRTC and which planes, as rust/ffi/src/crtcs.rs offers it. Both files must say the same.
*/
#pragma once

#include "effect/globals.h"

#include <cstddef>
#include <cstdint>

namespace KWin
{
enum class OutputLayerType;
}

namespace KWin::Facet
{

struct Connector
{
    uint32_t crtc; // the kernel's number of the one it's connected to at the moment, or 0
    uint32_t possible; // one bit for each CRTC
    bool known; // we know a screen there
    bool wants; // which should get a picture
};

struct Crtc
{
    uint32_t id; // the kernel's number
    uint32_t index; // which bit it has above
};

struct CrtcRules
{
    bool atomic;
    bool canSave; // there are pictures that need less memory bandwidth
    int64_t patience; // in nanoseconds, for each of two attempts
};

// What a test says when it works. Otherwise it's a number of OutputErrorCode.
constexpr int crtcsWork = -1;
static_assert(int(OutputErrorCode::InvalidApiUsage) == 1 && int(OutputErrorCode::NoPermission) == 4);
static_assert(int(OutputErrorCode::NotEnoughCrtcs) == 5 && int(OutputErrorCode::Timeout) == 9);

struct CrtcDriver
{
    void *context;
    int64_t (*now)();
    // Has one number for each connector: which CRTC it should get, -1 for none, or -2 to leave it as it is.
    int (*test)(void *context, const int *chosen, bool saving);
};

struct CrtcAnswer
{
    int result; // like that of a test
    bool saving; // the last test was about pictures that need less memory bandwidth
};

struct Plane
{
    uint32_t kind; // as DrmPlane::TypeIndex
    uint32_t possible; // one bit for each CRTC
    uint32_t crtc; // the kernel's number of the one that shows it at the moment, or 0
    bool taken; // it is the primary plane of a CRTC already
};

extern "C" {
// In the end, chosen has the last numbers that were tried.
CrtcAnswer facet_crtcs_assign(const Connector *connectors, size_t connectorCount, const Crtc *crtcs, size_t crtcCount, const CrtcRules &rules, const CrtcDriver &driver, int *chosen);
// What a plane is good for. The kind is as DrmPlane::TypeIndex, and only the pointer may be on a plane that the host of a virtual
// machine moves by itself.
OutputLayerType facet_plane_role(uint32_t kind, bool onlyPointer);
// How high it is if the driver doesn't say so.
int facet_plane_usual_height(uint32_t kind);
// The number of the primary plane for a CRTC, or -1.
ptrdiff_t facet_planes_primary(const Plane *planes, size_t len, uint32_t id, uint32_t index);
// Which planes every screen gets in addition to its primary one. A screen is the index of its CRTC, -1 if it has none, or
// -2 if it is off.
void facet_planes_share(const Plane *planes, size_t planeCount, const int *screens, size_t screenCount, void *context, void (*add)(void *context, size_t screen, size_t plane));
}

}
