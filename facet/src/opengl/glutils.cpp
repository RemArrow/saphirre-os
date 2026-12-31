/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
    SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "opengl/glutils.h"
#include "facet/texture.h"
#include "glplatform.h"
#include "gltexture_p.h"
#include "utils/common.h"

namespace KWin
{

static QString formatGLError(GLenum err)
{
    const Facet::Text name = Facet::facet_gl_name(err);
    return name.size ? QString::fromLatin1(name.data, name.size) : QLatin1StringView("0x") + QString::number(err, 16);
}

bool checkGLError(const char *txt)
{
    GLenum err = glGetError();
    if (err == GL_CONTEXT_LOST) {
        qCWarning(KWIN_OPENGL) << "GL error: context lost";
        return true;
    }
    bool hasError = false;
    while (err != GL_NO_ERROR) {
        qCWarning(KWIN_OPENGL) << "GL error (" << txt << "): " << formatGLError(err);
        hasError = true;
        err = glGetError();
        if (err == GL_CONTEXT_LOST) {
            qCWarning(KWIN_OPENGL) << "GL error: context lost";
            break;
        }
    }
    return hasError;
}

bool readPixels(const QSize &size, GLenum format, void *pixels, GLsizei space)
{
    checkGLError("before reading pixels"); // Those of others don't count.
    EglContext::currentContext()->glReadnPixels(0, 0, size.width(), size.height(), format, GL_UNSIGNED_BYTE, space, pixels);
    return !checkGLError("reading pixels");
}

} // namespace
