/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2021 David Redondo <kde@david-redondo.de>
    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drag.h"

#include "atoms.h"

#include <algorithm>

namespace KWin
{
namespace Xwl
{

Drag::Drag(QObject *parent)
    : QObject(parent)
{
}

void Drag::sendClientMessage(xcb_window_t target, xcb_atom_t type, const std::array<uint32_t, 5> &numbers)
{
    xcb_client_message_event_t event{
        .response_type = XCB_CLIENT_MESSAGE,
        .format = 32,
        .sequence = 0,
        .window = target,
        .type = type,
        .data = {},
    };
    static_assert(sizeof(event) == 32, "Would leak stack data otherwise");
    std::ranges::copy(numbers, event.data.data32);

    xcb_send_event(kwinApp()->x11Connection(),
                   0,
                   target,
                   XCB_EVENT_MASK_NO_EVENT,
                   reinterpret_cast<const char *>(&event));
}

} // namespace Xwl
} // namespace KWin

#include "moc_drag.cpp"
