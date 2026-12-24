/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Which graphics card and driver this is, as rust/ffi/src/gpu.rs offers it. Both files must say the same.
    The numbers are those of Driver, ChipClass and CompositingType.
*/
#pragma once

#include "utils/version.h"

#include <QByteArrayView>

namespace KWin::Facet
{
struct Text
{
    const char *data;
    size_t size;
    Text(QByteArrayView text)
        : data(text.data())
        , size(text.size())
    {
    }
};
struct VersionParts
{
    uint32_t major;
    uint32_t minor;
    uint32_t patch;
    operator Version() const
    {
        return Version(major, minor, patch);
    }
};
struct Gpu
{
    uint32_t driver;
    uint32_t chipClass;
    VersionParts mesa;
    VersionParts driverVersion;
    uint32_t compositor;
    bool looseBinding;
    bool virtualMachine;
    bool preferBufferSubData;
};
}

extern "C" {
KWin::Facet::VersionParts facet_version_parse(KWin::Facet::Text text);
KWin::Facet::Gpu facet_gpu_detect(KWin::Facet::Text version, KWin::Facet::Text renderer, KWin::Facet::Text vendor);
// These names are always there.
KWin::Facet::Text facet_gpu_driver_name(uint32_t driver);
KWin::Facet::Text facet_gpu_class_name(uint32_t chipClass);
}
