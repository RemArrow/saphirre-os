/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2017 Martin Flöser <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "egl_context_attribute_builder.h"
#include "facet/context.h"
namespace KWin
{

std::vector<int> EglOpenGLESContextAttributeBuilder::build() const
{
    int attribs[11];
    const size_t count = Facet::facet_context_attributes({.robust = m_robust, .resetOnVideoMemoryPurge = m_resetOnVideoMemoryPurge, .realtime = m_realtime, .highPriority = m_highPriority}, m_majorVersion, attribs);
    return std::vector<int>(attribs, attribs + count);
}

}
