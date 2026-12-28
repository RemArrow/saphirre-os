/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
    SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "glvertexbuffer.h"
#include "glframebuffer.h"
#include "glplatform.h"
#include "glshader.h"
#include "glshadermanager.h"
#include "glutils.h"
#include "glvertexbuffer_p.h"
#include "facet/vertices.h"
#include "utils/common.h"

#include <QVector4D>
#include <bitset>

namespace KWin
{

IndexBuffer::IndexBuffer()
    : m_context(EglContext::currentContext())
{
    // We start with few and grow the buffer as needed.
    glGenBuffers(1, &m_buffer);
    accommodate(512);
}

IndexBuffer::~IndexBuffer()
{
    if (!EglContext::currentContext()) {
        qCWarning(KWIN_OPENGL, "Could not delete index buffer because no context is current");
        return;
    }
    Q_ASSERT(m_context->isCompatibleWith(EglContext::currentContext()));
    if (!m_context->isCompatibleWith(EglContext::currentContext())) {
        qCCritical(KWIN_OPENGL, "Attempted to delete an index buffer in the wrong context!");
        return;
    }
    glDeleteBuffers(1, &m_buffer);
}

void IndexBuffer::accommodate(size_t count)
{
    // Check if we need to grow the buffer.
    if (count <= m_count) {
        return;
    }
    m_count = Facet::facet_squares(m_count, count);
    std::vector<uint16_t> corners(m_count * 6);
    Facet::facet_squares_corners(corners.data(), corners.size());
    bind();
    glBufferData(GL_ELEMENT_ARRAY_BUFFER, corners.size() * sizeof(uint16_t), corners.data(), GL_STATIC_DRAW);
}

void IndexBuffer::bind()
{
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, m_buffer);
}

// ------------------------------------------------------------------

struct VertexAttrib
{
    int size;
    GLenum type;
    int offset;
};

// ------------------------------------------------------------------

static bool isSignaled(size_t fence)
{
    GLint value;
    glGetSynciv(GLsync(fence), GL_SYNC_STATUS, 1, nullptr, &value);
    return value == GL_SIGNALED;
}

static bool waitFor(size_t fence)
{
    qCDebug(KWIN_OPENGL) << "Stalling on VBO fence";
    const GLenum ret = glClientWaitSync(GLsync(fence), GL_SYNC_FLUSH_COMMANDS_BIT, 1000000000);
    if (ret == GL_TIMEOUT_EXPIRED || ret == GL_WAIT_FAILED) {
        qCCritical(KWIN_OPENGL) << "Wait failed";
        return false;
    }
    return true;
}

//*********************************
// GLVertexBufferPrivate
//*********************************
class GLVertexBufferPrivate
{
public:
    GLVertexBufferPrivate(GLVertexBuffer::UsageHint usageHint)
        : usage(usageHint == GLVertexBuffer::Dynamic ? GL_DYNAMIC_DRAW : usageHint == GLVertexBuffer::Static ? GL_STATIC_DRAW : GL_STREAM_DRAW)
    {
        glGenBuffers(1, &buffer);
    }

    ~GLVertexBufferPrivate()
    {
        if (!EglContext::currentContext()) {
            qCWarning(KWIN_OPENGL, "Could not delete vertex buffer because no context is current");
            return;
        }
        Q_ASSERT(m_context->isCompatibleWith(EglContext::currentContext()));
        if (!m_context->isCompatibleWith(EglContext::currentContext())) {
            qCCritical(KWIN_OPENGL, "Attempted to delete a vertex buffer in the wrong context!");
            return;
        }
        Facet::facet_vertices_drop_fences(*room, card);
        if (buffer != 0) {
            glDeleteBuffers(1, &buffer);
        }
    }

    void bindArrays();
    void unbindArrays();
    void renew(ptrdiff_t size);
    void renewPersistent(size_t size);

    static bool prefersCopies()
    {
        return EglContext::currentContext()->glPlatform()->preferBufferSubData();
    }
    static bool canMap()
    {
        return EglContext::currentContext()->hasMapBufferRange() && !prefersCopies();
    }

