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
#include "utils/resource.h"

#include <QDebug>
#include <QPointer>
#include <QString>
#include <QTimer>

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

static QtWaylandServer::kde_output_device_v2::transform kwinTransformToOutputDeviceTransform(OutputTransform transform)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::transform>(transform.kind());
}

static QtWaylandServer::kde_output_device_v2::subpixel kwinSubPixelToOutputDeviceSubPixel(BackendOutput::SubPixel subPixel)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::subpixel>(subPixel);
}

static QtWaylandServer::kde_output_device_v2::vrr_policy kwinVrrPolicyToOutputDeviceVrrPolicy(VrrPolicy policy)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::vrr_policy>(policy);
}

static QtWaylandServer::kde_output_device_v2::rgb_range kwinRgbRangeToOutputDeviceRgbRange(BackendOutput::RgbRange range)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::rgb_range>(range);
}

static QtWaylandServer::kde_output_device_v2::auto_rotate_policy kwinAutoRotationToOutputDeviceAutoRotation(BackendOutput::AutoRotationPolicy policy)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::auto_rotate_policy>(policy);
}

static QtWaylandServer::kde_output_device_v2::edr_policy kwinEdrPolicyToOutputDevice(BackendOutput::EdrPolicy policy)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::edr_policy>(policy);
}

class OutputDeviceV2InterfacePrivate : public QtWaylandServer::kde_output_device_v2
{
public:
    OutputDeviceV2InterfacePrivate(OutputDeviceV2Interface *q, BackendOutput *handle);
    ~OutputDeviceV2InterfacePrivate() override;

    void sendGeometry(Resource *resource);
    wl_resource *sendNewMode(Resource *resource, OutputDeviceModeV2Interface *mode);
    void sendCurrentMode(Resource *resource);
    void sendDone(Resource *resource);
    void sendUuid(Resource *resource);
    void sendEdid(Resource *resource);
    void sendEnabled(Resource *resource);
    void sendScale(Resource *resource);
    void sendEisaId(Resource *resource);
    void sendName(Resource *resource);
    void sendSerialNumber(Resource *resource);
    void sendCapabilities(Resource *resource);
    void sendOverscan(Resource *resource);
    void sendVrrPolicy(Resource *resource);
    void sendRgbRange(Resource *resource);
    void sendHighDynamicRange(Resource *resource);
    void sendSdrBrightness(Resource *resource);
    void sendWideColorGamut(Resource *resource);
    void sendAutoRotationPolicy(Resource *resource);
    void sendIccProfilePath(Resource *resource);
    void sendBrightnessMetadata(Resource *resource);
    void sendBrightnessOverrides(Resource *resource);
    void sendSdrGamutWideness(Resource *resource);
    void sendColorProfileSource(Resource *resource);
    void sendBrightness(Resource *resource);
    void sendColorPowerTradeoff(Resource *resource);
    void sendDimming(Resource *resource);
    void sendReplicationSource(Resource *resource);
    void sendDdcCiAllowed(Resource *resource);
    void sendMaxBpc(Resource *resource);
    void sendEdrPolicy(Resource *resource);
    void sendSharpness(Resource *resource);
    void sendPriority(Resource *resource);
    void sendAutoBrightness(Resource *resource);
    void sendHdrIccProfilePath(Resource *resource);
    void sendHdrColorProfileSource(Resource *resource);
    void sendAbmLevel(Resource *resource);

    // Tells every program what it is now, and that this was all once nothing else changes any more.
    void tellAll(void (OutputDeviceV2InterfacePrivate::*send)(Resource *));
    // The same, but only if it's something else than before.
    template<typename T>
    void renew(T &known, const std::type_identity_t<T> &now, void (OutputDeviceV2InterfacePrivate::*send)(Resource *));

