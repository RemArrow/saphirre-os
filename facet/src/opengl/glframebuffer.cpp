/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
    SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "glframebuffer.h"
#include "core/rendertarget.h"
#include "core/renderviewport.h"
#include "facet/texture.h"
#include "glplatform.h"
#include "gltexture.h"
#include "glutils.h"
#include "utils/common.h"

namespace KWin
{

GLFramebuffer *GLFramebuffer::currentFramebuffer()
{
    return EglContext::currentContext()->currentFramebuffer();
}

void GLFramebuffer::pushFramebuffer(GLFramebuffer *fbo)
{
    EglContext::currentContext()->pushFramebuffer(fbo);
}

GLFramebuffer *GLFramebuffer::popFramebuffer()
{
    return EglContext::currentContext()->popFramebuffer();
}

GLFramebuffer::GLFramebuffer()
    : m_colorAttachment(nullptr)
    , m_context(EglContext::currentContext())
{
}

static QString formatFramebufferStatus(GLenum status)
{
    const Facet::Text name = Facet::facet_gl_name(status);
    return name.size ? QString::fromLatin1(name.data, name.size) : QStringLiteral("Unknown (0x") + QString::number(status, 16) + QStringLiteral(")");
}

GLFramebuffer::GLFramebuffer(GLTexture *colorAttachment, Attachment attachment)
    : m_size(colorAttachment->size())
    , m_colorAttachment(colorAttachment)
    , m_context(EglContext::currentContext())
{
    GLuint prevFbo = 0;
    if (const GLFramebuffer *current = currentFramebuffer()) {
        prevFbo = current->handle();
    }

    glGenFramebuffers(1, &m_handle);
    glBindFramebuffer(GL_FRAMEBUFFER, m_handle);

    initColorAttachment(colorAttachment);
    if (attachment == Attachment::CombinedDepthStencil) {
        initDepthStencilAttachment();
    }

    const GLenum status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
    glBindFramebuffer(GL_FRAMEBUFFER, prevFbo);

    if (status != GL_FRAMEBUFFER_COMPLETE) {
        // We have an incomplete framebuffer, consider it invalid
        qCCritical(KWIN_OPENGL) << "Invalid framebuffer status: " << formatFramebufferStatus(status);
        glDeleteFramebuffers(1, &m_handle);
        return;
    }

    m_valid = true;
}

GLFramebuffer::GLFramebuffer(GLuint handle, const QSize &size)
    : m_handle(handle)
    , m_size(size)
    , m_valid(true)
    , m_foreign(true)
    , m_colorAttachment(nullptr)
    , m_context(EglContext::currentContext())
{
}

GLFramebuffer::~GLFramebuffer()
{
    if (!EglContext::currentContext()) {
        qCWarning(KWIN_OPENGL, "Could not delete framebuffer because no context is current");
        return;
    }
    Q_ASSERT(m_context->isCompatibleWith(EglContext::currentContext()));
    if (!m_context->isCompatibleWith(EglContext::currentContext())) {
        qCCritical(KWIN_OPENGL, "Attempted to delete a framebuffer in the wrong context!");
        return;
    }
    if (!m_foreign && m_valid) {
        glDeleteFramebuffers(1, &m_handle);
    }
    if (m_depthBuffer) {
        glDeleteRenderbuffers(1, &m_depthBuffer);
    }
    if (m_stencilBuffer && m_stencilBuffer != m_depthBuffer) {
        glDeleteRenderbuffers(1, &m_stencilBuffer);
    }
}

bool GLFramebuffer::bind()
{
    if (!valid()) {
        qCCritical(KWIN_OPENGL) << "Can't enable invalid framebuffer object!";
        return false;
    }

    glBindFramebuffer(GL_FRAMEBUFFER, handle());
    glViewport(0, 0, m_size.width(), m_size.height());

    return true;
}

void GLFramebuffer::initColorAttachment(GLTexture *colorAttachment)
{
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
                           colorAttachment->target(), colorAttachment->texture(), 0);
}

// Returns 0 if the framebuffer doesn't work with it.
static GLuint attachBuffer(GLenum format, const QSize &size, std::initializer_list<GLenum> attachments, GLenum target = GL_FRAMEBUFFER)
{
    GLuint buffer = 0;
    glGenRenderbuffers(1, &buffer);
    glBindRenderbuffer(GL_RENDERBUFFER, buffer);
    glRenderbufferStorage(GL_RENDERBUFFER, format, size.width(), size.height());
    for (const GLenum attachment : attachments) {
        glFramebufferRenderbuffer(target, attachment, GL_RENDERBUFFER, buffer);
    }
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE) {
        return buffer;
    }
    glDeleteRenderbuffers(1, &buffer);
    return 0;
}

