// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Pretend graphics cards for copies.cpp, with formats, memory and command buffers. They say yes or no at random, and
// everything that is asked of them is written down in order.
#pragma once
#include "core/drm_formats.h" // before Qt includes the other OpenGL
#include <QtCore>
#include <QtGui>
#include <algorithm>
#include <memory>
#include <numeric>
#include <optional>
#include <ranges>
#include <span>
#define VULKAN_HPP_NO_EXCEPTIONS
#define VULKAN_HPP_ASSERT_ON_RESULT(x)
#include <vulkan/vulkan.hpp>

#include "compare.h"
#include "core/region.h"
#include "facet/copy.h"
#include "utils/damagejournal.h"
#include "utils/envvar.h"

#undef qCWarning
#define qCWarning(category, text) note(text)

inline bool rarely(int sides) { return roll(sides) == 0; }

inline QStringList notes;
inline bool writing = true;
template<typename... T>
void note(const char *what, const T &...with)
{
    if (writing) {
        QString line;
        QDebug all(&line);
        all.nospace() << what;
        ((all << ' ' << with), ...);
        notes << line;
    }
}
inline int refusals = 0; // how many of eight attempts fail
template<typename... T>
bool works(const char *what, const T &...with)
{
    const bool yes = !writing || roll(8) >= refusals;
    note(what, with..., yes);
    return yes;
}