    OutputDeviceV2Interface *q;
    BackendOutput *m_handle;
    QSize m_physicalSize;
    QPoint m_globalPosition;
    QString m_manufacturer = QStringLiteral("org.kde.kwin");
    QString m_model = QStringLiteral("none");
    qreal m_scale = 1.0;
    QString m_serialNumber;
    QString m_eisaId;
    QString m_name;
    subpixel m_subPixel = subpixel_unknown;
    transform m_transform = transform_normal;
    std::vector<std::unique_ptr<OutputDeviceModeV2Interface>> m_modes;
    OutputDeviceModeV2Interface *m_currentMode = nullptr;
    QByteArray m_edid;
    bool m_enabled = true;
    QString m_uuid;
    uint32_t m_capabilities = 0;
    uint32_t m_overscan = 0;
    vrr_policy m_vrrPolicy = vrr_policy_automatic;
    rgb_range m_rgbRange = rgb_range_automatic;
    bool m_highDynamicRange = false;
    uint32_t m_referenceLuminance = 200;
    bool m_wideColorGamut = false;
    auto_rotate_policy m_autoRotation = auto_rotate_policy::auto_rotate_policy_in_tablet_mode;
    QString m_iccProfilePath;
    std::optional<double> m_maxPeakBrightness;
    std::optional<double> m_maxAverageBrightness;
    double m_minBrightness = 0;
    double m_sdrGamutWideness = 0;
    std::optional<double> m_maxPeakBrightnessOverride;
    std::optional<double> m_maxAverageBrightnessOverride;
    std::optional<double> m_minBrightnessOverride;
    color_profile_source m_colorProfile = color_profile_source::color_profile_source_sRGB;
    uint32_t m_brightness = 1;
    color_power_tradeoff m_powerColorTradeoff = color_power_tradeoff_efficiency;
    QTimer m_doneTimer;
    uint32_t m_dimming = 10'000;
    QString m_replicationSource;
    bool m_ddcCiAllowed = true;
    uint32_t m_maxBpc = 0;
    BackendOutput::BpcRange m_maxBpcRange;
    std::optional<uint32_t> m_automaticMaxBitsPerColorLimit;
    BackendOutput::EdrPolicy m_edrPolicy = BackendOutput::EdrPolicy::Always;
    uint32_t m_sharpness = 0;
    uint32_t m_priority = 0;
    bool m_autoBrightness = false;
    QString m_hdrIccProfilePath;
    color_profile_source m_hdrColorProfile = color_profile_source::color_profile_source_EDID;
    uint32_t m_abmLevel = 0;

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

OutputDeviceV2InterfacePrivate::OutputDeviceV2InterfacePrivate(OutputDeviceV2Interface *q, BackendOutput *handle)
    : q(q)
    , m_handle(handle)
{
}

OutputDeviceV2InterfacePrivate::~OutputDeviceV2InterfacePrivate()
{
}

OutputDeviceV2Interface::OutputDeviceV2Interface(BackendOutput *handle)
    : d(new OutputDeviceV2InterfacePrivate(this, handle))
{
    updateEnabled();
    updateManufacturer();
    updateEdid();
    updateUuid();
    updateModel();
    updatePhysicalSize();
    updateGlobalPosition();
    updateScale();
    updateTransform();
    updateEisaId();
    updateSerialNumber();
    updateSubPixel();
    updateOverscan();
    updateCapabilities();
    updateVrrPolicy();
    updateRgbRange();
    updateName();
    updateModes();
    updateHighDynamicRange();
    updateSdrBrightness();
    updateWideColorGamut();
    updateAutoRotate();
    updateIccProfilePath();
    updateBrightnessMetadata();
    updateBrightnessOverrides();
    updateSdrGamutWideness();
    updateColorProfileSource();
    updateBrightness();
    updateColorPowerTradeoff();
    updateDimming();
    updateReplicationSource();
    updateDdcCiAllowed();
    updateMaxBpc();
    updateEdrPolicy();
    updateSharpness();
    updatePriority();
    updateAutoBrightness();
    updateHdrIccProfilePath();
    updateHdrColorProfileSource();
    updateAbmLevel();

    connect(handle, &BackendOutput::positionChanged,
            this, &OutputDeviceV2Interface::updateGlobalPosition);
    connect(handle, &BackendOutput::scaleSettingChanged,
            this, &OutputDeviceV2Interface::updateScale);
    connect(handle, &BackendOutput::enabledChanged,
            this, &OutputDeviceV2Interface::updateEnabled);
    connect(handle, &BackendOutput::transformChanged,
            this, &OutputDeviceV2Interface::updateTransform);
    connect(handle, &BackendOutput::currentModeChanged,
            this, &OutputDeviceV2Interface::updateCurrentMode);
    connect(handle, &BackendOutput::capabilitiesChanged,
            this, &OutputDeviceV2Interface::updateCapabilities);
    connect(handle, &BackendOutput::overscanChanged,
            this, &OutputDeviceV2Interface::updateOverscan);
    connect(handle, &BackendOutput::vrrPolicyChanged,
            this, &OutputDeviceV2Interface::updateVrrPolicy);
    connect(handle, &BackendOutput::modesChanged,
            this, &OutputDeviceV2Interface::updateModes);
    connect(handle, &BackendOutput::rgbRangeChanged,
            this, &OutputDeviceV2Interface::updateRgbRange);
    connect(handle, &BackendOutput::highDynamicRangeChanged, this, &OutputDeviceV2Interface::updateHighDynamicRange);
    connect(handle, &BackendOutput::referenceLuminanceChanged, this, &OutputDeviceV2Interface::updateSdrBrightness);
    connect(handle, &BackendOutput::wideColorGamutChanged, this, &OutputDeviceV2Interface::updateWideColorGamut);
    connect(handle, &BackendOutput::autoRotationPolicyChanged, this, &OutputDeviceV2Interface::updateAutoRotate);
    connect(handle, &BackendOutput::iccProfileChanged, this, &OutputDeviceV2Interface::updateIccProfilePath);
    connect(handle, &BackendOutput::brightnessMetadataChanged, this, &OutputDeviceV2Interface::updateBrightnessMetadata);
    connect(handle, &BackendOutput::brightnessMetadataChanged, this, &OutputDeviceV2Interface::updateBrightnessOverrides);
    connect(handle, &BackendOutput::sdrGamutWidenessChanged, this, &OutputDeviceV2Interface::updateSdrGamutWideness);
    connect(handle, &BackendOutput::colorProfileSourceChanged, this, &OutputDeviceV2Interface::updateColorProfileSource);
    connect(handle, &BackendOutput::brightnessChanged, this, &OutputDeviceV2Interface::updateBrightness);
    connect(handle, &BackendOutput::colorPowerTradeoffChanged, this, &OutputDeviceV2Interface::updateColorPowerTradeoff);
    connect(handle, &BackendOutput::dimmingChanged, this, &OutputDeviceV2Interface::updateDimming);
    connect(handle, &BackendOutput::uuidChanged, this, &OutputDeviceV2Interface::updateUuid);
    connect(handle, &BackendOutput::replicationSourceChanged, this, &OutputDeviceV2Interface::updateReplicationSource);
    connect(handle, &BackendOutput::allowDdcCiChanged, this, &OutputDeviceV2Interface::updateDdcCiAllowed);
    connect(handle, &BackendOutput::maxBitsPerColorChanged, this, &OutputDeviceV2Interface::updateMaxBpc);
    connect(handle, &BackendOutput::edrPolicyChanged, this, &OutputDeviceV2Interface::updateEdrPolicy);
    connect(handle, &BackendOutput::sharpnessChanged, this, &OutputDeviceV2Interface::updateSharpness);
    connect(handle, &BackendOutput::priorityChanged, this, &OutputDeviceV2Interface::updatePriority);
    connect(handle, &BackendOutput::automaticBrightnessChanged, this, &OutputDeviceV2Interface::updateAutoBrightness);
    connect(handle, &BackendOutput::hdrIccProfilePathChanged, this, &OutputDeviceV2Interface::updateHdrIccProfilePath);
    connect(handle, &BackendOutput::hdrColorProfileSourceChanged, this, &OutputDeviceV2Interface::updateHdrColorProfileSource);
    connect(handle, &BackendOutput::abmLevelChanged, this, &OutputDeviceV2Interface::updateAbmLevel);

    // Delay the done event to batch property updates.
    d->m_doneTimer.setSingleShot(true);
    d->m_doneTimer.setInterval(0);
    connect(&d->m_doneTimer, &QTimer::timeout, this, [this]() {
        const auto resources = d->resourceMap();
        for (auto resource : resources) {
            d->sendDone(resource);
        }
    });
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
    sendGeometry(resource);
    sendScale(resource);
    sendEisaId(resource);
    sendName(resource);
    sendSerialNumber(resource);

    for (const auto &mode : m_modes) {
        sendNewMode(resource, mode.get());
    }
    sendCurrentMode(resource);
    sendUuid(resource);
    sendEdid(resource);
    sendEnabled(resource);
    sendCapabilities(resource);
    sendOverscan(resource);
    sendVrrPolicy(resource);
    sendRgbRange(resource);
    sendHighDynamicRange(resource);
    sendSdrBrightness(resource);
    sendWideColorGamut(resource);
    sendAutoRotationPolicy(resource);
    sendIccProfilePath(resource);
    sendBrightnessMetadata(resource);
    sendBrightnessOverrides(resource);
    sendSdrGamutWideness(resource);
    sendColorProfileSource(resource);
    sendBrightness(resource);
    sendColorPowerTradeoff(resource);
    sendDimming(resource);
    sendReplicationSource(resource);
    sendDdcCiAllowed(resource);
    sendMaxBpc(resource);
    sendEdrPolicy(resource);
    sendSharpness(resource);
    sendPriority(resource);
    sendAutoBrightness(resource);
    sendHdrIccProfilePath(resource);
    sendHdrColorProfileSource(resource);
    sendAbmLevel(resource);
    if (!m_uuid.isEmpty()) {
        sendDone(resource);
    }
}

wl_resource *OutputDeviceV2InterfacePrivate::sendNewMode(Resource *resource, OutputDeviceModeV2Interface *mode)
{
    auto privateMode = OutputDeviceModeV2InterfacePrivate::get(mode);
    // bind mode to client
    const auto modeResource = privateMode->createResource(resource);

    send_mode(resource->handle, modeResource->handle);

    privateMode->bindResource(modeResource);

    return modeResource->handle;
}

void OutputDeviceV2InterfacePrivate::sendCurrentMode(Resource *outputResource)
{
    // There may be none for a moment, and programs may let go of a mode while it's still there.
    if (const auto modeResource = m_currentMode ? OutputDeviceModeV2InterfacePrivate::get(m_currentMode)->findResource(outputResource) : nullptr) {
        send_current_mode(outputResource->handle, modeResource->handle);
    }
}

void OutputDeviceV2InterfacePrivate::sendGeometry(Resource *resource)
{
    send_geometry(resource->handle,
                  m_globalPosition.x(),
                  m_globalPosition.y(),
                  m_physicalSize.width(),
                  m_physicalSize.height(),
                  m_subPixel,
                  m_manufacturer,
                  m_model,
                  m_transform);
}

void OutputDeviceV2InterfacePrivate::sendScale(Resource *resource)
{
    send_scale(resource->handle, wl_fixed_from_double(m_scale));
}

void OutputDeviceV2InterfacePrivate::sendSerialNumber(Resource *resource)
{
    send_serial_number(resource->handle, m_serialNumber);
}

void OutputDeviceV2InterfacePrivate::sendEisaId(Resource *resource)
{
    send_eisa_id(resource->handle, m_eisaId);
}

void OutputDeviceV2InterfacePrivate::sendName(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_NAME_SINCE_VERSION) {
        send_name(resource->handle, m_name);
    }
}

