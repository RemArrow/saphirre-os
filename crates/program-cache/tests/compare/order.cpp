// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Loaded before Qt, it gives all tables with names the same order as those of src/table.rs. What is deleted can't be used
// again: KDE's program does that with some menus, and says another thing each time then. Here, it always crashes.
#include <QHash>
#include <QStringView>
#include <cstring>

void operator delete(void *what, std::size_t size) noexcept
{
    if (what) {
        std::memset(what, 0xa5, size);
    }
}

size_t qHash(QStringView key, size_t) noexcept
{
    quint64 n = 0xcbf29ce484222325;
    for (QChar c : key) {
        n = (n ^ c.unicode()) * 0x100000001b3;
    }
    return n >> 7;
}
