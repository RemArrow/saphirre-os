/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Numbers and commits of the xdg shell, as rust/ffi/src/xdg.rs offers it. Both files must say the same.
*/
#pragma once

#include <QByteArray>
#include <QSizeF>

#include <cstdint>

namespace KWin::Facet
{

// A list for a program.
struct Numbers
{
    uint32_t count;
    uint32_t numbers[9];

    QByteArray view() const { return QByteArray::fromRawData(reinterpret_cast<const char *>(numbers), sizeof(uint32_t) * count); }
};

enum class XdgStep : uint32_t {
    Apply,
    Reset,
    TooEarly, // there is a picture before anybody said how big it should be
};
enum class XdgConflict : uint32_t {
    None,
    Width,
    Height,
};

// For a number that isn't in the protocol.
constexpr uint32_t Unknown = UINT32_MAX;

extern "C" {
// Qt::Edges for an anchor or a gravity of a positioner.
uint32_t facet_xdg_edges(uint32_t number);
// Gravity::Kind for the edge that somebody resizes a window at.
uint32_t facet_xdg_gravity(uint32_t edge);
// XdgToplevelInterface::States and Capabilities, as a program of this version knows them.
Numbers facet_xdg_states(uint32_t flags, uint32_t version);
Numbers facet_xdg_capabilities(uint32_t flags);
// What a commit does to a window or a popup.
XdgStep facet_xdg_step(bool picture, bool configured, bool hadPicture);
// Which limits contradict each other.
XdgConflict facet_xdg_conflict(const QSizeF &min, const QSizeF &max);
}

}