void OutputDeviceV2InterfacePrivate::sendDone(Resource *resource)
{
    send_done(resource->handle);
}

void OutputDeviceV2InterfacePrivate::sendEdid(Resource *resource)
{
    send_edid(resource->handle, QString::fromStdString(m_edid.toBase64().toStdString()));
}

void OutputDeviceV2InterfacePrivate::sendEnabled(Resource *resource)
{
    send_enabled(resource->handle, m_enabled);
}

void OutputDeviceV2InterfacePrivate::sendUuid(Resource *resource)
{
    send_uuid(resource->handle, m_uuid);
}

void OutputDeviceV2InterfacePrivate::sendCapabilities(Resource *resource)
{
    send_capabilities(resource->handle, m_capabilities);
}

void OutputDeviceV2InterfacePrivate::sendOverscan(Resource *resource)
{
    send_overscan(resource->handle, m_overscan);
}

void OutputDeviceV2InterfacePrivate::sendVrrPolicy(Resource *resource)
{
    send_vrr_policy(resource->handle, m_vrrPolicy);
}

void OutputDeviceV2InterfacePrivate::sendRgbRange(Resource *resource)
{
    send_rgb_range(resource->handle, m_rgbRange);
}

void OutputDeviceV2InterfacePrivate::sendHighDynamicRange(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_HIGH_DYNAMIC_RANGE_SINCE_VERSION) {
        send_high_dynamic_range(resource->handle, m_highDynamicRange ? 1 : 0);
    }
}

