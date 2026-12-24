/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "version.h"
#include "facet/gpu.h"

namespace KWin
{

Version::Version(uint32_t major, uint32_t minor, uint32_t patch)
    : m_major(major)
    , m_minor(minor)
    , m_patch(patch)
{
}

bool Version::isValid() const
{
    return m_major > 0 || m_minor > 0 || m_patch > 0;
}

uint32_t Version::majorVersion() const
{
    return m_major;
}

uint32_t Version::minorVersion() const
{
    return m_minor;
}

uint32_t Version::patchVersion() const
{
    return m_patch;
}

Version Version::parseString(QByteArrayView versionString)
{
    return facet_version_parse(versionString);
}

QString Version::toString() const
{
    if (m_patch == 0) {
        return QString::number(m_major) + '.' + QString::number(m_minor);
    } else {
        return QString::number(m_major) + '.' + QString::number(m_minor) + '.' + QString::number(m_patch);
    }
}

QByteArray Version::toByteArray() const
{
    if (m_patch == 0) {
        return QByteArray::number(m_major) + '.' + QByteArray::number(m_minor);
    } else {
        return QByteArray::number(m_major) + '.' + QByteArray::number(m_minor) + '.' + QByteArray::number(m_patch);
    }
}

}