void GLFramebuffer::initDepthStencilAttachment()
{
    const auto context = EglContext::currentContext();
    if (context->supportsBlits()) {
        m_depthBuffer = m_stencilBuffer = attachBuffer(GL_DEPTH24_STENCIL8, m_size, {GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT});
        if (m_depthBuffer) {
            return;
        }
    }
    m_depthBuffer = attachBuffer(context->supportsGLES24BitDepthBuffers() ? GL_DEPTH_COMPONENT24 : GL_DEPTH_COMPONENT16, m_size, {GL_DEPTH_ATTACHMENT});
    // KWin has always named the wrong target here, so OpenGL ignores this one.
    m_stencilBuffer = attachBuffer(GL_STENCIL_INDEX8, m_size, {GL_STENCIL_ATTACHMENT}, GL_RENDERBUFFER);
}

// For when OpenGL can't copy
static void drawTexture(GLFramebuffer *target, GLTexture *texture, const RectF &source, const Rect &destination)
{
    GLFramebuffer::pushFramebuffer(target);

    QMatrix4x4 mat;
    mat.ortho(QRectF(QPointF(), target->size()));
    // GLTexture::render renders with origin (0, 0), move it to the correct place
    mat.translate(destination.x(), destination.y());

    ShaderBinder binder(ShaderTrait::MapTexture);
    binder.shader()->setUniform(GLShader::Mat4Uniform::ModelViewProjectionMatrix, mat);

    texture->render(source, Region::infinite(), destination.size(), 1);

    GLFramebuffer::popFramebuffer();
}

void GLFramebuffer::blitFromFramebuffer(const Rect &source, const Rect &destination, GLenum filter, bool flipX, bool flipY)
{
    const GLFramebuffer *top = currentFramebuffer();
    if (!valid() || !top) {
        return;
    }

    if (!EglContext::currentContext()->supportsBlits()) {
        const auto texture = top->colorAttachment();
        if (!texture) {
            // can't do anything
            return;
        }

        drawTexture(this, texture, source, destination);
        return;
    }
    GLFramebuffer::pushFramebuffer(this);

    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, handle());
    glBindFramebuffer(GL_READ_FRAMEBUFFER, top->handle());

    const Rect s = source.isNull() ? Rect(QPoint(0, 0), top->size()) : source;
    const Rect d = destination.isNull() ? Rect(QPoint(0, 0), size()) : destination;

    int from[4], to[4];
    Facet::facet_texture_edges({s.x(), s.y(), s.width(), s.height()}, top->size().height(), flipX, flipY, from);
    Facet::facet_texture_edges({d.x(), d.y(), d.width(), d.height()}, m_size.height(), false, false, to);
    glBlitFramebuffer(from[0], from[1], from[2], from[3], to[0], to[1], to[2], to[3], GL_COLOR_BUFFER_BIT, filter);

    GLFramebuffer::popFramebuffer();
}

bool GLFramebuffer::blitFromRenderTarget(const RenderTarget &sourceRenderTarget, const RenderViewport &sourceViewport, const Rect &source, const Rect &destination)
{
    OutputTransform transform = sourceRenderTarget.texture() ? sourceRenderTarget.texture()->contentTransform() : OutputTransform();

    // TODO: Also blit if rotated 180 degrees, it's equivalent to flipping both x and y axis
    const bool normal = transform == OutputTransform::Normal;
    const bool mirrorX = transform == OutputTransform::FlipX;
    const bool mirrorY = transform == OutputTransform::FlipY;
    if ((normal || mirrorX || mirrorY) && EglContext::currentContext()->supportsBlits()) {
        // either no transformation or flipping only
        blitFromFramebuffer(sourceViewport.mapToRenderTarget(source), destination, GL_LINEAR, mirrorX, mirrorY);
        return true;
    } else {
        const auto texture = sourceRenderTarget.texture();
        if (!texture) {
            // rotations aren't possible without a texture
            return false;
        }

        drawTexture(this, texture, sourceViewport.mapToRenderTargetTexture(source), destination);
        return true;
    }
}

GLTexture *GLFramebuffer::colorAttachment() const
{
    return m_colorAttachment;
}

}