void OutputDeviceV2InterfacePrivate::sendSdrBrightness(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_SDR_BRIGHTNESS_SINCE_VERSION) {
        send_sdr_brightness(resource->handle, m_referenceLuminance);
    }
}

void OutputDeviceV2InterfacePrivate::sendWideColorGamut(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_WIDE_COLOR_GAMUT_SINCE_VERSION) {
        send_wide_color_gamut(resource->handle, m_wideColorGamut ? 1 : 0);
    }
}

void OutputDeviceV2InterfacePrivate::sendAutoRotationPolicy(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_AUTO_ROTATE_POLICY_SINCE_VERSION) {
        send_auto_rotate_policy(resource->handle, m_autoRotation);
    }
}

void OutputDeviceV2InterfacePrivate::sendIccProfilePath(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_ICC_PROFILE_PATH_SINCE_VERSION) {
        send_icc_profile_path(resource->handle, m_iccProfilePath);
    }
}

void OutputDeviceV2InterfacePrivate::sendBrightnessMetadata(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_BRIGHTNESS_METADATA_SINCE_VERSION) {
        send_brightness_metadata(resource->handle, std::round(m_maxPeakBrightness.value_or(0)), std::round(m_maxAverageBrightness.value_or(0)), std::round(m_minBrightness * 10'000));
    }
}

void OutputDeviceV2InterfacePrivate::sendBrightnessOverrides(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_BRIGHTNESS_OVERRIDES_SINCE_VERSION) {
        send_brightness_overrides(resource->handle, std::round(m_maxPeakBrightnessOverride.value_or(-1)), std::round(m_maxAverageBrightnessOverride.value_or(-1)), std::round(m_minBrightnessOverride.value_or(-0.000'1) * 10'000));
    }
}

void OutputDeviceV2InterfacePrivate::sendSdrGamutWideness(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_SDR_GAMUT_WIDENESS_SINCE_VERSION) {
        send_sdr_gamut_wideness(resource->handle, std::clamp<uint32_t>(m_sdrGamutWideness * 10'000, 0, 10'000));
    }
}