    EglContext *const m_context = EglContext::currentContext();
    const std::unique_ptr<Facet::VertexRoom, decltype(&Facet::facet_vertices_free)> room{Facet::facet_vertices_new(), Facet::facet_vertices_free};
    const Facet::VertexCard card{
        .context = this,
        .fence = [] { return size_t(glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0)); },
        .hasPassed = isSignaled,
        .wait = waitFor,
        .deleteFence = [](size_t fence) { glDeleteSync(GLsync(fence)); },
        .renew = [](void *context, size_t size) { static_cast<GLVertexBufferPrivate *>(context)->renewPersistent(size); },
    };
    GLuint buffer;
    const GLenum usage;
    int vertexCount = 0;
    QByteArray dataStore;
    bool persistent = false;
    uint8_t *map = nullptr;
    std::array<VertexAttrib, VertexAttributeCount> attrib;
    size_t attribStride = 0;
    std::bitset<32> enabledArrays;
};

void GLVertexBufferPrivate::bindArrays()
{
    glBindBuffer(GL_ARRAY_BUFFER, buffer);

    const intptr_t baseAddress = Facet::facet_vertices_written(*room);
    for (size_t i = 0; i < attrib.size(); i++) {
        if (enabledArrays[i]) {
            glVertexAttribPointer(i, attrib[i].size, attrib[i].type, GL_FALSE, attribStride,
                                  (const GLvoid *)(baseAddress + attrib[i].offset));
            glEnableVertexAttribArray(i);
        }
    }
}

void GLVertexBufferPrivate::unbindArrays()
{
    for (size_t i = 0; i < attrib.size(); i++) {
        if (enabledArrays[i]) {
            glDisableVertexAttribArray(i);
        }
    }
}

void GLVertexBufferPrivate::renewPersistent(size_t size)
{
    if (buffer != 0) {
        // This also unmaps and unbinds the buffer
        glDeleteBuffers(1, &buffer);
    }
    glGenBuffers(1, &buffer);

    const GLbitfield access = GL_MAP_WRITE_BIT | GL_MAP_PERSISTENT_BIT | GL_MAP_COHERENT_BIT;
    glBindBuffer(GL_ARRAY_BUFFER, buffer);
    glBufferStorage(GL_ARRAY_BUFFER, size, nullptr, GL_DYNAMIC_STORAGE_BIT | access);
    map = (uint8_t *)glMapBufferRange(GL_ARRAY_BUFFER, 0, size, access);
}

void GLVertexBufferPrivate::renew(ptrdiff_t size)
{
    if (size >= 0) {
        glBufferData(GL_ARRAY_BUFFER, size, nullptr, usage);
    }
}

GLVertexBuffer::GLVertexBuffer(UsageHint hint)
    : d(std::make_unique<GLVertexBufferPrivate>(hint))
{
}

GLVertexBuffer::~GLVertexBuffer() = default;

void GLVertexBuffer::setData(const void *data, size_t size)
{
    GLvoid *ptr = map(size);
    if (!ptr) {
        return;
    }
    memcpy(ptr, data, size);
    unmap();
}

GLvoid *GLVertexBuffer::map(size_t size)
{
    if (d->persistent) {
        const ptrdiff_t offset = Facet::facet_vertices_lasting(*d->room, size, d->card);
        return offset < 0 ? nullptr : d->map + offset;
    }

    glBindBuffer(GL_ARRAY_BUFFER, d->buffer);

    if (d->canMap()) {
        const Facet::VertexPlace place = Facet::facet_vertices_mapped(*d->room, size, d->usage == GL_STATIC_DRAW);
        d->renew(place.renew);
        return glMapBufferRange(GL_ARRAY_BUFFER, place.offset, size, GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_RANGE_BIT | (place.startsOver ? GL_MAP_INVALIDATE_BUFFER_BIT : GL_MAP_UNSYNCHRONIZED_BIT));
    }

    // If we can't map the buffer we allocate local memory to hold the
    // buffer data and return a pointer to it.  The data will be submitted
    // to the actual buffer object when the user calls unmap().
    Facet::facet_vertices_postponed(*d->room, size);
    if (size_t(d->dataStore.size()) < size) {
        d->dataStore.resize(size);
    }

    return (GLvoid *)d->dataStore.data();
}

