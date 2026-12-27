/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What both directions make through libei: seats, devices and keymaps.
*/
#pragma once

#include "facet/remote.h"
#include "utils/ramfile.h"

#include <libeis.h>

#include <QFlags>

namespace KWin
{

// What a program may do that the user has allowed this for, with the numbers of the desktop portal.
QFlags<eis_device_capability> allowedCapabilities(uint32_t portal, bool text);
eis_seat *newSeat(eis_client *client, const char *name, QFlags<eis_device_capability> capabilities);

// Whether the program wants this device after a bind event.
bool wantsDevice(eis_event *event, const Facet::RemoteKind &kind);
// Its name begins with the one of the program and the purpose. The regions of the screens only get theirs if screenNames is set.
eis_device *newDevice(eis_seat *seat, const char *purpose, const Facet::RemoteKind &kind, const RamFile &keymap, bool screenNames);

// The current keymap, or nothing if there is none.
RamFile currentKeymap(const char *name);

}