void OutputDeviceV2InterfacePrivate::sendColorProfileSource(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_COLOR_PROFILE_SOURCE_SINCE_VERSION) {
        send_color_profile_source(resource->handle, m_colorProfile);
    }
}

void OutputDeviceV2InterfacePrivate::sendBrightness(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_BRIGHTNESS_SINCE_VERSION) {
        send_brightness(resource->handle, m_brightness);
    }
}

void OutputDeviceV2InterfacePrivate::sendColorPowerTradeoff(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_COLOR_POWER_TRADEOFF_SINCE_VERSION) {
        send_color_power_tradeoff(resource->handle, m_powerColorTradeoff);
    }
}

void OutputDeviceV2InterfacePrivate::sendDimming(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_DIMMING_SINCE_VERSION) {
        send_dimming(resource->handle, m_dimming);
    }
}

void OutputDeviceV2InterfacePrivate::sendReplicationSource(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_REPLICATION_SOURCE_SINCE_VERSION) {
        send_replication_source(resource->handle, m_replicationSource);
    }
}

void OutputDeviceV2InterfacePrivate::sendDdcCiAllowed(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_DDC_CI_ALLOWED_SINCE_VERSION) {
        send_ddc_ci_allowed(resource->handle, m_ddcCiAllowed);
    }
}

void OutputDeviceV2InterfacePrivate::sendMaxBpc(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_MAX_BITS_PER_COLOR_SINCE_VERSION) {
        send_max_bits_per_color(resource->handle, m_maxBpc);
        send_automatic_max_bits_per_color_limit(resource->handle, m_automaticMaxBitsPerColorLimit.value_or(0));
        send_max_bits_per_color_range(resource->handle, m_maxBpcRange.min, m_maxBpcRange.max);
    }
}

