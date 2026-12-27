/*
    SPDX-FileCopyrightText: 2018 Fredrik Höglund <fredrik@kde.org>
    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2021-2026 Xaver Hugl <xaver.hugl@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    Based on the libweston implementation,
    SPDX-FileCopyrightText: 2014, 2015 Collabora, Ltd.

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "linuxdmabufv1clientbuffer.h"
#include "clientconnection.h"
#include "core/drmdevice.h"
#include "core/gpumanager.h"
#include "core/renderbackend.h"
#include "facet/dmabuf.h"
#include "linuxdmabufv1clientbuffer_p.h"
#include "surface_p.h"
#include "utils/common.h"

#include <cstdint>
#include <errno.h>
#include <fcntl.h>
#include <qtypes.h>
#include <unistd.h>

namespace KWin
{

static const int s_version = 6;

LinuxDmaBufV1ClientBufferIntegrationPrivate::LinuxDmaBufV1ClientBufferIntegrationPrivate(LinuxDmaBufV1ClientBufferIntegration *q, Display *display)
    : QtWaylandServer::zwp_linux_dmabuf_v1(*display, s_version)
    , q(q)
    , defaultFeedback(new LinuxDmaBufV1Feedback(this))
{
}

void LinuxDmaBufV1ClientBufferIntegrationPrivate::zwp_linux_dmabuf_v1_bind_resource(Resource *resource)
{
    auto it = mainDevices.find(resource->client());
    if (it == mainDevices.end()) {
        it = mainDevices.emplace(resource->client(), currentMainDevice);
        QObject::connect(ClientConnection::get(resource->client()), &ClientConnection::destroyed, q, [this, c = resource->client()]() {
            mainDevices.remove(c);
        });
    }
    const dev_t mainDevice = it.value();
    if (resource->version() < ZWP_LINUX_DMABUF_V1_GET_DEFAULT_FEEDBACK_SINCE_VERSION) {
        const auto &formats = perDeviceFormats[mainDevice];
        for (auto it = formats.begin(); it != formats.end(); ++it) {
            const uint32_t format = it.key();
            const auto &modifiers = it.value();
            for (const uint64_t modifier : modifiers) {
                if (resource->version() >= ZWP_LINUX_DMABUF_V1_MODIFIER_SINCE_VERSION) {
                    const uint32_t modifier_lo = modifier & 0xffffffff;
                    const uint32_t modifier_hi = modifier >> 32;
                    send_modifier(resource->handle, format, modifier_hi, modifier_lo);
                } else if (modifier == DRM_FORMAT_MOD_LINEAR || modifier == DRM_FORMAT_MOD_INVALID) {
                    send_format(resource->handle, format);
                }
            }
        }
    }
}

void LinuxDmaBufV1ClientBufferIntegrationPrivate::zwp_linux_dmabuf_v1_get_default_feedback(Resource *resource, uint32_t id)
{
    LinuxDmaBufV1FeedbackPrivate::get(defaultFeedback.get())->add(resource->client(), id, resource->version());
}

void LinuxDmaBufV1ClientBufferIntegrationPrivate::zwp_linux_dmabuf_v1_get_surface_feedback(Resource *resource, uint32_t id, wl_resource *surfaceResource)
{
    auto surface = SurfaceInterface::get(surfaceResource);
    if (!surface) {
        qCWarning(KWIN_CORE) << "requested surface feedback for nonexistent surface!";
        return;
    }
    auto surfacePrivate = SurfaceInterfacePrivate::get(surface);
    if (!surfacePrivate->dmabufFeedbackV1) {
        surfacePrivate->dmabufFeedbackV1 = std::make_unique<LinuxDmaBufV1Feedback>(this, resource->client());
    }
    LinuxDmaBufV1FeedbackPrivate::get(surfacePrivate->dmabufFeedbackV1.get())->add(resource->client(), id, resource->version());
}

void LinuxDmaBufV1ClientBufferIntegrationPrivate::zwp_linux_dmabuf_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void LinuxDmaBufV1ClientBufferIntegrationPrivate::zwp_linux_dmabuf_v1_create_params(Resource *resource, uint32_t params_id)
{
    wl_resource *paramsResource = wl_resource_create(resource->client(), &zwp_linux_buffer_params_v1_interface, resource->version(), params_id);
    if (!paramsResource) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }
    new LinuxDmaBufParamsV1(q, paramsResource);
}

LinuxDmaBufParamsV1::LinuxDmaBufParamsV1(LinuxDmaBufV1ClientBufferIntegration *integration, ::wl_resource *resource)
    : QtWaylandServer::zwp_linux_buffer_params_v1(resource)
    , m_integration(integration)
{
    if (wl_resource_get_version(resource) < ZWP_LINUX_BUFFER_PARAMS_V1_SET_SAMPLING_DEVICE_SINCE_VERSION) {
        m_targetDevice = integration->mainDevice(wl_resource_get_client(resource));
    }
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_add(Resource *resource,
                                                         int32_t fd_num,
                                                         uint32_t plane_idx,
                                                         uint32_t offset,
                                                         uint32_t stride,
                                                         uint32_t modifier_hi,
                                                         uint32_t modifier_lo)
{
    FileDescriptor fd{fd_num};
    if (Q_UNLIKELY(m_isUsed)) {
        wl_resource_post_error(resource->handle, error_already_used, "the params object has already been used to create a wl_buffer");
        return;
    }

    switch (Facet::facet_dmabuf_add(m_planes.data(), plane_idx)) {
    case Facet::DmaBufAddFault::None:
        break;
    case Facet::DmaBufAddFault::Index:
        wl_resource_post_error(resource->handle, error_plane_idx, "plane index %d is out of bounds", plane_idx);
        return;
    case Facet::DmaBufAddFault::Taken:
        wl_resource_post_error(resource->handle, error_plane_set, "the plane index %d was already set", plane_idx);
        return;
    }
    m_attrs.fd[plane_idx] = std::move(fd);
    m_attrs.offset[plane_idx] = offset;
    m_attrs.pitch[plane_idx] = stride;
    m_attrs.modifier = (quint64(modifier_hi) << 32) | modifier_lo;
    m_attrs.planeCount++;
    m_planes[plane_idx] = {.set = true, .offset = offset, .stride = stride, .modifier = m_attrs.modifier};
}

std::expected<LinuxDmaBufV1ClientBuffer *, const char *> LinuxDmaBufParamsV1::importBuffer(Resource *resource, int32_t width, int32_t height, uint32_t format, uint32_t flags)
{
    if (Q_UNLIKELY(m_isUsed)) {
        wl_resource_post_error(resource->handle, error_already_used, "the params object has already been used to create a wl_buffer");
        return std::unexpected(nullptr);
    }
    if (Q_UNLIKELY(!test(resource, width, height))) {
        return std::unexpected(nullptr);
    }

    static constexpr const char *failed = "importing the supplied dmabufs failed";
    RenderBackend *renderBackend = m_integration->renderBackend();
    if (Q_UNLIKELY(!renderBackend)) {
        return std::unexpected(failed);
    }
    if (flags) {
        return std::unexpected("dma-buf flags are not supported");
    }

    m_isUsed = true;

    m_attrs.width = width;
    m_attrs.height = height;
    m_attrs.format = format;

    auto clientBuffer = new LinuxDmaBufV1ClientBuffer(std::move(m_attrs));
    const auto importTo = [&](dev_t device) {
        // No card has a picture like that. Better not ask the driver what it thinks.
        if (width < 0 || height < 0 || !renderBackend->testImportBuffer(clientBuffer, device)) {
            return false;
        }
        clientBuffer->setDevice(device);
        return true;
    };
    const dev_t target = m_targetDevice.value_or(m_integration->mainDevice(resource->client()).value());
    if (!importTo(target) && !std::ranges::any_of(GpuManager::s_self->renderDevices(), [&](const auto &device) {
            return device->deviceId() != target && importTo(device->deviceId());
        })) {
        clientBuffer->drop();
        return std::unexpected(failed);
    }
    return clientBuffer;
}

wl_resource *LinuxDmaBufParamsV1::initialize(Resource *resource, LinuxDmaBufV1ClientBuffer *clientBuffer, uint32_t id)
{
    wl_resource *bufferResource = wl_resource_create(resource->client(), &wl_buffer_interface, 1, id);
    if (!bufferResource) {
        wl_resource_post_no_memory(resource->handle);
        clientBuffer->drop();
        return nullptr;
    }
    clientBuffer->initialize(bufferResource);
    return bufferResource;
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_create(Resource *resource, int32_t width, int32_t height, uint32_t format, uint32_t flags)
{
    const auto clientBuffer = importBuffer(resource, width, height, format, flags);
    if (!clientBuffer) {
        if (clientBuffer.error()) {
            send_failed(resource->handle);
        }
    } else if (wl_resource *bufferResource = initialize(resource, *clientBuffer, 0)) {
        send_created(resource->handle, bufferResource);
    }
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_create_immed(Resource *resource, uint32_t buffer_id, int32_t width, int32_t height, uint32_t format, uint32_t flags)
{
    const auto clientBuffer = importBuffer(resource, width, height, format, flags);
    if (clientBuffer) {
        initialize(resource, *clientBuffer, buffer_id);
    } else if (clientBuffer.error()) {
        wl_resource_post_error(resource->handle, error_invalid_wl_buffer, "%s", clientBuffer.error());
    }
}

void LinuxDmaBufParamsV1::zwp_linux_buffer_params_v1_set_sampling_device(Resource *resource, wl_array *device)
{
    if (device->size < sizeof(dev_t)) {
        wl_resource_post_error(resource->handle, error_invalid_dev_t_size, "Incomplete dev_t sent!");
        return;
    }
    dev_t target;
    memcpy(&target, device->data, sizeof(target)); // it can begin anywhere
    m_targetDevice = target;
}

bool LinuxDmaBufParamsV1::test(Resource *resource, uint32_t width, uint32_t height)
{
    for (size_t i = 0; i < m_planes.size(); ++i) {
        if (m_planes[i].set) {
            // Don't report an error as it might be caused by the kernel not supporting
            // seeking on dmabuf.
            m_planes[i].size = lseek(m_attrs.fd[i].get(), 0, SEEK_END);
        }
    }

    const auto [fault, i] = Facet::facet_dmabuf_check(m_planes.data(), m_attrs.modifier, width, height);
    switch (fault) {
    case Facet::DmaBufFault::None:
        return true;
    case Facet::DmaBufFault::NoPlanes:
        wl_resource_post_error(resource->handle, error_incomplete, "no planes have been specified");
        break;
    case Facet::DmaBufFault::Missing:
        wl_resource_post_error(resource->handle, error_incomplete, "no dmabuf has been added for plane %d", i);
        break;
    case Facet::DmaBufFault::Empty:
        wl_resource_post_error(resource->handle, error_invalid_dimensions, "invalid width %d or height %d", width, height);
        break;
    case Facet::DmaBufFault::Overflow:
        wl_resource_post_error(resource->handle, error_out_of_bounds, "size overflow for plane %d", i);
        break;
    case Facet::DmaBufFault::Offset:
        wl_resource_post_error(resource->handle, error_out_of_bounds, "invalid offset %i for plane %d", m_planes[i].offset, i);
        break;
    case Facet::DmaBufFault::Stride:
        wl_resource_post_error(resource->handle, error_out_of_bounds, "invalid stride %i for plane %d", m_planes[i].stride, i);
        break;
    case Facet::DmaBufFault::Height:
        wl_resource_post_error(resource->handle, error_out_of_bounds, "invalid buffer stride of height for plane %d", i);
        break;
    case Facet::DmaBufFault::Modifiers:
        wl_resource_post_error(resource->handle, error_invalid_format, "Tried to set a different modifier for different planes");
        break;
    }
    return false;
}

LinuxDmaBufV1ClientBufferIntegration::LinuxDmaBufV1ClientBufferIntegration(Display *display)
    : QObject(display)
    , d(new LinuxDmaBufV1ClientBufferIntegrationPrivate(this, display))
{
}

LinuxDmaBufV1ClientBufferIntegration::~LinuxDmaBufV1ClientBufferIntegration()
{
}

bool operator==(const LinuxDmaBufV1Feedback::Tranche &t1, const LinuxDmaBufV1Feedback::Tranche &t2)
{
    return t1.device == t2.device && t1.flags == t2.flags && t1.formatTable == t2.formatTable;
}

RenderBackend *LinuxDmaBufV1ClientBufferIntegration::renderBackend() const
{
    return d->renderBackend;
}

void LinuxDmaBufV1ClientBufferIntegration::setRenderBackend(RenderBackend *renderBackend)
{
    d->renderBackend = renderBackend;
}

void LinuxDmaBufV1ClientBufferIntegration::setSupportedFormatsWithModifiers(const QList<LinuxDmaBufV1Feedback::Tranche> &tranches)
{
    if (d->defaultTranches != tranches) {
        d->perDeviceFormats.clear();
        FormatModifierMap allFormats;
        for (const auto &tranche : tranches) {
            allFormats.merge(tranche.formatTable);
            d->perDeviceFormats[tranche.device].insert(tranche.formatTable);
        }
        d->currentMainDevice = tranches.first().device;
        d->table = std::make_unique<LinuxDmaBufV1FormatTable>(allFormats);
        d->defaultTranches = tranches;

        // If a GPU was hotunplugged, we have no choice but to
        // switch clients to a different device.
        for (auto [client, device] : d->mainDevices.asKeyValueRange()) {
            const bool deviceRemoved = std::ranges::none_of(tranches, [device](const auto &tranche) {
                return tranche.device == device;
            });
            if (deviceRemoved) {
                device = tranches[0].device;
            }
        }

        d->defaultFeedback->sendTranches();
    }
}

std::optional<dev_t> LinuxDmaBufV1ClientBufferIntegration::mainDevice(wl_client *client) const
{
    const auto it = d->mainDevices.find(client);
    return it == d->mainDevices.end() ? std::nullopt : std::optional(*it);
}

void LinuxDmaBufV1ClientBuffer::buffer_destroy_resource(wl_resource *resource)
{
    if (LinuxDmaBufV1ClientBuffer *buffer = LinuxDmaBufV1ClientBuffer::get(resource)) {
        buffer->m_resource = nullptr;
        buffer->drop();
    }
}

void LinuxDmaBufV1ClientBuffer::buffer_destroy(wl_client *client, wl_resource *resource)
{
    wl_resource_destroy(resource);
}

const struct wl_buffer_interface LinuxDmaBufV1ClientBuffer::implementation = {
    .destroy = buffer_destroy,
};

LinuxDmaBufV1ClientBuffer::LinuxDmaBufV1ClientBuffer(DmaBufAttributes &&attrs)
{
    m_attrs = std::move(attrs);
    m_hasAlphaChannel = alphaChannelFromDrmFormat(m_attrs.format);
}

void LinuxDmaBufV1ClientBuffer::initialize(wl_resource *resource)
{
    m_resource = resource;
    wl_resource_set_implementation(resource, &implementation, this, buffer_destroy_resource);

    connect(this, &GraphicsBuffer::released, this, [this]() {
        wl_buffer_send_release(m_resource);
    });
}

const DmaBufAttributes *LinuxDmaBufV1ClientBuffer::dmabufAttributes() const
{
    return &m_attrs;
}

uint32_t LinuxDmaBufV1ClientBuffer::format() const
{
    return m_attrs.format;
}

uint64_t LinuxDmaBufV1ClientBuffer::modifier() const
{
    return m_attrs.modifier;
}

uint32_t LinuxDmaBufV1ClientBuffer::pitch() const
{
    return m_attrs.pitch[0];
}

void LinuxDmaBufV1ClientBuffer::setDevice(dev_t deviceId)
{
    m_attrs.device = deviceId;
}

QSize LinuxDmaBufV1ClientBuffer::size() const
{
    return QSize(m_attrs.width, m_attrs.height);
}

bool LinuxDmaBufV1ClientBuffer::hasAlphaChannel() const
{
    return m_hasAlphaChannel;
}

LinuxDmaBufV1ClientBuffer *LinuxDmaBufV1ClientBuffer::get(wl_resource *resource)
{
    if (wl_resource_instance_of(resource, &wl_buffer_interface, &implementation)) {
        return static_cast<LinuxDmaBufV1ClientBuffer *>(wl_resource_get_user_data(resource));
    }
    return nullptr;
}

LinuxDmaBufV1Feedback::LinuxDmaBufV1Feedback(LinuxDmaBufV1ClientBufferIntegrationPrivate *integration, wl_client *client)
    : d(new LinuxDmaBufV1FeedbackPrivate(integration, client))
{
}

LinuxDmaBufV1Feedback::~LinuxDmaBufV1Feedback() = default;

void LinuxDmaBufV1Feedback::setScanoutTranches(DrmDevice *scanoutDevice, const FormatModifierMap &formats)
{
    Q_ASSERT(d->m_client);
    const dev_t mainDevice = d->m_bufferintegration->q->mainDevice(d->m_client).value();
    setScanoutTranches(createScanoutTranches(d->m_bufferintegration->defaultTranches, mainDevice, scanoutDevice, formats));
}

void LinuxDmaBufV1Feedback::setScanoutTranches(const QList<Tranche> &tranches)
{
    if (d->m_scanoutTranches != tranches) {
        d->m_scanoutTranches = tranches;
        sendTranches();
    }
}

void LinuxDmaBufV1Feedback::sendTranches()
{
    const auto map = d->resourceMap();
    for (auto resource : map) {
        d->send(resource);
    }
}

QList<LinuxDmaBufV1Feedback::Tranche> LinuxDmaBufV1Feedback::createScanoutTranches(const QList<Tranche> &tranches,
                                                                                   dev_t mainDevice, DrmDevice *scanoutDevice,
                                                                                   const FormatModifierMap &formats)
{
    QList<LinuxDmaBufV1Feedback::Tranche> ret;
    if (!scanoutDevice) {
        return ret;
    }
    for (const auto &tranche : tranches) {
        LinuxDmaBufV1Feedback::Tranche scanoutTranche;
        for (auto it = tranche.formatTable.constBegin(); it != tranche.formatTable.constEnd(); it++) {
            const uint32_t format = it.key();
            const auto trancheModifiers = it.value();
            const auto drmModifiers = formats[format];
            for (const uint64_t mod : trancheModifiers) {
                if (drmModifiers.contains(mod)) {
                    scanoutTranche.formatTable[format].insert(mod);
                }
            }
        }
        if (!scanoutTranche.formatTable.isEmpty()) {
            scanoutTranche.device = scanoutDevice->deviceId();
            scanoutTranche.flags = LinuxDmaBufV1Feedback::TrancheFlag::Scanout;
            ret.push_back(scanoutTranche);
        }
    }
    return ret;
}

LinuxDmaBufV1FeedbackPrivate *LinuxDmaBufV1FeedbackPrivate::get(LinuxDmaBufV1Feedback *q)
{
    return q->d.get();
}

LinuxDmaBufV1FeedbackPrivate::LinuxDmaBufV1FeedbackPrivate(LinuxDmaBufV1ClientBufferIntegrationPrivate *bufferintegration, wl_client *client)
    : m_bufferintegration(bufferintegration)
    , m_client(client)
{
}

void LinuxDmaBufV1FeedbackPrivate::send(Resource *resource)
{
    const dev_t mainDevice = m_bufferintegration->q->mainDevice(resource->client()).value();
    send_format_table(resource->handle, m_bufferintegration->table->file.fd(), m_bufferintegration->table->file.size());
    if (resource->version() < ZWP_LINUX_BUFFER_PARAMS_V1_SET_SAMPLING_DEVICE_SINCE_VERSION) {
        QByteArray bytes;
        bytes.append(reinterpret_cast<const char *>(&mainDevice), sizeof(dev_t));
        send_main_device(resource->handle, bytes);
    }
    const auto sendTranche = [this, resource, mainDevice](const LinuxDmaBufV1Feedback::Tranche &tranche) {
        const bool supportsSamplingFlag = resource->version() >= ZWP_LINUX_DMABUF_FEEDBACK_V1_TRANCHE_FLAGS_SAMPLING_SINCE_VERSION;
        if (!supportsSamplingFlag
            && tranche.flags == LinuxDmaBufV1Feedback::TrancheFlag::Sampling
            && tranche.device != mainDevice) {
            // dmabuf v5 only supports the main device for sampling
            return;
        }
        QByteArray targetDevice;
        targetDevice.append(reinterpret_cast<const char *>(&tranche.device), sizeof(dev_t));
        QByteArray indices;
        for (auto it = tranche.formatTable.begin(); it != tranche.formatTable.end(); it++) {
            const uint32_t format = it.key();
            for (const uint64_t mod : std::as_const(it.value())) {
                uint16_t index = m_bufferintegration->table->indices[std::pair<uint32_t, uint64_t>(format, mod)];
                indices.append(reinterpret_cast<const char *>(&index), 2);
            }
        }
        send_tranche_target_device(resource->handle, targetDevice);
        send_tranche_formats(resource->handle, indices);
        uint32_t flags = 0;
        if (tranche.flags & LinuxDmaBufV1Feedback::TrancheFlag::Scanout) {
            flags |= tranche_flags_scanout;
        }
        if (resource->version() >= ZWP_LINUX_BUFFER_PARAMS_V1_SET_SAMPLING_DEVICE_SINCE_VERSION
            && (tranche.flags & LinuxDmaBufV1Feedback::TrancheFlag::Sampling)) {
            flags |= tranche_flags_sampling;
        }
        send_tranche_flags(resource->handle, flags);
        send_tranche_done(resource->handle);
    };
    for (const auto &tranche : std::as_const(m_scanoutTranches)) {
        sendTranche(tranche);
    }
    for (const auto &tranche : std::as_const(m_bufferintegration->defaultTranches)) {
        sendTranche(tranche);
    }
    send_done(resource->handle);
}

void LinuxDmaBufV1FeedbackPrivate::zwp_linux_dmabuf_feedback_v1_bind_resource(Resource *resource)
{
    send(resource);
}

void LinuxDmaBufV1FeedbackPrivate::zwp_linux_dmabuf_feedback_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

struct linux_dmabuf_feedback_v1_table_entry
{
    uint32_t format;
    uint32_t pad; // unused
    uint64_t modifier;
};

LinuxDmaBufV1FormatTable::LinuxDmaBufV1FormatTable(const FormatModifierMap &supportedModifiers)
{
    QList<linux_dmabuf_feedback_v1_table_entry> data;
    for (auto it = supportedModifiers.begin(); it != supportedModifiers.end(); it++) {
        const uint32_t format = it.key();
        for (const uint64_t &mod : *it) {
            indices.insert({format, mod}, data.size());
            data.append({format, 0, mod});
        }
    }

    const auto size = data.size() * sizeof(linux_dmabuf_feedback_v1_table_entry);
    file = RamFile("kwin-dmabuf-feedback-table", data.constData(), size, RamFile::Flag::SealWrite);
    if (!file.isValid()) {
        qCCritical(KWIN_CORE) << "Failed to create RamFile for LinuxDmaBufV1FormatTable";
        return;
    }
}

} // namespace KWin

#include "moc_linuxdmabufv1clientbuffer_p.cpp"

#include "moc_linuxdmabufv1clientbuffer.cpp"