namespace KWin
{

struct Thing
{
    void connect(auto...) { }
};

struct FileDescriptor
{
    int id = -1;
    FileDescriptor() = default;
    explicit FileDescriptor(int id) : id(id) { }
    FileDescriptor(FileDescriptor &&other) : id(std::exchange(other.id, -1)) { }
    FileDescriptor &operator=(FileDescriptor &&other) { id = std::exchange(other.id, -1); return *this; }
    FileDescriptor duplicate() const { return FileDescriptor(id < 0 ? -1 : id + 1000); }
};
struct SyncReleasePoint
{
    int id = 0;
    void addReleaseFence(const FileDescriptor &fence) { note("a fence for a release point", id, fence.id); }
};

struct DmaBufAttributes
{
    uint32_t format;
    uint64_t modifier;
};
struct HostMemoryAttributes { };
struct GraphicsBuffer
{
    int id = 0;
    QSize dimensions;
    uint32_t rowBytes = 0;
    DmaBufAttributes attributes{};
    bool plain = true, shared = false;
    HostMemoryAttributes host;
    QSize size() const { return dimensions; }
    uint32_t pitch() const { return rowBytes; }
    uint32_t format() const { return attributes.format; }
    uint64_t modifier() const { return attributes.modifier; }
    const DmaBufAttributes *dmabufAttributes() const { return plain ? &attributes : nullptr; }
    const HostMemoryAttributes *hostDataAttributes() const { return shared ? &host : nullptr; }
};
struct GraphicsBufferAllocator
{
    QString name;
    explicit GraphicsBufferAllocator(const QString &name) : name(name) { }
};
struct HostMemoryGraphicsBufferAllocator : GraphicsBufferAllocator
{
    explicit HostMemoryGraphicsBufferAllocator(size_t alignment) : GraphicsBufferAllocator(QStringLiteral("shared %1").arg(alignment)) { }
};
#include "copies-types.inc" // GraphicsBufferOptions

struct Slot
{
    GraphicsBuffer picture;
    FileDescriptor fence{7};
    std::shared_ptr<SyncReleasePoint> point;
    int old = 0;
    GraphicsBuffer *buffer() { return &picture; }
    const FileDescriptor &releaseFd() const { return fence; }
    std::shared_ptr<SyncReleasePoint> releasePoint() const { return point; }
    int age() const { return old; }
    void *framebuffer() const { return nullptr; }
};
using SwapchainSlot = Slot;
using EglSwapchainSlot = Slot;
// Vulkan's and OpenGL's are alike.
struct Buffers
{
    GraphicsBufferOptions options;
    uint64_t chosen = 0;
    bool shared = false;
    int count = 0;
    static std::unique_ptr<Buffers> make(const char *what, GraphicsBufferAllocator *allocator, const GraphicsBufferOptions &options)
    {
        if (!works(what, allocator->name, options.size, options.format, QList<uint64_t>(options.modifiers), options.software, options.scanout, options.render)) {
            return nullptr;
        }
        const uint64_t modifier = options.modifiers[roll(options.modifiers.size())];
        return std::make_unique<Buffers>(Buffers{options, modifier, allocator->name.startsWith("shared")});
    }
    uint32_t format() const { return options.format; }
    uint64_t modifier() const { return chosen; }
    QSize size() const { return options.size; }
    std::shared_ptr<Slot> acquire()
    {
        if (!works("take a buffer")) {
            return nullptr;
        }
        const int id = 100 + ++count;
        auto slot = std::make_shared<Slot>();
        slot->picture = GraphicsBuffer{id, options.size, uint32_t(options.size.width() * 8 + roll(3) * 64), {options.format, chosen}, true, shared, {}};
        slot->point = std::make_shared<SyncReleasePoint>(SyncReleasePoint{id});
        slot->old = roll(5);
        return slot;
    }
    void release(const auto &slot, const FileDescriptor &fence) { note("give a buffer back", slot->picture.id, fence.id); }
    void resetBufferAge() { note("forget the ages"); }
};
struct Swapchain : Buffers
{
    static std::unique_ptr<Swapchain> create(GraphicsBufferAllocator *allocator, const GraphicsBufferOptions &options)
    {
        auto made = make("buffers for Vulkan", allocator, options);
        return made ? std::make_unique<Swapchain>(*made) : nullptr;
    }
};
struct EglContext
{
    int id;
    inline static EglContext *current = nullptr;
    static EglContext *currentContext() { return current; }
    [[nodiscard]] bool makeCurrent()
    {
        const bool yes = works("use a context", id);
        current = yes ? this : current;
        return yes;
    }
    bool isFailed() const { return false; }
};
struct EglSwapchain : Buffers
{
    std::shared_ptr<EglContext> user;
    static std::shared_ptr<EglSwapchain> create(GraphicsBufferAllocator *allocator, const std::shared_ptr<EglContext> &context, const GraphicsBufferOptions &options)
    {
        auto made = make("buffers for OpenGL", allocator, options);
        return made ? std::make_shared<EglSwapchain>(EglSwapchain{*made, context}) : nullptr;
    }
    const std::shared_ptr<EglContext> &context() const { return user; }
};

inline QList<qint64> numbers(const vk::ImageSubresourceLayers &s) { return {qint64(VkImageAspectFlags(s.aspectMask)), s.mipLevel, s.baseArrayLayer, s.layerCount}; }
inline QList<qint64> numbers(const vk::Offset3D &o) { return {o.x, o.y, o.z}; }
inline QList<qint64> numbers(const vk::Extent3D &e) { return {e.width, e.height, e.depth}; }
inline QList<qint64> numbers(const vk::BufferImageCopy &c)
{
    return QList<qint64>{qint64(c.bufferOffset), c.bufferRowLength, c.bufferImageHeight} + numbers(c.imageSubresource) + numbers(c.imageOffset) + numbers(c.imageExtent);
}
inline QList<qint64> numbers(const vk::ImageCopy &c) { return numbers(c.srcSubresource) + numbers(c.srcOffset) + numbers(c.dstSubresource) + numbers(c.dstOffset) + numbers(c.extent); }
inline QList<qint64> numbers(const vk::ImageBlit &c)
{
    return numbers(c.srcSubresource) + numbers(c.srcOffsets[0]) + numbers(c.srcOffsets[1]) + numbers(c.dstSubresource) + numbers(c.dstOffsets[0]) + numbers(c.dstOffsets[1]);
}
template<typename T>
QList<QList<qint64>> numbers(const std::vector<T> &all)
{
    QList<QList<qint64>> result;
    for (const T &one : all) {
        result << numbers(one);
    }
    return result;
}

struct CommandBuffer
{
    vk::Result begin(const vk::CommandBufferBeginInfo &) { return works("begin") ? vk::Result::eSuccess : vk::Result::eErrorDeviceLost; }
    vk::Result end() { return works("end") ? vk::Result::eSuccess : vk::Result::eErrorDeviceLost; }
    void pipelineBarrier2(const vk::DependencyInfo &info)
    {
        for (const auto &barrier : std::span(info.pBufferMemoryBarriers, info.bufferMemoryBarrierCount)) {
            note("bytes change hands", barrier.srcQueueFamilyIndex, barrier.dstQueueFamilyIndex, quint64(VkBuffer(barrier.buffer)), quint64(barrier.size));
        }
        for (const auto &barrier : std::span(info.pImageMemoryBarriers, info.imageMemoryBarrierCount)) {
            note("an image changes hands", barrier.srcQueueFamilyIndex, barrier.dstQueueFamilyIndex, quint64(VkImage(barrier.image)));
        }
    }
    void copyBufferToImage(vk::Buffer from, vk::Image to, vk::ImageLayout, const std::vector<vk::BufferImageCopy> &regions) { note("bytes to image", quint64(VkBuffer(from)), quint64(VkImage(to)), numbers(regions)); }
    void copyImageToBuffer(vk::Image from, vk::ImageLayout, vk::Buffer to, const std::vector<vk::BufferImageCopy> &regions) { note("image to bytes", quint64(VkImage(from)), quint64(VkBuffer(to)), numbers(regions)); }
    void copyImage(vk::Image from, vk::ImageLayout, vk::Image to, vk::ImageLayout, const std::vector<vk::ImageCopy> &regions) { note("image to image", quint64(VkImage(from)), quint64(VkImage(to)), numbers(regions)); }
    void blitImage(vk::Image from, vk::ImageLayout, vk::Image to, vk::ImageLayout, const std::vector<vk::ImageBlit> &regions, vk::Filter) { note("draw image to image", quint64(VkImage(from)), quint64(VkImage(to)), numbers(regions)); }
};
struct VulkanQueue
{
    uint32_t family;
    uint32_t familyIndex() const { return family; }
    CommandBuffer createCommandBuffer() { note("commands for", family); return {}; }
    std::optional<FileDescriptor> submit(CommandBuffer &&, FileDescriptor &&wait, const std::vector<GraphicsBuffer *> &buffers)
    {
        if (!works("submit", family, wait.id, buffers[0]->id, buffers[1]->id)) {
            return std::nullopt;
        }
        return FileDescriptor(500 + family);
    }
};
struct VulkanBuffer
{
    int id;
    vk::Buffer handle() const { return vk::Buffer(reinterpret_cast<VkBuffer>(quintptr(id))); }
    vk::DeviceSize size() const { return id * 10; }
};
struct VulkanTexture
{
    int id;
    vk::Image handle() const { return vk::Image(reinterpret_cast<VkImage>(quintptr(id))); }
};
struct VulkanDevice
{
    FormatModifierMap formats;
    std::optional<VkDeviceSize> alignment;
    VulkanQueue draws{1}, moves{2};
    bool canMove = true;
    void deviceLost() { }
    const FormatModifierMap &transferFormats() const { return formats; }
    std::optional<VkDeviceSize> minImportedHostPointerAlignment() const { return alignment; }
    VulkanQueue *graphicsQueue() { return &draws; }
    VulkanQueue *transferQueue() { return canMove ? &moves : nullptr; }
    std::shared_ptr<VulkanBuffer> importBufferAsBuffer(GraphicsBuffer *buffer, vk::BufferUsageFlags usage)
    {
        return works("use as bytes", buffer->id, VkBufferUsageFlags(usage)) ? std::make_shared<VulkanBuffer>(VulkanBuffer{buffer->id}) : nullptr;
    }
    std::shared_ptr<VulkanTexture> importBuffer(GraphicsBuffer *buffer, VkImageUsageFlags usage)
    {
        return works("use as an image", buffer->id, usage) ? std::make_shared<VulkanTexture>(VulkanTexture{buffer->id}) : nullptr;
    }
};
struct VulkanRenderTimeQuery
{
    static std::unique_ptr<VulkanRenderTimeQuery> begin(VulkanDevice *, const CommandBuffer &, uint32_t family)
    {
        return works("measure", family) ? std::make_unique<VulkanRenderTimeQuery>() : nullptr;
    }
    void end(const CommandBuffer &) { note("measured"); }
};
struct OutputFrame
{
    void addRenderTimeQuery(std::unique_ptr<VulkanRenderTimeQuery> &&) { note("a time for the frame"); }
};
struct EglDisplay
{
    FormatModifierMap all, own;
    const FormatModifierMap &allSupportedDrmFormats() const { return all; }
    const FormatModifierMap &nonExternalOnlySupportedDrmFormats() const { return own; }
};

struct DrmDevice
{
    bool nvidia, intel, amd;
    GraphicsBufferAllocator buffers;
    bool isNvidia() const { return nvidia; }
    bool isAmdgpu() const { return amd; }
    GraphicsBufferAllocator *allocator() { return &buffers; }
};
struct RenderDevice
{
    std::optional<DrmDevice> device;
    std::optional<VulkanDevice> vulkan;
    EglDisplay display;
    std::shared_ptr<EglContext> context;
    GraphicsBufferAllocator buffers{QString()};
    FormatModifierMap importable;
    bool internal = false, reset = false;
    DrmDevice *drmDevice() { return device ? &*device : nullptr; }
    VulkanDevice *vulkanDevice() { return vulkan ? &*vulkan : nullptr; }
    EglDisplay *eglDisplay() { return &display; }
    std::shared_ptr<EglContext> eglContext() { return context; }
    GraphicsBufferAllocator *allocator() { return &buffers; }
    const FormatModifierMap &allImportableFormats() const { return importable; }
    bool isInReset() const { return reset; }
    bool isInternal() const { return internal; }
    bool isNvidia() const { return device && device->nvidia; }
    bool isIntel() const { return device && device->intel; }
};
struct GpuManager
{
    RenderDevice *software = nullptr, *compatible = nullptr;
    static GpuManager *self()
    {
        static GpuManager manager;
        return &manager;
    }
    void renderDeviceRemoved() { }
    RenderDevice *softwareDevice() const { return software; }
    RenderDevice *compatibleRenderDevice(DrmDevice *) const { return compatible; }
};

}