void OutputDeviceV2InterfacePrivate::sendEdrPolicy(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_EDR_POLICY_SINCE_VERSION) {
        send_edr_policy(resource->handle, kwinEdrPolicyToOutputDevice(m_edrPolicy));
    }
}

void OutputDeviceV2InterfacePrivate::sendSharpness(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_SHARPNESS_SINCE_VERSION) {
        send_sharpness(resource->handle, m_sharpness);
    }
}

void OutputDeviceV2InterfacePrivate::sendPriority(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_PRIORITY_SINCE_VERSION) {
        send_priority(resource->handle, m_priority);
    }
}

void OutputDeviceV2InterfacePrivate::sendAutoBrightness(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_AUTO_BRIGHTNESS_SINCE_VERSION) {
        send_auto_brightness(resource->handle, m_autoBrightness);
    }
}

void OutputDeviceV2InterfacePrivate::sendHdrIccProfilePath(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_HDR_ICC_PROFILE_PATH_SINCE_VERSION) {
        send_hdr_icc_profile_path(resource->handle, m_hdrIccProfilePath);
    }
}

void OutputDeviceV2InterfacePrivate::sendHdrColorProfileSource(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_HDR_COLOR_PROFILE_SOURCE_SINCE_VERSION) {
        send_hdr_color_profile_source(resource->handle, m_hdrColorProfile);
    }
}

void OutputDeviceV2InterfacePrivate::sendAbmLevel(Resource *resource)
{
    if (resource->version() >= KDE_OUTPUT_DEVICE_V2_ABM_LEVEL_SINCE_VERSION) {
        send_abm_level(resource->handle, m_abmLevel);
    }
}

void OutputDeviceV2InterfacePrivate::tellAll(void (OutputDeviceV2InterfacePrivate::*send)(Resource *))
{
    const auto clientResources = resourceMap();
    for (auto resource : clientResources) {
        (this->*send)(resource);
    }
    q->scheduleDone();
}

template<typename T>
void OutputDeviceV2InterfacePrivate::renew(T &known, const std::type_identity_t<T> &now, void (OutputDeviceV2InterfacePrivate::*send)(Resource *))
{
    if (known != now) {
        known = now;
        tellAll(send);
    }
}

void OutputDeviceV2Interface::updateGeometry()
{
    d->tellAll(&OutputDeviceV2InterfacePrivate::sendGeometry);
}

void OutputDeviceV2Interface::updatePhysicalSize()
{
    d->m_physicalSize = d->m_handle->physicalSize();
}

void OutputDeviceV2Interface::updateGlobalPosition()
{
    d->renew(d->m_globalPosition, d->m_handle->position(), &OutputDeviceV2InterfacePrivate::sendGeometry);
}

void OutputDeviceV2Interface::updateManufacturer()
{
    d->m_manufacturer = d->m_handle->manufacturer();
}

void OutputDeviceV2Interface::updateModel()
{
    d->m_model = d->m_handle->model();
}

void OutputDeviceV2Interface::updateSerialNumber()
{
    d->m_serialNumber = d->m_handle->serialNumber();
}

void OutputDeviceV2Interface::updateEisaId()
{
    d->m_eisaId = d->m_handle->eisaId();
}

void OutputDeviceV2Interface::updateName()
{
    d->m_name = d->m_handle->name();
}

void OutputDeviceV2Interface::updateSubPixel()
{
    d->renew(d->m_subPixel, kwinSubPixelToOutputDeviceSubPixel(d->m_handle->subPixel()), &OutputDeviceV2InterfacePrivate::sendGeometry);
}

void OutputDeviceV2Interface::updateTransform()
{
    d->renew(d->m_transform, kwinTransformToOutputDeviceTransform(d->m_handle->transform()), &OutputDeviceV2InterfacePrivate::sendGeometry);
}

void OutputDeviceV2Interface::updateScale()
{
    const qreal scale = d->m_handle->scaleSetting();
    if (!qFuzzyCompare(d->m_scale, scale)) {
        d->m_scale = scale;
        d->tellAll(&OutputDeviceV2InterfacePrivate::sendScale);
    }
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
                const auto clientResources = d->resourceMap();
                for (auto resource : clientResources) {
                    d->sendCurrentMode(resource);
                }
                updateGeometry();
            }
            return;
        }
    }
}

