/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "eisseat.h"

#include "config-eis.h"

#include "core/output.h"
#include "input.h"
#include "keyboard_input.h"
#include "workspace.h"
#include "xkb.h"

namespace KWin
{

constexpr std::array allCapabilities{
    EIS_DEVICE_CAP_POINTER,
    EIS_DEVICE_CAP_POINTER_ABSOLUTE,
    EIS_DEVICE_CAP_KEYBOARD,
    EIS_DEVICE_CAP_TOUCH,
    EIS_DEVICE_CAP_SCROLL,
    EIS_DEVICE_CAP_BUTTON,
#if EIS_HAVE_16
    EIS_DEVICE_CAP_TEXT,
#endif
};
// The numbers that rust/remote/src/device.rs has
static_assert(EIS_DEVICE_CAP_POINTER == 1 && EIS_DEVICE_CAP_POINTER_ABSOLUTE == 2 && EIS_DEVICE_CAP_KEYBOARD == 4 && EIS_DEVICE_CAP_TOUCH == 8 && EIS_DEVICE_CAP_SCROLL == 16 && EIS_DEVICE_CAP_BUTTON == 32);
#if EIS_HAVE_16
static_assert(EIS_DEVICE_CAP_TEXT == 64);
#endif

QFlags<eis_device_capability> allowedCapabilities(uint32_t portal, bool text)
{
    return QFlags<eis_device_capability>::fromInt(Facet::facet_remote_allowed(portal, text));
}

eis_seat *newSeat(eis_client *client, const char *name, QFlags<eis_device_capability> capabilities)
{
    auto seat = eis_client_new_seat(client, QByteArray(name).prepend(eis_client_get_name(client)));
    for (auto capability : allCapabilities) {
        if (capabilities & capability) {
            eis_seat_configure_capability(seat, capability);
        }
    }
    eis_seat_add(seat);
    return seat;
}

bool wantsDevice(eis_event *event, const Facet::RemoteKind &kind)
{
    return std::ranges::any_of(allCapabilities, [&](eis_device_capability capability) {
        return (kind.wanted & capability) && eis_event_seat_has_capability(event, capability);
    });
}

eis_device *newDevice(eis_seat *seat, const char *purpose, const Facet::RemoteKind &kind, const RamFile &keymap, bool screenNames)
{
    auto device = eis_seat_new_device(seat);
    QByteArray name = eis_client_get_name(eis_seat_get_client(seat));
    eis_device_configure_name(device, name.append(' ').append(purpose).append(' ').append(kind.name));
    for (uint32_t capability : kind.can) {
        if (capability) {
            eis_device_configure_capability(device, eis_device_capability(capability));
        }
    }
    if (kind.screens) {
        const auto outputs = workspace()->outputs();
        for (const auto output : outputs) {
            auto region = eis_device_new_region(device);
            const Rect geometry = output->geometry();
            eis_region_set_offset(region, geometry.x(), geometry.y());
            eis_region_set_size(region, geometry.width(), geometry.height());
            eis_region_set_physical_scale(region, output->scale());
            if (screenNames) {
                eis_region_set_mapping_id(region, output->name().toUtf8());
            }
            eis_region_add(region);
            eis_region_unref(region);
        }
    }
    if (kind.keymap && keymap.isValid()) {
        auto eisKeymap = eis_device_new_keymap(device, EIS_KEYMAP_TYPE_XKB, keymap.fd(), keymap.size());
        eis_keymap_add(eisKeymap);
        eis_keymap_unref(eisKeymap);
    }
    return device;
}

RamFile currentKeymap(const char *name)
{
    const QByteArray keymap = input()->keyboard()->xkb()->keymapContents();
    return keymap.isEmpty() ? RamFile() : RamFile(name, keymap.data(), keymap.size(), RamFile::Flag::SealWrite);
}

}
