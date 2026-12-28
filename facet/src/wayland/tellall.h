/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#pragma once

struct wl_resource;

namespace KWin
{

/**
 * Tells everybody who has this object something, except those who speak a version from before there was such news.
 */
template<typename Server>
void tellAll(const Server &server, int since, auto &&tell)
{
    const auto resources = server.resourceMap();
    for (const auto resource : resources) {
        if (resource->version() >= since) {
            tell(resource->handle);
        }
    }
}

/**
 * Whether this is news. It's remembered then.
 */
template<typename T>
bool isNews(T &known, const T &value)
{
    if (known == value) {
        return false;
    }
    known = value;
    return true;
}

} // namespace KWin