void OutputDeviceV2Interface::updateEdid()
{
    d->m_edid = d->m_handle->edid().raw();
    d->tellAll(&OutputDeviceV2InterfacePrivate::sendEdid);
}

void OutputDeviceV2Interface::updateEnabled()
{
    d->renew(d->m_enabled, d->m_handle->isEnabled(), &OutputDeviceV2InterfacePrivate::sendEnabled);
}

void OutputDeviceV2Interface::updateUuid()
{
    d->renew(d->m_uuid, d->m_handle->uuid(), &OutputDeviceV2InterfacePrivate::sendUuid);
}

void OutputDeviceV2Interface::updateCapabilities()
{
    d->renew(d->m_capabilities, Facet::facet_outputs_abilities(d->m_handle->capabilities().toInt()), &OutputDeviceV2InterfacePrivate::sendCapabilities);
}

void OutputDeviceV2Interface::updateOverscan()
{
    d->renew(d->m_overscan, d->m_handle->overscan(), &OutputDeviceV2InterfacePrivate::sendOverscan);
}

void OutputDeviceV2Interface::updateVrrPolicy()
{
    d->renew(d->m_vrrPolicy, kwinVrrPolicyToOutputDeviceVrrPolicy(d->m_handle->vrrPolicy()), &OutputDeviceV2InterfacePrivate::sendVrrPolicy);
}

void OutputDeviceV2Interface::updateRgbRange()
{
    d->renew(d->m_rgbRange, kwinRgbRangeToOutputDeviceRgbRange(d->m_handle->rgbRange()), &OutputDeviceV2InterfacePrivate::sendRgbRange);
}

void OutputDeviceV2Interface::updateHighDynamicRange()
{
    d->renew(d->m_highDynamicRange, d->m_handle->highDynamicRange(), &OutputDeviceV2InterfacePrivate::sendHighDynamicRange);
}

void OutputDeviceV2Interface::updateSdrBrightness()
{
    d->renew(d->m_referenceLuminance, d->m_handle->referenceLuminance(), &OutputDeviceV2InterfacePrivate::sendSdrBrightness);
}

void OutputDeviceV2Interface::updateWideColorGamut()
{
    d->renew(d->m_wideColorGamut, d->m_handle->wideColorGamut(), &OutputDeviceV2InterfacePrivate::sendWideColorGamut);
}

void OutputDeviceV2Interface::updateAutoRotate()
{
    d->renew(d->m_autoRotation, kwinAutoRotationToOutputDeviceAutoRotation(d->m_handle->autoRotationPolicy()), &OutputDeviceV2InterfacePrivate::sendAutoRotationPolicy);
}

void OutputDeviceV2Interface::updateIccProfilePath()
{
    d->renew(d->m_iccProfilePath, d->m_handle->iccProfilePath(), &OutputDeviceV2InterfacePrivate::sendIccProfilePath);
}

void OutputDeviceV2Interface::updateBrightnessMetadata()
{
    auto known = std::tie(d->m_maxPeakBrightness, d->m_maxAverageBrightness, d->m_minBrightness);
    const auto now = std::tuple(d->m_handle->advertisedMaxPeakBrightness(), d->m_handle->advertisedMaxAverageBrightness(), d->m_handle->advertisedMinBrightness());
    if (known != now) {
        known = now;
        d->tellAll(&OutputDeviceV2InterfacePrivate::sendBrightnessMetadata);
    }
}

void OutputDeviceV2Interface::updateBrightnessOverrides()
{
    auto known = std::tie(d->m_maxPeakBrightnessOverride, d->m_maxAverageBrightnessOverride, d->m_minBrightnessOverride);
    const auto now = std::tuple(d->m_handle->maxPeakBrightnessOverride(), d->m_handle->maxAverageBrightnessOverride(), d->m_handle->minBrightnessOverride());
    if (known != now) {
        known = now;
        d->tellAll(&OutputDeviceV2InterfacePrivate::sendBrightnessOverrides);
    }
}

