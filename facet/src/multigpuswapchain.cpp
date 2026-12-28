/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2026 Xaver Hugl <xaver.hugl@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "multigpuswapchain.h"
#include "core/drmdevice.h"
#include "core/gpumanager.h"
#include "core/graphicsbuffer.h"
#include "core/hostmemoryallocator.h"
#include "core/renderbackend.h"
#include "core/syncobjtimeline.h"
#include "facet/copy.h"
#include "opengl/eglcontext.h"
#include "opengl/egldisplay.h"
#include "opengl/eglnativefence.h"
#include "opengl/eglswapchain.h"
#include "opengl/glrendertimequery.h"
#include "opengl/glshader.h"
#include "opengl/glshadermanager.h"
#include "swapchain.h"
#include "utils/envvar.h"
#include "vulkan/vulkan_buffer.h"
#include "vulkan/vulkan_device.h"
#include "vulkan/vulkan_logging.h"
#include "vulkan/vulkan_render_time_query.h"
#include "vulkan/vulkan_texture.h"

#include <ranges>
#include <span>

namespace KWin
{

class MultiGpuCopy : public QObject
{
    Q_OBJECT

public:
    explicit MultiGpuCopy(RenderDevice *device);
    virtual ~MultiGpuCopy() = default;

    virtual std::optional<MultiGpuSwapchain::Ret> copy(GraphicsBuffer *buffer,
                                                       const Region &damage,
                                                       FileDescriptor &&sync,
                                                       OutputFrame *frame,
                                                       const std::shared_ptr<SyncReleasePoint> &releasePoint) = 0;
    virtual void resetDamageTracking() = 0;
    virtual QSize size() const = 0;
    virtual uint32_t format() const = 0;
    virtual uint64_t modifier() const = 0;

Q_SIGNALS:
    void gpuReset();

public:
    RenderDevice *m_device = nullptr;
    DamageJournal m_journal;
};

class VulkanMultiGpuCopy : public MultiGpuCopy
{
    Q_OBJECT

public:
    explicit VulkanMultiGpuCopy(RenderDevice *device, std::unique_ptr<Swapchain> &&swapchain,
                                const std::shared_ptr<HostMemoryGraphicsBufferAllocator> &hostAllocator);

    std::optional<MultiGpuSwapchain::Ret> copy(GraphicsBuffer *buffer,
                                               const Region &damage,
                                               FileDescriptor &&sync,
                                               OutputFrame *frame,
                                               const std::shared_ptr<SyncReleasePoint> &releasePoint) override;
    void resetDamageTracking() override;
    QSize size() const override;
    uint32_t format() const override;
    uint64_t modifier() const override;

    std::shared_ptr<HostMemoryGraphicsBufferAllocator> m_hostAllocator;
    std::unique_ptr<Swapchain> m_swapchain;
    std::shared_ptr<SwapchainSlot> m_currentSlot;
};

class EglMultiGpuCopy : public MultiGpuCopy
{
    Q_OBJECT

public:
    explicit EglMultiGpuCopy(RenderDevice *device, std::shared_ptr<EglSwapchain> &&swapchain);
    ~EglMultiGpuCopy() override;

    std::optional<MultiGpuSwapchain::Ret> copy(GraphicsBuffer *buffer,
                                               const Region &damage,
                                               FileDescriptor &&sync,
                                               OutputFrame *frame,
                                               const std::shared_ptr<SyncReleasePoint> &releasePoint) override;
    void resetDamageTracking() override;
    QSize size() const override;
    uint32_t format() const override;
    uint64_t modifier() const override;

