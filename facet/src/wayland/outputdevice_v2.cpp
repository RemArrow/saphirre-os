/*
    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2021 Méven Car <meven.car@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "outputdevice_v2.h"
#include "core/backendoutput.h"
#include "display.h"
#include "facet/outputs.h"
#include "tellall.h"
#include "utils/resource.h"

#include <QDebug>
#include <QPointer>
#include <QString>
#include <QTimer>

#include <functional>
#include <tuple>
#include <type_traits>

#include "qwayland-server-kde-output-device-v2.h"

namespace KWin
{

static const quint32 s_version = 26;

class OutputDeviceRegistryV2Private : public QtWaylandServer::kde_output_device_registry_v2
{
public:
    explicit OutputDeviceRegistryV2Private(Display *display);

    void announce(Resource *resource, OutputDeviceV2Interface *outputDevice);

    std::unordered_map<BackendOutput *, std::unique_ptr<OutputDeviceV2Interface>> outputDevices;

protected:
    void kde_output_device_registry_v2_bind_resource(Resource *resource) override;
    void kde_output_device_registry_v2_stop(Resource *resource) override;
};

OutputDeviceRegistryV2Private::OutputDeviceRegistryV2Private(Display *display)
    : QtWaylandServer::kde_output_device_registry_v2(*display, s_version)
{
}

void OutputDeviceRegistryV2Private::announce(Resource *target, OutputDeviceV2Interface *outputDevice)
{
    outputDevice->offer(target->client(), target->version(), [this, target](wl_resource *resource) {
        send_output(target->handle, resource);
    });
}

void OutputDeviceRegistryV2Private::kde_output_device_registry_v2_bind_resource(Resource *resource)
{
    if (resource->version() < 21) {
        wl_resource_post_error(resource->handle, error_unsupported_version, "unsupported version");
        return;
    }

    for (const auto &[handle, outputDevice] : outputDevices) {
        announce(resource, outputDevice.get());
    }
}

void OutputDeviceRegistryV2Private::kde_output_device_registry_v2_stop(Resource *resource)
{
    send_finished(resource->handle);
    wl_resource_destroy(resource->handle);
}

OutputDeviceRegistryV2::OutputDeviceRegistryV2(Display *display, QObject *parent)
    : QObject(parent)
    , d(std::make_unique<OutputDeviceRegistryV2Private>(display))
{
}

void OutputDeviceRegistryV2::offer(BackendOutput *output)
{
    auto &outputDevice = d->outputDevices[output];
    outputDevice = std::make_unique<OutputDeviceV2Interface>(output);

    const auto resources = d->resourceMap();
    for (const auto &resource : resources) {
        d->announce(resource, outputDevice.get());
    }
}

void OutputDeviceRegistryV2::withdraw(BackendOutput *output)
{
    d->outputDevices.erase(output);
}

class OutputDeviceV2InterfacePrivate : public QtWaylandServer::kde_output_device_v2
{
public:
    OutputDeviceV2InterfacePrivate(OutputDeviceV2Interface *q, BackendOutput *handle);
    ~OutputDeviceV2InterfacePrivate() override;

    // What programs are told when they get to know the screen, and again whenever it changes. The device itself is only offered to those who
    // know version 21, so what came before that needs no version.
    template<typename Read>
    void tell(auto changed, Read read, auto send, int since = 1);
    // Tells every program, and that this was all once nothing else changes any more.
    void toAll(auto &&send);

    void sendGeometry(wl_resource *to);
    void sendNewMode(Resource *resource, OutputDeviceModeV2Interface *mode);
    void sendCurrentMode(Resource *resource);

    OutputDeviceV2Interface *q;
    BackendOutput *const m_handle;
    const QSize m_physicalSize = m_handle->physicalSize();
    const QString m_manufacturer = m_handle->manufacturer();
    const QString m_model = m_handle->model();
    const QString m_serialNumber = m_handle->serialNumber();
    const QString m_eisaId = m_handle->eisaId();
    const QString m_name = m_handle->name();
    const QString m_edid = QString::fromLatin1(m_handle->edid().raw().toBase64());
    const uint32_t m_subPixel = uint32_t(m_handle->subPixel());
    QPoint m_globalPosition = m_handle->position();
    OutputTransform::Kind m_transform = m_handle->transform().kind();
    qreal m_scale = m_handle->scaleSetting();
    QString m_uuid = m_handle->uuid();
    std::vector<std::unique_ptr<OutputDeviceModeV2Interface>> m_modes;
    OutputDeviceModeV2Interface *m_currentMode = nullptr;
    std::vector<std::function<void(Resource *)>> m_facts;
    QTimer m_doneTimer;

protected:
    void kde_output_device_v2_bind_resource(Resource *resource) override;
    void kde_output_device_v2_destroy_resource(Resource *resource) override;
    void kde_output_device_v2_release(Resource *resource) override;
};

class OutputDeviceModeV2InterfacePrivate : public QtWaylandServer::kde_output_device_mode_v2
{
public:
    struct ModeResource : Resource
    {
        OutputDeviceV2InterfacePrivate::Resource *output;
    };

    OutputDeviceModeV2InterfacePrivate(OutputDeviceModeV2Interface *q, std::shared_ptr<OutputMode> handle);
    ~OutputDeviceModeV2InterfacePrivate() override;

    Resource *createResource(OutputDeviceV2InterfacePrivate::Resource *output);
    ModeResource *findResource(OutputDeviceV2InterfacePrivate::Resource *output) const;

    void bindResource(Resource *resource);

    static OutputDeviceModeV2InterfacePrivate *get(OutputDeviceModeV2Interface *mode)
    {
        return mode->d.get();
    }

    OutputDeviceModeV2Interface *q;
    std::weak_ptr<OutputMode> m_handle;
    OutputModeline m_modeline;

protected:
    Resource *kde_output_device_mode_v2_allocate() override;
    void kde_output_device_mode_v2_release(Resource *resource) override;
};

template<typename Read>
void OutputDeviceV2InterfacePrivate::tell(auto changed, Read read, auto send, int since)
{
    const auto known = std::make_shared<std::invoke_result_t<Read>>(read());
    m_facts.push_back([=](Resource *to) {
        if (to->version() >= since) {
            send(to->handle, *known);
        }
    });
    QObject::connect(m_handle, changed, q, [this, known, read, fact = m_facts.size() - 1] {
        if (isNews(*known, read())) {
            toAll(m_facts[fact]);
        }
    });
}

void OutputDeviceV2InterfacePrivate::toAll(auto &&send)
{
    const auto resources = resourceMap();
    for (const auto resource : resources) {
        send(resource);
    }
    q->scheduleDone();
}

OutputDeviceV2InterfacePrivate::OutputDeviceV2InterfacePrivate(OutputDeviceV2Interface *q, BackendOutput *handle)
    : q(q)
    , m_handle(handle)
{
    using Out = BackendOutput;
    const auto parts = [](double value) {
        return uint32_t(std::round(value * 10'000));
    };
    // In the order in which programs hear of them
    tell(&Out::enabledChanged, [=] { return handle->isEnabled(); }, [this](wl_resource *to, bool it) { send_enabled(to, it); });
    tell(&Out::capabilitiesChanged, [=] { return Facet::facet_outputs_abilities(handle->capabilities().toInt()); }, [this](wl_resource *to, uint32_t it) { send_capabilities(to, it); });
    tell(&Out::overscanChanged, [=] { return handle->overscan(); }, [this](wl_resource *to, uint32_t it) { send_overscan(to, it); });
    tell(&Out::vrrPolicyChanged, [=] { return uint32_t(handle->vrrPolicy()); }, [this](wl_resource *to, uint32_t it) { send_vrr_policy(to, it); });
    tell(&Out::rgbRangeChanged, [=] { return uint32_t(handle->rgbRange()); }, [this](wl_resource *to, uint32_t it) { send_rgb_range(to, it); });
    tell(&Out::highDynamicRangeChanged, [=] { return handle->highDynamicRange(); }, [this](wl_resource *to, bool it) { send_high_dynamic_range(to, it); });
    tell(&Out::referenceLuminanceChanged, [=] { return uint32_t(handle->referenceLuminance()); }, [this](wl_resource *to, uint32_t it) { send_sdr_brightness(to, it); });
    tell(&Out::wideColorGamutChanged, [=] { return handle->wideColorGamut(); }, [this](wl_resource *to, bool it) { send_wide_color_gamut(to, it); });
    tell(&Out::autoRotationPolicyChanged, [=] { return uint32_t(handle->autoRotationPolicy()); }, [this](wl_resource *to, uint32_t it) { send_auto_rotate_policy(to, it); });
    tell(&Out::iccProfileChanged, [=] { return handle->iccProfilePath(); }, [this](wl_resource *to, const QString &it) { send_icc_profile_path(to, it); });
    tell(&Out::brightnessMetadataChanged, [=] {
        return std::tuple(handle->advertisedMaxPeakBrightness(), handle->advertisedMaxAverageBrightness(), handle->advertisedMinBrightness());
    }, [this](wl_resource *to, const auto &it) {
        send_brightness_metadata(to, std::round(std::get<0>(it).value_or(0)), std::round(std::get<1>(it).value_or(0)), std::round(std::get<2>(it) * 10'000));
    });
    tell(&Out::brightnessMetadataChanged, [=] {
        return std::tuple(handle->maxPeakBrightnessOverride(), handle->maxAverageBrightnessOverride(), handle->minBrightnessOverride());
    }, [this](wl_resource *to, const auto &it) {
        send_brightness_overrides(to, std::round(std::get<0>(it).value_or(-1)), std::round(std::get<1>(it).value_or(-1)), std::round(std::get<2>(it).value_or(-0.000'1) * 10'000));
    });
    tell(&Out::sdrGamutWidenessChanged, [=] { return handle->sdrGamutWideness(); }, [this](wl_resource *to, double it) { send_sdr_gamut_wideness(to, std::clamp<uint32_t>(it * 10'000, 0, 10'000)); });
    tell(&Out::colorProfileSourceChanged, [=] { return uint32_t(handle->colorProfileSource()); }, [this](wl_resource *to, uint32_t it) { send_color_profile_source(to, it); });
    tell(&Out::brightnessChanged, [=] { return parts(handle->brightnessSetting()); }, [this](wl_resource *to, uint32_t it) { send_brightness(to, it); });
    tell(&Out::colorPowerTradeoffChanged, [=] { return uint32_t(handle->colorPowerTradeoff()); }, [this](wl_resource *to, uint32_t it) { send_color_power_tradeoff(to, it); });
    tell(&Out::dimmingChanged, [=] { return parts(handle->dimming()); }, [this](wl_resource *to, uint32_t it) { send_dimming(to, it); });
    tell(&Out::replicationSourceChanged, [=] { return handle->replicationSource(); }, [this](wl_resource *to, const QString &it) { send_replication_source(to, it); });
    tell(&Out::allowDdcCiChanged, [=] { return handle->allowDdcCi(); }, [this](wl_resource *to, bool it) { send_ddc_ci_allowed(to, it); });
    tell(&Out::maxBitsPerColorChanged, [=] {
        return std::tuple(handle->maxBitsPerColor(), handle->bitsPerColorRange(), handle->automaticMaxBitsPerColorLimit());
    }, [this](wl_resource *to, const auto &it) {
        const auto &[most, range, automatic] = it;
        send_max_bits_per_color(to, most);
        send_automatic_max_bits_per_color_limit(to, automatic.value_or(0));
        send_max_bits_per_color_range(to, range.min, range.max);
    });
    tell(&Out::edrPolicyChanged, [=] { return uint32_t(handle->edrPolicy()); }, [this](wl_resource *to, uint32_t it) { send_edr_policy(to, it); });
    tell(&Out::sharpnessChanged, [=] { return parts(handle->sharpnessSetting()); }, [this](wl_resource *to, uint32_t it) { send_sharpness(to, it); });
    tell(&Out::priorityChanged, [=] { return handle->priority(); }, [this](wl_resource *to, uint32_t it) { send_priority(to, it); });
    tell(&Out::automaticBrightnessChanged, [=] { return handle->automaticBrightness(); }, [this](wl_resource *to, bool it) { send_auto_brightness(to, it); });
    tell(&Out::hdrIccProfilePathChanged, [=] { return handle->hdrIccProfilePath(); }, [this](wl_resource *to, const QString &it) { send_hdr_icc_profile_path(to, it); },
         KDE_OUTPUT_DEVICE_V2_HDR_ICC_PROFILE_PATH_SINCE_VERSION);
    tell(&Out::hdrColorProfileSourceChanged, [=] { return uint32_t(handle->hdrColorProfileSource()); }, [this](wl_resource *to, uint32_t it) { send_hdr_color_profile_source(to, it); },
         KDE_OUTPUT_DEVICE_V2_HDR_COLOR_PROFILE_SOURCE_SINCE_VERSION);
    tell(&Out::abmLevelChanged, [=] { return handle->abmLevel(); }, [this](wl_resource *to, uint32_t it) { send_abm_level(to, it); }, KDE_OUTPUT_DEVICE_V2_ABM_LEVEL_SINCE_VERSION);
}

OutputDeviceV2InterfacePrivate::~OutputDeviceV2InterfacePrivate()
{
}

OutputDeviceV2Interface::OutputDeviceV2Interface(BackendOutput *handle)
    : d(new OutputDeviceV2InterfacePrivate(this, handle))
{
    // Delay the done event to batch property updates.
    d->m_doneTimer.setSingleShot(true);
    d->m_doneTimer.setInterval(0);
    connect(&d->m_doneTimer, &QTimer::timeout, this, [this]() {
        tellAll(*d, 1, [&](wl_resource *to) {
            d->send_done(to);
        });
    });
    updateModes();

    const auto geometry = [this](auto &known, const auto &now) {
        if (isNews(known, now)) {
            d->toAll([&](auto to) {
                d->sendGeometry(to->handle);
            });
        }
    };
    connect(handle, &BackendOutput::positionChanged, this, [this, geometry] {
        geometry(d->m_globalPosition, d->m_handle->position());
    });
    connect(handle, &BackendOutput::transformChanged, this, [this, geometry] {
        geometry(d->m_transform, d->m_handle->transform().kind());
    });
    connect(handle, &BackendOutput::scaleSettingChanged, this, [this] {
        if (const qreal scale = d->m_handle->scaleSetting(); !qFuzzyCompare(d->m_scale, scale)) {
            d->m_scale = scale;
            d->toAll([&](auto to) {
                d->send_scale(to->handle, wl_fixed_from_double(scale));
            });
        }
    });
    connect(handle, &BackendOutput::uuidChanged, this, [this] {
        if (isNews(d->m_uuid, d->m_handle->uuid())) {
            d->toAll([&](auto to) {
                d->send_uuid(to->handle, d->m_uuid);
            });
        }
    });
    connect(handle, &BackendOutput::modesChanged, this, &OutputDeviceV2Interface::updateModes);
    connect(handle, &BackendOutput::currentModeChanged, this, &OutputDeviceV2Interface::updateCurrentMode);
}

OutputDeviceV2Interface::~OutputDeviceV2Interface()
{
    d->m_doneTimer.stop();

    const auto resources = d->resourceMap();
    for (const auto resource : resources) {
        d->send_removed(resource->handle);
    }

    // The output modes should be deleted after the removed event is sent, otherwise the client
    // will temporarily have an output without any modes, which is illegal and can make clients crash.
    d->m_modes.clear();
}

void OutputDeviceV2Interface::scheduleDone()
{
    if (d->m_uuid.isEmpty()) {
        // This output isn't ready yet
        return;
    }
    d->m_doneTimer.start();
}

template<typename AnnounceCallback>
void OutputDeviceV2Interface::offer(wl_client *client, uint32_t version, AnnounceCallback onAnnounce)
{
    wl_resource *resource = wl_resource_create(client, &kde_output_device_v2_interface, version, 0);
    if (!resource) {
        wl_client_post_no_memory(client);
        return;
    }
    onAnnounce(resource);

    // This will add the resource to the resource map and call the bind_resource callback.
    d->add(resource);
}

BackendOutput *OutputDeviceV2Interface::handle() const
{
    return d->m_handle;
}

void OutputDeviceV2InterfacePrivate::kde_output_device_v2_destroy_resource(Resource *resource)
{
    // The program may still have the modes. The next one's screen could be at the same address.
    for (const auto &mode : m_modes) {
        if (const auto modeResource = OutputDeviceModeV2InterfacePrivate::get(mode.get())->findResource(resource)) {
            modeResource->output = nullptr;
        }
    }
}

void OutputDeviceV2InterfacePrivate::kde_output_device_v2_release(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void OutputDeviceV2InterfacePrivate::kde_output_device_v2_bind_resource(Resource *resource)
{
    const auto to = resource->handle;
    sendGeometry(to);
    send_scale(to, wl_fixed_from_double(m_scale));
    send_eisa_id(to, m_eisaId);
    send_name(to, m_name);
    send_serial_number(to, m_serialNumber);
    for (const auto &mode : m_modes) {
        sendNewMode(resource, mode.get());
    }
    sendCurrentMode(resource);
    send_uuid(to, m_uuid);
    send_edid(to, m_edid);
    for (const auto &fact : m_facts) {
        fact(resource);
    }
    if (!m_uuid.isEmpty()) {
        send_done(to);
    }
}

void OutputDeviceV2InterfacePrivate::sendNewMode(Resource *resource, OutputDeviceModeV2Interface *mode)
{
    const auto privateMode = OutputDeviceModeV2InterfacePrivate::get(mode);
    const auto modeResource = privateMode->createResource(resource);
    send_mode(resource->handle, modeResource->handle);
    privateMode->bindResource(modeResource);
}

void OutputDeviceV2InterfacePrivate::sendCurrentMode(Resource *outputResource)
{
    // There may be none for a moment, and programs may let go of a mode while it's still there.
    if (const auto modeResource = m_currentMode ? OutputDeviceModeV2InterfacePrivate::get(m_currentMode)->findResource(outputResource) : nullptr) {
        send_current_mode(outputResource->handle, modeResource->handle);
    }
}

void OutputDeviceV2InterfacePrivate::sendGeometry(wl_resource *to)
{
    send_geometry(to, m_globalPosition.x(), m_globalPosition.y(), m_physicalSize.width(), m_physicalSize.height(), m_subPixel, m_manufacturer, m_model, int32_t(m_transform));
}

void OutputDeviceV2Interface::updateModes()
{
    auto oldModes = std::move(d->m_modes);
    d->m_currentMode = nullptr;

    const auto clientResources = d->resourceMap();
    const auto nativeModes = d->m_handle->modes();

    for (const std::shared_ptr<OutputMode> &mode : nativeModes) {
        d->m_modes.push_back(std::make_unique<OutputDeviceModeV2Interface>(mode));
        OutputDeviceModeV2Interface *deviceMode = d->m_modes.back().get();

        if (d->m_handle->currentMode() == mode) {
            d->m_currentMode = deviceMode;
        }

        for (auto resource : clientResources) {
            d->sendNewMode(resource, deviceMode);
        }
    }

    for (auto resource : clientResources) {
        d->sendCurrentMode(resource);
    }

    // make sure old modes are removed before the done event
    oldModes.clear();
    scheduleDone();
}

void OutputDeviceV2Interface::updateCurrentMode()
{
    for (const auto &mode : d->m_modes) {
        if (mode->handle().lock() == d->m_handle->currentMode()) {
            if (d->m_currentMode != mode.get()) {
                d->m_currentMode = mode.get();
                d->toAll([&](auto to) {
                    d->sendCurrentMode(to);
                });
                d->toAll([&](auto to) {
                    d->sendGeometry(to->handle);
                });
            }
            return;
        }
    }
}

OutputDeviceV2Interface *OutputDeviceV2Interface::get(wl_resource *native)
{
    if (auto devicePrivate = resource_cast<OutputDeviceV2InterfacePrivate *>(native)) {
        return devicePrivate->q;
    }
    return nullptr;
}

OutputDeviceModeV2InterfacePrivate::OutputDeviceModeV2InterfacePrivate(OutputDeviceModeV2Interface *q, std::shared_ptr<OutputMode> handle)
    : QtWaylandServer::kde_output_device_mode_v2()
    , q(q)
    , m_handle(handle)
    , m_modeline(handle->modeline())
{
}

OutputDeviceModeV2Interface::OutputDeviceModeV2Interface(std::shared_ptr<OutputMode> handle)
    : d(new OutputDeviceModeV2InterfacePrivate(this, handle))
{
}

OutputDeviceModeV2Interface::~OutputDeviceModeV2Interface() = default;

OutputDeviceModeV2InterfacePrivate::~OutputDeviceModeV2InterfacePrivate()
{
    const auto map = resourceMap();
    for (Resource *resource : map) {
        send_removed(resource->handle);
    }
}

OutputDeviceModeV2InterfacePrivate::Resource *OutputDeviceModeV2InterfacePrivate::createResource(OutputDeviceV2InterfacePrivate::Resource *output)
{
    const auto modeResource = static_cast<ModeResource *>(add(output->client(), output->version()));
    modeResource->output = output;
    return modeResource;
}

OutputDeviceModeV2InterfacePrivate::ModeResource *OutputDeviceModeV2InterfacePrivate::findResource(OutputDeviceV2InterfacePrivate::Resource *output) const
{
    const auto resources = resourceMap();
    for (auto resource : resources) {
        auto modeResource = static_cast<ModeResource *>(resource);
        if (modeResource->output == output) {
            return modeResource;
        }
    }
    return nullptr;
}

OutputDeviceModeV2InterfacePrivate::Resource *OutputDeviceModeV2InterfacePrivate::kde_output_device_mode_v2_allocate()
{
    return new ModeResource;
}

void OutputDeviceModeV2InterfacePrivate::kde_output_device_mode_v2_release(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

std::weak_ptr<OutputMode> OutputDeviceModeV2Interface::handle() const
{
    return d->m_handle;
}

void OutputDeviceModeV2InterfacePrivate::bindResource(Resource *resource)
{
    send_size(resource->handle, m_modeline.size().width(), m_modeline.size().height());
    send_refresh(resource->handle, m_modeline.refreshRate());

    if (m_modeline.flags() & OutputModeline::Flag::Preferred) {
        send_preferred(resource->handle);
    }
    if (resource->version() >= KDE_OUTPUT_DEVICE_MODE_V2_FLAGS_CUSTOM) {
        uint32_t flags = 0;
        if (m_modeline.flags() & OutputModeline::Flag::Custom) {
            flags |= KDE_OUTPUT_DEVICE_MODE_V2_FLAGS_CUSTOM;
        }
        send_flags(resource->handle, flags);
    }

    if (resource->version() >= KDE_OUTPUT_DEVICE_MODE_V2_CVT_SINCE_VERSION) {
        if (const auto cvt = m_modeline.cvt()) {
            send_cvt(resource->handle,
                     cvt->clock,
                     cvt->hdisplay,
                     cvt->hsyncStart,
                     cvt->hsyncEnd,
                     cvt->htotal,
                     cvt->hskew,
                     cvt->vdisplay,
                     cvt->vsyncStart,
                     cvt->vsyncEnd,
                     cvt->vtotal,
                     cvt->vscan,
                     cvt->flags);
        }
    }
}

OutputDeviceModeV2Interface *OutputDeviceModeV2Interface::get(wl_resource *native)
{
    if (auto devicePrivate = resource_cast<OutputDeviceModeV2InterfacePrivate *>(native)) {
        return devicePrivate->q;
    }
    return nullptr;
}

}

#include "moc_outputdevice_v2.cpp"