void OutputDeviceV2Interface::updateSdrGamutWideness()
{
    d->renew(d->m_sdrGamutWideness, d->m_handle->sdrGamutWideness(), &OutputDeviceV2InterfacePrivate::sendSdrGamutWideness);
}

static QtWaylandServer::kde_output_device_v2::color_profile_source kwinToWaylandColorProfileSource(BackendOutput::ColorProfileSource source)
{
    return static_cast<QtWaylandServer::kde_output_device_v2::color_profile_source>(source);
}

void OutputDeviceV2Interface::updateColorProfileSource()
{
    d->renew(d->m_colorProfile, kwinToWaylandColorProfileSource(d->m_handle->colorProfileSource()), &OutputDeviceV2InterfacePrivate::sendColorProfileSource);
}

void OutputDeviceV2Interface::updateBrightness()
{
    d->renew(d->m_brightness, uint32_t(std::round(d->m_handle->brightnessSetting() * 10'000)), &OutputDeviceV2InterfacePrivate::sendBrightness);
}

void OutputDeviceV2Interface::updateColorPowerTradeoff()
{
    d->renew(d->m_powerColorTradeoff, static_cast<QtWaylandServer::kde_output_device_v2::color_power_tradeoff>(d->m_handle->colorPowerTradeoff()), &OutputDeviceV2InterfacePrivate::sendColorPowerTradeoff);
}

void OutputDeviceV2Interface::updateDimming()
{
    d->renew(d->m_dimming, uint32_t(std::round(d->m_handle->dimming() * 10'000)), &OutputDeviceV2InterfacePrivate::sendDimming);
}

void OutputDeviceV2Interface::updateReplicationSource()
{
    d->renew(d->m_replicationSource, d->m_handle->replicationSource(), &OutputDeviceV2InterfacePrivate::sendReplicationSource);
}

void OutputDeviceV2Interface::updateMaxBpc()
{
    auto known = std::tie(d->m_maxBpc, d->m_maxBpcRange, d->m_automaticMaxBitsPerColorLimit);
    const auto now = std::tuple(d->m_handle->maxBitsPerColor(), d->m_handle->bitsPerColorRange(), d->m_handle->automaticMaxBitsPerColorLimit());
    if (known != now) {
        known = now;
        d->tellAll(&OutputDeviceV2InterfacePrivate::sendMaxBpc);
    }
}

void OutputDeviceV2Interface::updateDdcCiAllowed()
{
    d->renew(d->m_ddcCiAllowed, d->m_handle->allowDdcCi(), &OutputDeviceV2InterfacePrivate::sendDdcCiAllowed);
}

void OutputDeviceV2Interface::updateEdrPolicy()
{
    d->renew(d->m_edrPolicy, d->m_handle->edrPolicy(), &OutputDeviceV2InterfacePrivate::sendEdrPolicy);
}

void OutputDeviceV2Interface::updateSharpness()
{
    d->renew(d->m_sharpness, uint32_t(std::round(d->m_handle->sharpnessSetting() * 10'000)), &OutputDeviceV2InterfacePrivate::sendSharpness);
}

void OutputDeviceV2Interface::updatePriority()
{
    d->renew(d->m_priority, d->m_handle->priority(), &OutputDeviceV2InterfacePrivate::sendPriority);
}

void OutputDeviceV2Interface::updateAutoBrightness()
{
    d->renew(d->m_autoBrightness, d->m_handle->automaticBrightness(), &OutputDeviceV2InterfacePrivate::sendAutoBrightness);
}

void OutputDeviceV2Interface::updateHdrIccProfilePath()
{
    d->renew(d->m_hdrIccProfilePath, d->m_handle->hdrIccProfilePath(), &OutputDeviceV2InterfacePrivate::sendHdrIccProfilePath);
}

void OutputDeviceV2Interface::updateHdrColorProfileSource()
{
    d->renew(d->m_hdrColorProfile, kwinToWaylandColorProfileSource(d->m_handle->hdrColorProfileSource()), &OutputDeviceV2InterfacePrivate::sendHdrColorProfileSource);
}

void OutputDeviceV2Interface::updateAbmLevel()
{
    d->renew(d->m_abmLevel, d->m_handle->abmLevel(), &OutputDeviceV2InterfacePrivate::sendAbmLevel);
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