void GLVertexBuffer::unmap()
{
    if (d->persistent) {
        Facet::facet_vertices_unmapped(*d->room);
        return;
    }
    if (d->canMap()) {
        glUnmapBuffer(GL_ARRAY_BUFFER);
        Facet::facet_vertices_unmapped(*d->room);
        return;
    }

    // Upload the data from local memory to the buffer object
    if (d->prefersCopies()) {
        const Facet::VertexPlace place = Facet::facet_vertices_copied(*d->room, d->usage == GL_STATIC_DRAW);
        d->renew(place.renew);
        glBufferSubData(GL_ARRAY_BUFFER, place.offset, place.size, d->dataStore.constData());
    } else {
        glBufferData(GL_ARRAY_BUFFER, Facet::facet_vertices_replaced(*d->room), d->dataStore.data(), d->usage);
    }

    // Free the local memory buffer if it's unlikely to be used again
    if (d->usage == GL_STATIC_DRAW) {
        d->dataStore = QByteArray();
    }
}

void GLVertexBuffer::setVertexCount(int count)
{
    d->vertexCount = count;
}

void GLVertexBuffer::setAttribLayout(std::span<const GLVertexAttrib> attribs, size_t stride)
{
    d->enabledArrays.reset();
    for (const auto &attrib : attribs) {
        Q_ASSERT(attrib.attributeIndex < d->attrib.size());
        d->attrib[attrib.attributeIndex].size = attrib.componentCount;
        d->attrib[attrib.attributeIndex].type = attrib.type;
        d->attrib[attrib.attributeIndex].offset = attrib.relativeOffset;
        d->enabledArrays[attrib.attributeIndex] = true;
    }
    d->attribStride = stride;
}

void GLVertexBuffer::render(GLenum primitiveMode)
{
    render(Region::infinite(), primitiveMode, false);
}

void GLVertexBuffer::render(const Region &region, GLenum primitiveMode, bool hardwareClipping)
{
    d->bindArrays();
    draw(region, primitiveMode, 0, d->vertexCount, hardwareClipping);
    d->unbindArrays();
}

void GLVertexBuffer::bindArrays()
{
    d->bindArrays();
}

void GLVertexBuffer::unbindArrays()
{
    d->unbindArrays();
}

void GLVertexBuffer::draw(GLenum primitiveMode, int first, int count)
{
    draw(Region::infinite(), primitiveMode, first, count, false);
}

void GLVertexBuffer::draw(const Region &region, GLenum primitiveMode, int first, int count, bool hardwareClipping)
{
    if (primitiveMode == GL_QUADS) {
        EglContext::currentContext()->indexBuffer()->bind();
        EglContext::currentContext()->indexBuffer()->accommodate(count / 4);
    }
    const auto drawOnce = [&]() {
        if (primitiveMode == GL_QUADS) {
            glDrawElementsBaseVertex(GL_TRIANGLES, count * 6 / 4, GL_UNSIGNED_SHORT, nullptr, first);
        } else {
            glDrawArrays(primitiveMode, first, count);
        }
    };

    if (!hardwareClipping) {
        drawOnce();
        return;
    }
    // Clip using scissoring
    const int height = GLFramebuffer::currentFramebuffer()->size().height();
    for (const Rect &r : region.rects()) {
        glScissor(r.x(), height - (r.y() + r.height()), r.width(), r.height());
        drawOnce();
    }
}

void GLVertexBuffer::reset()
{
    d->vertexCount = 0;
}

void GLVertexBuffer::endOfFrame()
{
    // A buffer that is too small now is made again when the next frame needs it.
    if (d->persistent && Facet::facet_vertices_end_frame(*d->room, d->card)) {
        glDeleteBuffers(1, &d->buffer);
        d->buffer = 0;
        d->map = nullptr;
    }
}

void GLVertexBuffer::beginFrame()
{
    if (d->persistent) {
        Facet::facet_vertices_begin_frame(*d->room, d->card);
    }
}

GLVertexBuffer *GLVertexBuffer::streamingBuffer()
{
    return EglContext::currentContext()->streamingVbo();
}

void GLVertexBuffer::setPersistent()
{
    d->persistent = true;
}

}
