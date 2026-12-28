/*
    SPDX-FileCopyrightText: 2026 Xaver Hugl <xaver.hugl@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "hostmemoryallocator.h"
#include "core/graphicsbuffer.h"
#include "facet/buffer.h"

namespace KWin
{

class HostMemoryBuffer : public GraphicsBuffer
{
public:
    explicit HostMemoryBuffer(HostMemoryAttributes &&attributes);

    const HostMemoryAttributes *hostDataAttributes() const override;
    QSize size() const override;
    bool hasAlphaChannel() const override;
    uint32_t format() const override;
    uint64_t modifier() const override;
    uint32_t pitch() const override;

private:
    const HostMemoryAttributes m_attributes;
    const bool m_hasAlphaChannel;
};

HostMemoryBuffer::HostMemoryBuffer(HostMemoryAttributes &&attributes)
    : m_attributes(std::move(attributes))
    , m_hasAlphaChannel(FormatInfo::get(m_attributes.format)->alphaBits > 0)
{
}

const HostMemoryAttributes *HostMemoryBuffer::hostDataAttributes() const
{
    return &m_attributes;
}

QSize HostMemoryBuffer::size() const
{
    return m_attributes.size;
}

bool HostMemoryBuffer::hasAlphaChannel() const
{
    return m_hasAlphaChannel;
}

uint32_t HostMemoryBuffer::format() const
{
    return m_attributes.format;
}

uint64_t HostMemoryBuffer::modifier() const
{
    return DRM_FORMAT_MOD_LINEAR;
}

uint32_t HostMemoryBuffer::pitch() const
{
    return m_attributes.stride;
}

HostMemoryGraphicsBufferAllocator::HostMemoryGraphicsBufferAllocator(size_t alignment)
    : m_alignment(alignment)
{
}

GraphicsBuffer *HostMemoryGraphicsBufferAllocator::allocate(const GraphicsBufferOptions &options)
{
    if (!options.modifiers.contains(DRM_FORMAT_MOD_LINEAR)) {
        return nullptr;
    }
    Facet::BufferLayout layout;
    if (!Facet::facet_buffer_plain(options.format, options.size.width(), options.size.height(), m_alignment, layout)) {
        return nullptr;
    }
    std::unique_ptr<std::byte[]> data(new (std::align_val_t(m_alignment)) std::byte[layout.size]());
    if (!data) {
        return nullptr;
    }
    return new HostMemoryBuffer(HostMemoryAttributes{
        .data = std::move(data),
        .size = options.size,
        .stride = layout.stride,
        .format = options.format,
        .sizeInBytes = layout.size,
    });
}

}