    std::shared_ptr<EglSwapchain> m_swapchain;
    std::shared_ptr<EglSwapchainSlot> m_currentSlot;
};

// What is best is decided in rust/gpu/src/copy.rs. This tries it.

static const auto s_forceLinear = environmentVariableBoolValue("KWIN_VULKAN_FORCE_LINEAR_DST");
static const auto s_allowVulkanCopy = environmentVariableBoolValue("KWIN_ALLOW_VULKAN_MGPU_COPIES");

static int setting(const std::optional<bool> &wanted)
{
    return wanted ? *wanted : -1;
}

static Facet::CopyCard describe(RenderDevice *device)
{
    const auto alignment = device->vulkanDevice() ? device->vulkanDevice()->minImportedHostPointerAlignment() : std::nullopt;
    return Facet::CopyCard{
        .alignment = alignment.value_or(0),
        .hasAlignment = alignment.has_value(),
        .internal = device->isInternal(),
        .real = device->drmDevice() != nullptr,
        .nvidia = device->isNvidia(),
        .intel = device->isIntel(),
        .amd = device->drmDevice() && device->drmDevice()->isAmdgpu(),
        .vulkan = device->vulkanDevice() != nullptr,
    };
}

// Writes the format and its modifiers, if there is one.
static bool chooseFormat(uint32_t inputFormat, const FormatModifierMap &srcFormats, const FormatModifierMap &dstFormats, bool linear, GraphicsBufferOptions &options)
{
    const auto offers = [](const FormatModifierMap &formats) {
        std::vector<Facet::CopyOffer> all;
        all.reserve(formats.size());
        for (const auto &[format, modifiers] : formats.asKeyValueRange()) {
            all.push_back(Facet::CopyOffer{modifiers.constData(), size_t(modifiers.size()), format});
        }
        return all;
    };
    const auto source = offers(srcFormats), target = offers(dstFormats);
    options.modifiers.resize(source.empty() ? 0 : std::ranges::max(source, {}, &Facet::CopyOffer::count).count);
    options.modifiers.resize(Facet::facet_copy_format(inputFormat, {source.data(), source.size()}, {target.data(), target.size()}, linear, options.format, options.modifiers.data(), options.modifiers.size()));
    return !options.modifiers.isEmpty();
}

struct CopyRet
{
    std::unique_ptr<MultiGpuCopy> copy;
    ModifierList sourceModifiers;
};
static std::optional<CopyRet> createCopy(RenderDevice *device,
                                         RenderDevice *otherDevice,
                                         bool toSystemMemory,
                                         uint32_t sourceFormat,
                                         const ModifierList &sourceModifiers,
                                         GraphicsBufferAllocator *allocator,
                                         const FormatModifierMap &formats,
                                         GraphicsBufferOptions options,
                                         const std::shared_ptr<HostMemoryGraphicsBufferAllocator> &hostAllocator = nullptr)
{
    const auto card = describe(device);
    if (Facet::facet_copy_may_use_vulkan(card, describe(otherDevice), toSystemMemory, hostAllocator != nullptr, setting(s_allowVulkanCopy))) {
        const auto retModifiers = device->vulkanDevice()->transferFormats()[sourceFormat].intersected(sourceModifiers);
        const bool linear = Facet::facet_copy_prefers_linear(card, setting(s_forceLinear));
        if (!retModifiers.empty() && chooseFormat(sourceFormat, device->vulkanDevice()->transferFormats(), formats, linear, options)) {
            options.render = false;
            auto swapchain = Swapchain::create(allocator, options);
            if (swapchain) {
                return CopyRet{
                    .copy = std::make_unique<VulkanMultiGpuCopy>(device, std::move(swapchain), hostAllocator),
                    .sourceModifiers = retModifiers,
                };
            }
        }
    }
    if (hostAllocator) {
        // this can't work with EGL
        return std::nullopt;
    }
    // fall back to EGL if not
    const auto retModifiers = device->eglDisplay()->allSupportedDrmFormats()[sourceFormat].intersected(sourceModifiers);
    if (retModifiers.empty() || !chooseFormat(sourceFormat, device->eglDisplay()->nonExternalOnlySupportedDrmFormats(), formats, false, options)) {
        return std::nullopt;
    }
    // creating the copy context will make it current
    const auto restoreContext = qScopeGuard([ctx = EglContext::currentContext()]() {
        if (ctx) {
            (void)ctx->makeCurrent();
        }
    });
    auto context = device->eglContext();
    if (!context || !context->makeCurrent()) {
        return std::nullopt;
    }
    options.render = true;
    auto swapchain = EglSwapchain::create(allocator, context, options);
    if (!swapchain) {
        return std::nullopt;
    }
    return CopyRet{
        .copy = std::make_unique<EglMultiGpuCopy>(device, std::move(swapchain)),
        .sourceModifiers = retModifiers,
    };
}

// The first copy of the route, in the first memory that works. The host allocator is only set if that is shared memory.
static std::optional<CopyRet> createFirstCopy(const Facet::CopyRoute &route, RenderDevice *source, RenderDevice *destination,
                                              uint32_t format, const ModifierList &modifiers, const FormatModifierMap &importFormats,
                                              const GraphicsBufferOptions &options, std::shared_ptr<HostMemoryGraphicsBufferAllocator> &hostAllocator)
{
    using enum Facet::CopyRoute::Memory;
    for (const auto memory : std::span(route.memories, route.count)) {
        GraphicsBufferAllocator *allocator = nullptr;
        switch (memory) {
        case Shared:
            hostAllocator = std::make_shared<HostMemoryGraphicsBufferAllocator>(route.alignment);
            allocator = hostAllocator.get();
            break;
        case Software:
            allocator = GpuManager::self()->softwareDevice()->allocator();
            break;
        case Source:
            allocator = source->allocator();
            break;
        case Target:
            allocator = destination->allocator();
            break;
        }
        auto copy = createCopy(source, destination, true, format, modifiers, allocator, route.twice ? destination->allImportableFormats() : importFormats, options, hostAllocator);
        if (copy) {
            return copy;
        }
        hostAllocator.reset();
    }
    return std::nullopt;
}

std::unique_ptr<MultiGpuSwapchain> MultiGpuSwapchain::createForSampling(RenderDevice *sourceDevice, RenderDevice *destination, uint32_t format, uint64_t modifier, const QSize &size, const FormatModifierMap &importFormats)
{
    if (sourceDevice->isInReset() || destination->isInReset()) {
        // avoid creating a suboptimal swapchain while in a reset
        return nullptr;
    }

    if (!sourceDevice->allImportableFormats().containsFormat(format, modifier)) {
        // This should never happen
        return nullptr;
    }

    const GraphicsBufferOptions options{
        .size = size,
        .software = false,
        .scanout = false,
    };
    const auto route = Facet::facet_copy_to_drawing(describe(sourceDevice), describe(destination), GpuManager::self()->softwareDevice() != nullptr, modifier);
    std::shared_ptr<HostMemoryGraphicsBufferAllocator> hostAllocator;
    auto firstCopy = createFirstCopy(route, sourceDevice, destination, format, {modifier}, importFormats, options, hostAllocator);
    if (!firstCopy) {
        return nullptr;
    }
    if (!route.twice) {
        return std::make_unique<MultiGpuSwapchain>(std::move(firstCopy->copy), nullptr, format);
    }
    auto secondCopy = createCopy(destination, sourceDevice, false, firstCopy->copy->format(), {firstCopy->copy->modifier()}, destination->allocator(), importFormats, options, hostAllocator);
    if (!secondCopy) {
        return nullptr;
    }
    return std::make_unique<MultiGpuSwapchain>(std::move(firstCopy->copy), std::move(secondCopy->copy), format);
}

std::optional<MultiGpuSwapchain::AllocationInfo> MultiGpuSwapchain::createForScanout(RenderDevice *sourceDevice, DrmDevice *targetDevice,
                                                                                     uint32_t format, const ModifierList &modifiers,
                                                                                     const QSize &size, const FormatModifierMap &importFormats)
{
    RenderDevice *destination = GpuManager::self()->compatibleRenderDevice(targetDevice);
    if (sourceDevice->isInReset() || (destination && destination->isInReset())) {
        // avoid creating a suboptimal swapchain while in a reset
        return std::nullopt;
    }

    if (!destination) {
        // TODO this should fall back to CPU copy
        return std::nullopt;
    }

    if (!sourceDevice->allImportableFormats().contains(format)) {
        // This should never happen
        return std::nullopt;
    }

    GraphicsBufferOptions options{
        .size = size,
        .software = false,
        .scanout = true,
    };

    // The destination buffer must not be migrated, or scanout will fail.
    if (sourceDevice->isInternal() && !destination->allImportableFormats()[format].intersected(modifiers).isEmpty()) {
        // We can use the source buffer directly, since it's already in system memory.
        auto copy = createCopy(destination, sourceDevice, true, format, modifiers, targetDevice->allocator(), importFormats, options);
        if (copy) {
            return AllocationInfo{
                .swapchain = std::make_unique<MultiGpuSwapchain>(std::move(copy->copy), nullptr, format),
                .importModifiers = copy->sourceModifiers,
            };
        }
        // If there's no matching formats, fall back to double copy
    }

    options.scanout = false;
    const auto route = Facet::facet_copy_to_display(describe(sourceDevice), describe(destination), GpuManager::self()->softwareDevice() != nullptr);
    std::shared_ptr<HostMemoryGraphicsBufferAllocator> hostAllocator;
    auto firstCopy = createFirstCopy(route, sourceDevice, destination, format, modifiers, importFormats, options, hostAllocator);
    if (!firstCopy) {
        return std::nullopt;
    }
    options.scanout = true;
    auto secondCopy = createCopy(destination, sourceDevice, false, format, {firstCopy->copy->modifier()}, targetDevice->allocator(), importFormats, options, hostAllocator);
    if (!secondCopy) {
        return std::nullopt;
    }
    return AllocationInfo{
        .swapchain = std::make_unique<MultiGpuSwapchain>(std::move(firstCopy->copy), std::move(secondCopy->copy), format),
        .importModifiers = firstCopy->sourceModifiers,
    };
}

MultiGpuSwapchain::MultiGpuSwapchain(std::unique_ptr<MultiGpuCopy> &&firstCopy, std::unique_ptr<MultiGpuCopy> &&secondCopy, uint32_t sourceFormat)
    : m_firstCopy(std::move(firstCopy))
    , m_secondCopy(std::move(secondCopy))
    , m_format(m_secondCopy ? m_secondCopy->format() : m_firstCopy->format())
    , m_modifier(m_secondCopy ? m_secondCopy->modifier() : m_firstCopy->modifier())
    , m_size(m_firstCopy->size())
    , m_sourceFormat(sourceFormat)
{
    connect(GpuManager::self(), &GpuManager::renderDeviceRemoved, this, &MultiGpuSwapchain::handleDeviceRemoved);
    connect(m_firstCopy.get(), &MultiGpuCopy::gpuReset, this, &MultiGpuSwapchain::handleGpuReset);
    if (m_secondCopy) {
        connect(m_secondCopy.get(), &MultiGpuCopy::gpuReset, this, &MultiGpuSwapchain::handleGpuReset);
    }
}

MultiGpuSwapchain::~MultiGpuSwapchain()
{
}

std::optional<MultiGpuSwapchain::Ret> MultiGpuSwapchain::copyRgbBuffer(GraphicsBuffer *buffer, const Region &damage, FileDescriptor &&sync, OutputFrame *frame,
                                                                       const std::shared_ptr<SyncReleasePoint> &releasePoint)
{
    if (!m_firstCopy) {
        return std::nullopt;
    }
    auto ret = m_firstCopy->copy(buffer, damage, std::move(sync), frame, releasePoint);
    if (m_secondCopy && ret) {
        ret = m_secondCopy->copy(ret->buffer, damage, std::move(ret->sync), frame, std::move(ret->releasePoint));
    }
    return ret;
}

MultiGpuCopy::MultiGpuCopy(RenderDevice *device)
    : m_device(device)
{
}

VulkanMultiGpuCopy::VulkanMultiGpuCopy(RenderDevice *device, std::unique_ptr<Swapchain> &&swapchain,
                                       const std::shared_ptr<HostMemoryGraphicsBufferAllocator> &hostAllocator)
    : MultiGpuCopy(device)
    , m_hostAllocator(hostAllocator)
    , m_swapchain(std::move(swapchain))
{
    connect(m_device->vulkanDevice(), &VulkanDevice::deviceLost, this, &MultiGpuCopy::gpuReset);
}

static std::vector<vk::BufferImageCopy> bufferImageRegion(GraphicsBuffer *buffer, const Region &region)
{
    const auto rects = region.rects();
    std::vector<uint32_t> offsets(rects.size());
    const uint32_t rowLength = Facet::facet_copy_offsets(rects.data(), rects.size(), buffer->pitch(), buffer->format(), offsets.data());
    return std::views::zip_transform([&](const Rect &rect, uint32_t offset) {
        return vk::BufferImageCopy{
            offset,
            // width and height in texels
            rowLength,
            uint32_t(buffer->size().height()),
            // image info
            vk::ImageSubresourceLayers{
                vk::ImageAspectFlagBits::eColor,
                0,
                0,
                1,
            },
            vk::Offset3D{rect.left(), rect.top(), 0},
            vk::Extent3D{uint32_t(rect.width()), uint32_t(rect.height()), 1},
        };
    }, rects, offsets) | std::ranges::to<std::vector>();
}

/**
 * This method implements 4 different copy paths, in order of preference:
 * 1. import the source as VkImage, destination as VkBuffer, copy from image to buffer
 *   - this only works if the destination is linear, and formats match
 *   - this can handle the source buffer pointing to host memory
 * 2. import the source as VkBuffer, destination as VkImage, copy from buffer to image
 *   - this only works if the source is linear, and formats match
 *   - this can handle the destination buffer pointing to host memory
 * 3. import source and destination as VkImage, copy from image to image
 *   - this only works if the formats have the same texel size (for our purposes, bits per pixel)
 * 4. import source and destination as VkImage, blit from image to image
 *   - this works in all cases where the stride is compatible, but is slower than a copy
 *
 * GPUs can have very different stride alignment requirements for operations on images, and
 * importing a dmabuf as an image into a different GPU can be successful but then yield incorrect
 * results. It's also not possible to query the stride requirements and check them manually.
 *
 * With paths 1 and 2, we import the relevant dmabuf from the "other" GPU as a VkBuffer and
 * handle the stride correctly that way.
 * That's why they're always preferred, even if they're not faster than path 3.
 */
std::optional<MultiGpuSwapchain::Ret> VulkanMultiGpuCopy::copy(GraphicsBuffer *buffer,
                                                               const Region &damage,
                                                               FileDescriptor &&sync,
                                                               OutputFrame *frame,
                                                               const std::shared_ptr<SyncReleasePoint> &releasePoint)
{
    if (damage.isEmpty() && m_currentSlot) {
        return MultiGpuSwapchain::Ret{
            .buffer = m_currentSlot->buffer(),
            .sync = m_currentSlot->releaseFd().duplicate(),
            .releasePoint = m_currentSlot->releasePoint(),
        };
    }

    const auto copyVk = m_device->vulkanDevice();

    const Facet::CopyPicture source{buffer->modifier(), buffer->format(), buffer->hostDataAttributes() != nullptr};
    const Facet::CopyPicture target{m_swapchain->modifier(), m_swapchain->format(), false};
    const auto way = Facet::facet_copy_way(source, target, copyVk->transferQueue() != nullptr);
    const auto queue = way.plain ? copyVk->transferQueue() : copyVk->graphicsQueue();

    m_currentSlot = m_swapchain->acquire();
    if (!m_currentSlot) {
        qCWarning(KWIN_VULKAN, "Swapchain acquire failed!");
        m_journal.clear();
        return std::nullopt;
    }

    std::shared_ptr<VulkanBuffer> dstBuffer;
    if (way.targetAsBytes) {
        dstBuffer = copyVk->importBufferAsBuffer(m_currentSlot->buffer(), vk::BufferUsageFlagBits::eTransferDst);
    }
    std::shared_ptr<VulkanTexture> dstTexture;
    if (!dstBuffer) {
        dstTexture = copyVk->importBuffer(m_currentSlot->buffer(), VK_IMAGE_USAGE_TRANSFER_DST_BIT);
    }
    if (!dstBuffer && !dstTexture) {
        qCWarning(KWIN_VULKAN, "Could not import destination buffer for multi GPU copy!");
        m_journal.clear();
        return std::nullopt;
    }

    // NOTE we can't have both source and destination as VkBuffer, since there's
    // no fitting command for copying between two image-like buffers in Vulkan
    std::shared_ptr<VulkanBuffer> srcBuffer;
    if (!dstBuffer && way.sourceAsBytes) {
        srcBuffer = copyVk->importBufferAsBuffer(buffer, vk::BufferUsageFlagBits::eTransferSrc);
    }
    std::shared_ptr<VulkanTexture> srcTexture;
    if (!srcBuffer) {
        srcTexture = copyVk->importBuffer(buffer, VK_IMAGE_USAGE_TRANSFER_SRC_BIT);
    }
    if (!srcBuffer && !srcTexture) {
        qCWarning(KWIN_VULKAN, "Could not import source buffer for multi GPU copy!");
        m_journal.clear();
        return std::nullopt;
    }

    const Rect completeRect{QPoint(), m_swapchain->size()};
    const Region toRender = (m_journal.accumulate(m_currentSlot->age(), completeRect) | damage) & completeRect;
    if (toRender.isEmpty()) {
        return MultiGpuSwapchain::Ret{
            .buffer = m_currentSlot->buffer(),
            .sync = m_currentSlot->releaseFd().duplicate(),
            .releasePoint = m_currentSlot->releasePoint(),
        };
    }
    m_journal.add(damage);

    auto commandBuffer = queue->createCommandBuffer();
    vk::Result result = commandBuffer.begin(vk::CommandBufferBeginInfo{
        vk::CommandBufferUsageFlagBits::eOneTimeSubmit,
    });
    if (result != vk::Result::eSuccess) {
        m_journal.clear();
        return std::nullopt;
    }

    std::unique_ptr<VulkanRenderTimeQuery> query;
    if (frame) {
        query = VulkanRenderTimeQuery::begin(copyVk, commandBuffer, queue->familyIndex());
    }

    std::vector<vk::BufferMemoryBarrier2> bufferBarriers;
    std::vector<vk::ImageMemoryBarrier2> imageBarriers;

    if (srcBuffer) {
        bufferBarriers.push_back(vk::BufferMemoryBarrier2{
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::QueueFamilyExternal,
            queue->familyIndex(),
            srcBuffer->handle(),
            0,
            srcBuffer->size(),
        });
    } else {
        imageBarriers.push_back(vk::ImageMemoryBarrier2{
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::ImageLayout::eGeneral,
            vk::ImageLayout::eGeneral,
            vk::QueueFamilyExternal,
            queue->familyIndex(),
            srcTexture->handle(),
            vk::ImageSubresourceRange{
                vk::ImageAspectFlagBits::eColor,
                0,
                1,
                0,
                1,
            },
        });
    }
    if (dstBuffer) {
        bufferBarriers.push_back(vk::BufferMemoryBarrier2{
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::QueueFamilyExternal,
            queue->familyIndex(),
            dstBuffer->handle(),
            0,
            dstBuffer->size(),
        });
    } else {
        imageBarriers.push_back(vk::ImageMemoryBarrier2{
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::PipelineStageFlagBits2::eAllCommands,
            vk::AccessFlagBits2::eMemoryWrite | vk::AccessFlagBits2::eMemoryRead,
            vk::ImageLayout::eGeneral,
            vk::ImageLayout::eGeneral,
            vk::QueueFamilyExternal,
            queue->familyIndex(),
            dstTexture->handle(),
            vk::ImageSubresourceRange{
                vk::ImageAspectFlagBits::eColor,
                0,
                1,
                0,
                1,
            },
        });
    }
    commandBuffer.pipelineBarrier2(vk::DependencyInfo{
        vk::DependencyFlags{},
        {},
        bufferBarriers,
        imageBarriers,
    });

    if (srcBuffer) {
        Q_ASSERT(dstTexture);
        const auto regions = bufferImageRegion(buffer, toRender);
        commandBuffer.copyBufferToImage(srcBuffer->handle(), dstTexture->handle(), vk::ImageLayout::eGeneral, regions);
    } else if (dstBuffer) {
        Q_ASSERT(srcTexture);
        const auto regions = bufferImageRegion(m_currentSlot->buffer(), toRender);
        commandBuffer.copyImageToBuffer(srcTexture->handle(), vk::ImageLayout::eGeneral, dstBuffer->handle(), regions);
    } else if (way.plain) {
        const std::vector<vk::ImageCopy> regions = toRender.rects() | std::views::transform([](const Rect &rect) {
            return vk::ImageCopy{
                // src
                vk::ImageSubresourceLayers{
                    vk::ImageAspectFlagBits::eColor,
                    0,
                    0,
                    1,
                },
                vk::Offset3D{rect.left(), rect.top(), 0},
                // dst
                vk::ImageSubresourceLayers{
                    vk::ImageAspectFlagBits::eColor,
                    0,
                    0,
                    1,
                },
                vk::Offset3D{rect.left(), rect.top(), 0},
                vk::Extent3D{uint32_t(rect.width()), uint32_t(rect.height()), 1},
            };
        }) | std::ranges::to<std::vector>();
        commandBuffer.copyImage(srcTexture->handle(), vk::ImageLayout::eGeneral,
                                dstTexture->handle(), vk::ImageLayout::eGeneral,
                                regions);
    } else {
        const std::vector<vk::ImageBlit> regions = toRender.rects() | std::views::transform([](const Rect &rect) {
            return vk::ImageBlit{
                // src
                vk::ImageSubresourceLayers{
                    vk::ImageAspectFlagBits::eColor,
                    0,
                    0,
                    1,
                },
                std::array{
                    vk::Offset3D{rect.left(), rect.top(), 0},
                    vk::Offset3D{rect.right(), rect.bottom(), 1},
                },
                // dst
                vk::ImageSubresourceLayers{
                    vk::ImageAspectFlagBits::eColor,
                    0,
                    0,
                    1,
                },
                std::array{
                    vk::Offset3D{rect.left(), rect.top(), 0},
                    vk::Offset3D{rect.right(), rect.bottom(), 1},
                },
            };
        }) | std::ranges::to<std::vector>();
        commandBuffer.blitImage(srcTexture->handle(), vk::ImageLayout::eGeneral,
                                dstTexture->handle(), vk::ImageLayout::eGeneral,
                                regions, vk::Filter::eNearest);
    }

    for (auto &barrier : imageBarriers) {
        barrier.setSrcQueueFamilyIndex(queue->familyIndex());
        barrier.setDstQueueFamilyIndex(vk::QueueFamilyExternal);
    }
    for (auto &barrier : bufferBarriers) {
        barrier.setSrcQueueFamilyIndex(queue->familyIndex());
        barrier.setDstQueueFamilyIndex(vk::QueueFamilyExternal);
    }
    commandBuffer.pipelineBarrier2(vk::DependencyInfo{
        vk::DependencyFlags{},
        {},
        bufferBarriers,
        imageBarriers,
    });

    if (query) {
        query->end(commandBuffer);
        frame->addRenderTimeQuery(std::move(query));
    }

    result = commandBuffer.end();
    if (result != vk::Result::eSuccess) {
        m_journal.clear();
        return std::nullopt;
    }
    auto completionFd = queue->submit(std::move(commandBuffer), std::move(sync), {buffer, m_currentSlot->buffer()});
    if (!completionFd.has_value()) {
        return std::nullopt;
    }
    if (releasePoint) {
        releasePoint->addReleaseFence(*completionFd);
    }
    m_swapchain->release(m_currentSlot.get(), *completionFd);
    return MultiGpuSwapchain::Ret{
        .buffer = m_currentSlot->buffer(),
        .sync = std::move(*completionFd),
        .releasePoint = m_currentSlot->releasePoint(),
    };
}

void VulkanMultiGpuCopy::resetDamageTracking()
{
    m_currentSlot.reset();
    m_swapchain->resetBufferAge();
    m_journal.clear();
}

QSize VulkanMultiGpuCopy::size() const
{
    return m_swapchain->size();
}

uint32_t VulkanMultiGpuCopy::format() const
{
    return m_swapchain->format();
}

uint64_t VulkanMultiGpuCopy::modifier() const
{
    return m_swapchain->modifier();
}

EglMultiGpuCopy::EglMultiGpuCopy(RenderDevice *device, std::shared_ptr<EglSwapchain> &&swapchain)
    : MultiGpuCopy(device)
    , m_swapchain(std::move(swapchain))
{
}

EglMultiGpuCopy::~EglMultiGpuCopy()
{
    auto previousContext = EglContext::currentContext();
    m_currentSlot.reset();
    m_swapchain.reset();
    if (previousContext) {
        (void)previousContext->makeCurrent();
    }
}

std::optional<MultiGpuSwapchain::Ret> EglMultiGpuCopy::copy(GraphicsBuffer *buffer, const Region &damage, FileDescriptor &&sync, OutputFrame *frame,
                                                            const std::shared_ptr<SyncReleasePoint> &releasePoint)
{
    if (damage.isEmpty() && m_currentSlot) {
        return MultiGpuSwapchain::Ret{
            .buffer = m_currentSlot->buffer(),
            .sync = m_currentSlot->releaseFd().duplicate(),
            .releasePoint = m_currentSlot->releasePoint(),
        };
    }

    EglContext *previousContext = EglContext::currentContext();
    const auto restoreContext = qScopeGuard([previousContext]() {
        if (previousContext) {
            // TODO make the calling code responsible for this?
            // If this makeCurrent fails, things might crash :/
            (void)previousContext->makeCurrent();
        }
    });
    if (!m_swapchain || m_swapchain->context()->isFailed() || !m_swapchain->context()->makeCurrent()) {
        Q_EMIT gpuReset();
        return std::nullopt;
    }

    const auto &context = m_swapchain->context();

    EGLNativeFence importFence = EGLNativeFence::importFence(context->displayObject(), std::move(sync));
    importFence.waitSync();

    std::unique_ptr<GLRenderTimeQuery> renderTime;
    if (frame) {
        renderTime = GLRenderTimeQuery::begin(context);
    }
    m_currentSlot = m_swapchain->acquire();
    if (!m_currentSlot) {
        m_journal.clear();
        return std::nullopt;
    }
    auto sourceTex = context->importDmaBufAsTexture(*buffer->dmabufAttributes());
    if (!sourceTex) {
        m_journal.clear();
        return std::nullopt;
    }

    const Rect completeRect{QPoint(), m_swapchain->size()};
    // GLVertexBuffer flips the clip region vertically. In other words, it maps (0, 0) to the
    // top-left corner of the render target. It does so because it's more convenient in the
    // rendering code.
    //
    // However, the input damage region is specified in the final graphics buffer coordinates,
    // with the origin in the top-left corner. In other words, damage = flipVertically(toRender),
    // so we apply a flip-y transform to get a toRender region so when GLVertexBuffer flips it,
    // we get the original input damage region.
    const Region toRender = OutputTransform(OutputTransform::FlipY).map((m_journal.accumulate(m_currentSlot->age(), completeRect) | damage) & completeRect, m_swapchain->size());
    m_journal.add(damage);

    context->pushFramebuffer(m_currentSlot->framebuffer());
    ShaderBinder binder(sourceTex->target() == GL_TEXTURE_EXTERNAL_OES ? ShaderTrait::MapExternalTexture : ShaderTrait::MapTexture);
    QMatrix4x4 proj;
    proj.scale(1, -1);
    proj.ortho(QRectF(QPointF(), buffer->size()));
    binder.shader()->setUniform(GLShader::Mat4Uniform::ModelViewProjectionMatrix, proj);

    glEnable(GL_SCISSOR_TEST);
    sourceTex->render(toRender, buffer->size(), true);
    glDisable(GL_SCISSOR_TEST);

    context->popFramebuffer();
    EGLNativeFence fence(context->displayObject());
    m_swapchain->release(m_currentSlot, fence.fileDescriptor().duplicate());

    // destroy resources before the context switch
    sourceTex.reset();
    if (renderTime) {
        renderTime->end();
        frame->addRenderTimeQuery(std::move(renderTime));
    }
    if (releasePoint) {
        releasePoint->addReleaseFence(fence.fileDescriptor());
    }
    return MultiGpuSwapchain::Ret{
        .buffer = m_currentSlot->buffer(),
        .sync = fence.takeFileDescriptor(),
        .releasePoint = m_currentSlot->releasePoint(),
    };
}

void EglMultiGpuCopy::resetDamageTracking()
{
    m_currentSlot.reset();
    m_swapchain->resetBufferAge();
    m_journal.clear();
}

QSize EglMultiGpuCopy::size() const
{
    return m_swapchain->size();
}

uint32_t EglMultiGpuCopy::format() const
{
    return m_swapchain->format();
}

uint64_t EglMultiGpuCopy::modifier() const
{
    return m_swapchain->modifier();
}

void MultiGpuSwapchain::handleDeviceRemoved(RenderDevice *device)
{
    if (!m_firstCopy) {
        return;
    }
    if (m_firstCopy->m_device == device || (m_secondCopy && m_secondCopy->m_device == device)) {
        m_firstCopy.reset();
        m_secondCopy.reset();
    }
}

void MultiGpuSwapchain::resetDamageTracking()
{
    if (m_firstCopy) {
        m_firstCopy->resetDamageTracking();
    }
    if (m_secondCopy) {
        m_secondCopy->resetDamageTracking();
    }
}

void MultiGpuSwapchain::handleGpuReset()
{
    m_firstCopy.reset();
    m_secondCopy.reset();
    m_needsRecreation = true;
}

uint32_t MultiGpuSwapchain::format() const
{
    return m_format;
}

uint64_t MultiGpuSwapchain::modifier() const
{
    return m_modifier;
}

QSize MultiGpuSwapchain::size() const
{
    return m_size;
}

bool MultiGpuSwapchain::needsRecreation() const
{
    return m_needsRecreation;
}

bool MultiGpuSwapchain::isSuitableFor(GraphicsBuffer *buffer) const
{
    if (!m_firstCopy || needsRecreation()) {
        return false;
    }
    const auto attrs = buffer->dmabufAttributes();
    if (!attrs || attrs->format != m_sourceFormat || buffer->size() != m_size) {
        return false;
    }
    if (qobject_cast<VulkanMultiGpuCopy *>(m_firstCopy.get())) {
        return m_firstCopy->m_device->vulkanDevice()->transferFormats().containsFormat(attrs->format, attrs->modifier);
    } else {
        return m_firstCopy->m_device->eglDisplay()->allSupportedDrmFormats().containsFormat(attrs->format, attrs->modifier);
    }
}

}

#include "moc_multigpuswapchain.cpp"
#include "multigpuswapchain.moc"
