/*
    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2015 Sebastian Kügler <sebas@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "outputmanagement_v2.h"
#include "core/iccprofile.h"
#include "core/outputbackend.h"
#include "core/outputconfiguration.h"
#include "display.h"
#include "facet/outputs.h"
#include "main.h"
#include "outputdevice_v2.h"
#include "utils/common.h"
#include "utils/resource.h"
#include "workspace.h"

#include "qwayland-server-kde-output-management-v2.h"

#include <KLocalizedString>
#include <QFileInfo>
#include <cmath>
#include <optional>

namespace KWin
{

static const quint32 s_version = 22;

class OutputManagementV2InterfacePrivate : public QtWaylandServer::kde_output_management_v2
{
public:
    OutputManagementV2InterfacePrivate(Display *display);

protected:
    void kde_output_management_v2_create_configuration(Resource *resource, uint32_t id) override;
    void kde_output_management_v2_create_mode_list(Resource *resource, uint32_t id) override;
};

class OutputConfigurationV2Interface : public QObject, QtWaylandServer::kde_output_configuration_v2
{
    Q_OBJECT

public:
    explicit OutputConfigurationV2Interface(wl_resource *resource);

    bool applied = false;
    bool invalid = false;
    OutputConfiguration config;
    QString failureReason;

protected:
    void kde_output_configuration_v2_enable(Resource *resource, wl_resource *outputdevice, int32_t enable) override;
    void kde_output_configuration_v2_mode(Resource *resource, struct ::wl_resource *outputdevice, struct ::wl_resource *mode) override;
    void kde_output_configuration_v2_transform(Resource *resource, wl_resource *outputdevice, int32_t transform) override;
    void kde_output_configuration_v2_position(Resource *resource, wl_resource *outputdevice, int32_t x, int32_t y) override;
    void kde_output_configuration_v2_scale(Resource *resource, wl_resource *outputdevice, wl_fixed_t scale) override;
    void kde_output_configuration_v2_apply(Resource *resource) override;
    void kde_output_configuration_v2_destroy(Resource *resource) override;
    void kde_output_configuration_v2_destroy_resource(Resource *resource) override;
    void kde_output_configuration_v2_overscan(Resource *resource, wl_resource *outputdevice, uint32_t overscan) override;
    void kde_output_configuration_v2_set_vrr_policy(Resource *resource, struct ::wl_resource *outputdevice, uint32_t policy) override;
    void kde_output_configuration_v2_set_rgb_range(Resource *resource, wl_resource *outputdevice, uint32_t rgbRange) override;
    void kde_output_configuration_v2_set_primary_output(Resource *resource, struct ::wl_resource *output) override;
    void kde_output_configuration_v2_set_priority(Resource *resource, wl_resource *output, uint32_t priority) override;
    void kde_output_configuration_v2_set_high_dynamic_range(Resource *resource, wl_resource *outputdevice, uint32_t enable_hdr) override;
    void kde_output_configuration_v2_set_sdr_brightness(Resource *resource, wl_resource *outputdevice, uint32_t sdr_brightness) override;
    void kde_output_configuration_v2_set_wide_color_gamut(Resource *resource, wl_resource *outputdevice, uint32_t enable_wcg) override;
    void kde_output_configuration_v2_set_auto_rotate_policy(Resource *resource, wl_resource *outputdevice, uint32_t auto_rotation_policy) override;
    void kde_output_configuration_v2_set_icc_profile_path(Resource *resource, wl_resource *outputdevice, const QString &profile_path) override;
    void kde_output_configuration_v2_set_brightness_overrides(Resource *resource, wl_resource *outputdevice, int32_t max_peak_brightness, int32_t max_average_brightness, int32_t min_brightness) override;
    void kde_output_configuration_v2_set_sdr_gamut_wideness(Resource *resource, wl_resource *outputdevice, uint32_t gamut_wideness) override;
    void kde_output_configuration_v2_set_color_profile_source(Resource *resource, wl_resource *outputdevice, uint32_t source) override;
    void kde_output_configuration_v2_set_brightness(Resource *resource, wl_resource *outputdevice, uint32_t brightness) override;
    void kde_output_configuration_v2_set_color_power_tradeoff(Resource *resource, wl_resource *outputdevice, uint32_t preference) override;
    void kde_output_configuration_v2_set_dimming(Resource *resource, ::wl_resource *outputdevice, uint32_t multiplier) override;
    void kde_output_configuration_v2_set_replication_source(Resource *resource, struct ::wl_resource *outputdevice, const QString &source) override;
    void kde_output_configuration_v2_set_ddc_ci_allowed(Resource *resource, ::wl_resource *outputdevice, uint32_t allow_ddc_ci) override;
    void kde_output_configuration_v2_set_max_bits_per_color(Resource *resource, struct ::wl_resource *outputdevice, uint32_t max_bpc) override;
    void kde_output_configuration_v2_set_edr_policy(Resource *resource, struct ::wl_resource *outputdevice, uint32_t edrPolicy) override;
    void kde_output_configuration_v2_set_sharpness(Resource *resource, wl_resource *outputdevice, uint32_t sharpness) override;
    void kde_output_configuration_v2_set_custom_modes(Resource *resource, struct ::wl_resource *outputdevice, struct ::wl_resource *modes) override;
    void kde_output_configuration_v2_set_auto_brightness(Resource *resource, ::wl_resource *outputdevice, uint32_t enabled) override;
    void kde_output_configuration_v2_set_hdr_icc_profile_path(Resource *resource, ::wl_resource *outputdevice, const QString &profile_path) override;
    void kde_output_configuration_v2_set_hdr_color_profile_source(Resource *resource, ::wl_resource *outputdevice, uint32_t color_profile_source) override;
    void kde_output_configuration_v2_set_abm_level(Resource *resource, ::wl_resource *outputdevice, uint32_t level) override;

    void sendFailure(Resource *resource, const QString &reason);
    // What changes on this screen, or nothing if the screen is gone or the whole configuration doesn't count any more.
    OutputChangeSet *changes(wl_resource *outputdevice);
    // The same, but only for a value that there is.
    OutputChangeSet *changes(wl_resource *outputdevice, Facet::OutputSetting setting, uint32_t value);
    // Fills in a color profile and where it came from.
    void loadProfile(const QString &path, std::optional<QString> &knownPath, std::optional<std::shared_ptr<IccProfile>> &known);
};

class OutputModeListV2 : public QtWaylandServer::kde_mode_list_v2
{
public:
    explicit OutputModeListV2(wl_resource *resource);

    QList<OutputModeline> modes;

private:
    void kde_mode_list_v2_destroy_resource(Resource *resource) override;
    void kde_mode_list_v2_destroy(Resource *resource) override;
    void kde_mode_list_v2_add_mode(Resource *resource) override;
    void kde_mode_list_v2_set_resolution(Resource *resource, uint32_t width, uint32_t height) override;
    void kde_mode_list_v2_set_refresh_rate(Resource *resource, uint32_t rate) override;
    void kde_mode_list_v2_set_reduced_blanking(Resource *resource, uint32_t reduced) override;
    void kde_mode_list_v2_add_cvt(Resource *resource, uint32_t dot_clock, uint32_t hdisplay, uint32_t hsync_start, uint32_t hsync_end, uint32_t htotal, uint32_t hskew, uint32_t vdisplay, uint32_t vsync_start, uint32_t vsync_end, uint32_t vtotal, uint32_t vscan, uint32_t flags) override;

    std::optional<QSize> m_resolution;
    std::optional<uint32_t> m_refreshRate;
    bool m_reducedBlanking = false;
};

OutputManagementV2InterfacePrivate::OutputManagementV2InterfacePrivate(Display *display)
    : QtWaylandServer::kde_output_management_v2(*display, s_version)
{
}

void OutputManagementV2InterfacePrivate::kde_output_management_v2_create_configuration(Resource *resource, uint32_t id)
{
    wl_resource *config_resource = wl_resource_create(resource->client(), &kde_output_configuration_v2_interface, resource->version(), id);
    if (!config_resource) {
        wl_client_post_no_memory(resource->client());
        return;
    }
    new OutputConfigurationV2Interface(config_resource);
}

void OutputManagementV2InterfacePrivate::kde_output_management_v2_create_mode_list(Resource *resource, uint32_t id)
{
    new OutputModeListV2(wl_resource_create(resource->client(), &kde_mode_list_v2_interface, resource->version(), id));
}

OutputManagementV2Interface::OutputManagementV2Interface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new OutputManagementV2InterfacePrivate(display))
{
}

OutputManagementV2Interface::~OutputManagementV2Interface() = default;

OutputConfigurationV2Interface::OutputConfigurationV2Interface(wl_resource *resource)
    : QtWaylandServer::kde_output_configuration_v2(resource)
{
    const auto reject = [this]() {
        invalid = true;
    };
    connect(kwinApp()->outputBackend(), &OutputBackend::outputAdded, this, reject);
    connect(kwinApp()->outputBackend(), &OutputBackend::outputRemoved, this, reject);
}

OutputChangeSet *OutputConfigurationV2Interface::changes(wl_resource *outputdevice)
{
    if (invalid) {
        return nullptr;
    }
    OutputDeviceV2Interface *output = OutputDeviceV2Interface::get(outputdevice);
    return output ? config.changeSet(output->handle()).get() : nullptr;
}

OutputChangeSet *OutputConfigurationV2Interface::changes(wl_resource *outputdevice, Facet::OutputSetting setting, uint32_t value)
{
    if (invalid) {
        return nullptr;
    }
    if (!Facet::facet_outputs_allows(setting, value)) {
        qCWarning(KWIN_CORE) << "Invalid number" << value << "requested for the output setting" << uint32_t(setting);
        return nullptr;
    }
    return changes(outputdevice);
}

void OutputConfigurationV2Interface::loadProfile(const QString &path, std::optional<QString> &knownPath, std::optional<std::shared_ptr<IccProfile>> &known)
{
    knownPath = path;
    // Opening a pipe would wait for its other end, and the whole desktop with it.
    if (const QFileInfo file(path); file.exists() && !file.isFile()) {
        failureReason = i18n("Failed to open ICC profile \"%1\"", path);
        return;
    }
    if (auto profile = IccProfile::load(path)) {
        known = std::move(profile.value());
    } else {
        failureReason = profile.error();
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_enable(Resource *resource, wl_resource *outputdevice, int32_t enable)
{
    if (const auto set = changes(outputdevice)) {
        set->enabled = enable;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_mode(Resource *resource, wl_resource *outputdevice, wl_resource *modeResource)
{
    if (invalid) {
        return;
    }
    OutputDeviceV2Interface *output = OutputDeviceV2Interface::get(outputdevice);
    OutputDeviceModeV2Interface *mode = OutputDeviceModeV2Interface::get(modeResource);
    if (output && mode) {
        const auto change = config.changeSet(output->handle());
        const auto modePtr = mode->handle().lock();
        if (!modePtr) {
            invalid = true;
            return;
        }
        change->currentMode = modePtr->modeline();
        change->desiredMode = modePtr->modeline();
    } else {
        invalid = true;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_transform(Resource *resource, ::wl_resource *outputdevice, int32_t transform)
{
    if (const auto set = changes(outputdevice)) {
        set->transform = set->manualTransform = OutputTransform::Kind(Facet::facet_outputs_transform(transform));
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_position(Resource *resource, ::wl_resource *outputdevice, int32_t x, int32_t y)
{
    if (const auto set = changes(outputdevice)) {
        set->pos = QPoint(x, y);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_scale(Resource *resource, ::wl_resource *outputdevice, wl_fixed_t scale)
{
    if (invalid) {
        return;
    }
    const double setting = Facet::facet_outputs_scale(wl_fixed_to_double(scale));
    if (setting == 0) {
        qCWarning(KWIN_CORE) << "Requested to scale output device to" << wl_fixed_to_double(scale) << ", but I can't do that.";
        return;
    }
    if (const auto set = changes(outputdevice)) {
        set->scaleSetting = setting;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_overscan(Resource *resource, ::wl_resource *outputdevice, uint32_t overscan)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::Overscan, overscan)) {
        set->overscan = overscan;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_vrr_policy(Resource *resource, ::wl_resource *outputdevice, uint32_t policy)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::AdaptiveSync, policy)) {
        set->vrrPolicy = VrrPolicy(policy);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_rgb_range(Resource *resource, ::wl_resource *outputdevice, uint32_t rgbRange)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::RgbRange, rgbRange)) {
        set->rgbRange = BackendOutput::RgbRange(rgbRange);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_primary_output(Resource *resource, struct ::wl_resource *output)
{
    // intentionally ignored
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_priority(Resource *resource, ::wl_resource *outputdevice, uint32_t priority)
{
    if (const auto set = changes(outputdevice)) {
        set->priority = priority;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_high_dynamic_range(Resource *resource, ::wl_resource *outputdevice, uint32_t enable_hdr)
{
    if (const auto set = changes(outputdevice)) {
        set->highDynamicRange = enable_hdr == 1;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_sdr_brightness(Resource *resource, ::wl_resource *outputdevice, uint32_t sdr_brightness)
{
    if (const auto set = changes(outputdevice)) {
        set->referenceLuminance = sdr_brightness;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_wide_color_gamut(Resource *resource, ::wl_resource *outputdevice, uint32_t enable_wcg)
{
    if (const auto set = changes(outputdevice)) {
        set->wideColorGamut = enable_wcg == 1;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_auto_rotate_policy(Resource *resource, ::wl_resource *outputdevice, uint32_t auto_rotation_policy)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::AutoRotation, auto_rotation_policy)) {
        set->autoRotationPolicy = BackendOutput::AutoRotationPolicy(auto_rotation_policy);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_icc_profile_path(Resource *resource, ::wl_resource *outputdevice, const QString &profile_path)
{
    if (const auto set = changes(outputdevice)) {
        loadProfile(profile_path, set->iccProfilePath, set->iccProfile);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_brightness_overrides(Resource *resource, ::wl_resource *outputdevice, int32_t max_peak_brightness, int32_t max_average_brightness, int32_t min_brightness)
{
    if (invalid) {
        return;
    }
    if (Facet::facet_outputs_brightness_is_wrong(max_peak_brightness)) {
        failureReason = QStringLiteral("Invalid peak brightness override requested");
        return;
    }
    if (Facet::facet_outputs_brightness_is_wrong(max_average_brightness)) {
        failureReason = QStringLiteral("Invalid max average brightness override requested");
        return;
    }
    if (const auto set = changes(outputdevice)) {
        const auto known = [](int32_t brightness, double unit) {
            return brightness == -1 ? std::nullopt : std::optional<double>(brightness / unit);
        };
        set->maxPeakBrightnessOverride = known(max_peak_brightness, 1);
        set->maxAverageBrightnessOverride = known(max_average_brightness, 1);
        set->minBrightnessOverride = known(min_brightness, 10'000);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_sdr_gamut_wideness(Resource *resource, ::wl_resource *outputdevice, uint32_t gamut_wideness)
{
    if (const auto set = changes(outputdevice)) {
        set->sdrGamutWideness = std::min(gamut_wideness / 10'000.0, 1.0);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_color_profile_source(Resource *resource, ::wl_resource *outputdevice, uint32_t source)
{
    if (const auto set = changes(outputdevice)) {
        set->colorProfileSource = BackendOutput::ColorProfileSource(Facet::facet_outputs_color_source(source));
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_brightness(Resource *resource, ::wl_resource *outputdevice, uint32_t brightness)
{
    if (const auto set = changes(outputdevice)) {
        set->brightness = std::min(brightness / 10'000.0, 1.0);
        set->brightnessReason = BackendOutput::BrightnessReason::ManualAdjustment;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_color_power_tradeoff(Resource *resource, ::wl_resource *outputdevice, uint32_t preference)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::ColorPowerTradeoff, preference)) {
        set->colorPowerTradeoff = BackendOutput::ColorPowerTradeoff(preference);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_dimming(Resource *resource, ::wl_resource *outputdevice, uint32_t multiplier)
{
    if (const auto set = changes(outputdevice)) {
        set->dimming = std::min(multiplier / 10'000.0, 1.0);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_replication_source(Resource *resource, ::wl_resource *outputdevice, const QString &source)
{
    if (const auto set = changes(outputdevice)) {
        set->replicationSource = source;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_ddc_ci_allowed(Resource *resource, ::wl_resource *outputdevice, uint32_t allow_ddc_ci)
{
    if (const auto set = changes(outputdevice)) {
        set->allowDdcCi = allow_ddc_ci;
        if (!allow_ddc_ci) {
            set->allowSdrSoftwareBrightness = true;
            set->brightnessDevice = nullptr;
        }
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_max_bits_per_color(Resource *resource, ::wl_resource *outputdevice, uint32_t max_bpc)
{
    if (const auto set = changes(outputdevice)) {
        set->maxBitsPerColor = max_bpc;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_edr_policy(Resource *resource, ::wl_resource *outputdevice, uint32_t edrPolicy)
{
    if (const auto set = changes(outputdevice, Facet::OutputSetting::Edr, edrPolicy)) {
        set->edrPolicy = BackendOutput::EdrPolicy(edrPolicy);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_sharpness(Resource *resource, ::wl_resource *outputdevice, uint32_t sharpness)
{
    if (const auto set = changes(outputdevice)) {
        set->sharpness = std::min(sharpness / 10'000.0, 1.0);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_custom_modes(Resource *resource, ::wl_resource *outputdevice, ::wl_resource *modes)
{
    if (resource->version() < KDE_MODE_LIST_V2_ADD_CVT_SINCE_VERSION) {
        failureReason = i18n("Setting custom modes with too old kde-output-management-v2 protocol versions is unsupported");
        return;
    }

    OutputDeviceV2Interface *output = OutputDeviceV2Interface::get(outputdevice);
    auto r = resource_cast<OutputModeListV2 *>(modes);
    if (invalid || !output || !r) {
        return;
    }
    config.changeSet(output->handle())->customModes = r->modes;
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_auto_brightness(Resource *resource, ::wl_resource *outputdevice, uint32_t enabled)
{
    if (const auto set = changes(outputdevice)) {
        set->automaticBrightness = bool(enabled);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_hdr_icc_profile_path(Resource *resource, ::wl_resource *outputdevice, const QString &profile_path)
{
    if (const auto set = changes(outputdevice)) {
        loadProfile(profile_path, set->hdrIccProfilePath, set->hdrIccProfile);
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_hdr_color_profile_source(Resource *resource, ::wl_resource *outputdevice, uint32_t source)
{
    if (const auto set = changes(outputdevice)) {
        set->hdrColorProfileSource = BackendOutput::ColorProfileSource(Facet::facet_outputs_color_source(source));
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_set_abm_level(Resource *resource, ::wl_resource *outputdevice, uint32_t level)
{
    if (invalid) {
        return;
    }
    if (!Facet::facet_outputs_allows(Facet::OutputSetting::PowerSaving, level)) {
        failureReason = i18n("abm level is larger than the maximum (4): %1", level);
        return;
    }
    if (const auto set = changes(outputdevice)) {
        set->abmLevel = level;
    }
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_destroy_resource(Resource *resource)
{
    delete this;
}

OutputModeListV2::OutputModeListV2(wl_resource *resource)
    : QtWaylandServer::kde_mode_list_v2(resource)
{
}

void OutputModeListV2::kde_mode_list_v2_destroy_resource(Resource *resource)
{
    delete this;
}

void OutputModeListV2::kde_mode_list_v2_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

// Modes count with 16 bits. With more than that it would become another one, which nobody has asked for.
static bool fits(std::initializer_list<uint32_t> numbers)
{
    return std::ranges::max(numbers) <= std::numeric_limits<uint16_t>::max();
}

void OutputModeListV2::kde_mode_list_v2_add_mode(Resource *resource)
{
    if (!m_resolution.has_value() || !m_refreshRate.has_value()) {
        wl_resource_post_error(resource->handle, error_missing_parameters, "Resolution or refresh rate were not set");
        return;
    }
    const auto mode = CvtModeline::generate(*m_resolution, *m_refreshRate, m_reducedBlanking);
    if (fits({uint32_t(m_resolution->width()), uint32_t(m_resolution->height())}) && mode.htotal >= mode.hdisplay && mode.vtotal >= mode.vdisplay) {
        modes.push_back(OutputModeline{mode, OutputModeline::Flag::Custom | OutputModeline::Flag::Generated});
    }
}

void OutputModeListV2::kde_mode_list_v2_set_resolution(Resource *resource, uint32_t width, uint32_t height)
{
    m_resolution = QSize(width, height);
}

void OutputModeListV2::kde_mode_list_v2_set_refresh_rate(Resource *resource, uint32_t rate)
{
    m_refreshRate = rate;
}

void OutputModeListV2::kde_mode_list_v2_set_reduced_blanking(Resource *resource, uint32_t reduced)
{
    m_reducedBlanking = reduced == 1;
}

void OutputModeListV2::kde_mode_list_v2_add_cvt(Resource *resource, uint32_t dot_clock, uint32_t hdisplay, uint32_t hsync_start, uint32_t hsync_end, uint32_t htotal, uint32_t hskew, uint32_t vdisplay, uint32_t vsync_start, uint32_t vsync_end, uint32_t vtotal, uint32_t vscan, uint32_t flags)
{
    if (!fits({hdisplay, hsync_start, hsync_end, htotal, hskew, vdisplay, vsync_start, vsync_end, vtotal, vscan})) {
        return;
    }
    modes.push_back(OutputModeline {
        CvtModeline {
            .clock = dot_clock,
            .hdisplay = uint16_t(hdisplay),
            .hsyncStart = uint16_t(hsync_start),
            .hsyncEnd = uint16_t(hsync_end),
            .htotal = uint16_t(htotal),
            .hskew = uint16_t(hskew),
            .vdisplay = uint16_t(vdisplay),
            .vsyncStart = uint16_t(vsync_start),
            .vsyncEnd = uint16_t(vsync_end),
            .vtotal = uint16_t(vtotal),
            .vscan = uint16_t(vscan),
            .flags = flags,
        },
        OutputModeline::Flag::Custom | OutputModeline::Flag::Generated,
    });
}

void OutputConfigurationV2Interface::sendFailure(Resource *resource, const QString &reason)
{
    if (resource->version() >= KDE_OUTPUT_CONFIGURATION_V2_FAILURE_REASON_SINCE_VERSION) {
        send_failure_reason(reason);
    }
    send_failed();
}

void OutputConfigurationV2Interface::kde_output_configuration_v2_apply(Resource *resource)
{
    if (applied) {
        wl_resource_post_error(resource->handle, error_already_applied, "an output configuration can be applied only once");
        return;
    }

    applied = true;
    if (invalid) {
        sendFailure(resource, i18n("One of the relevant outputs is no longer available"));
        return;
    }
    if (!failureReason.isEmpty()) {
        sendFailure(resource, failureReason);
        return;
    }

    const auto allOutputs = kwinApp()->outputBackend()->outputs();
    std::vector<Facet::OutputWish> wishes(allOutputs.size());
    for (int i = 0; i < allOutputs.size(); ++i) {
        BackendOutput *output = allOutputs[i];
        Facet::OutputWish &wish = wishes[i];
        wish.enabled = output->isEnabled();
        const auto set = config.constChangeSet(output);
        if (!set) {
            continue;
        }
        wish.enabled = set->enabled.value_or(wish.enabled);
        wish.mirrorsItself = set->replicationSource == output->uuid();
        const auto modes = set->customModes.value_or(QList<OutputModeline>());
        for (const auto &mode : modes) {
            if (wish.mode == Facet::OutputFault::None) {
                wish.mode = Facet::facet_outputs_mode_fault(mode.size().width(), mode.size().height(), mode.refreshRate());
            }
        }
        wish.moved = set->pos.has_value();
        wish.x = set->pos.value_or(QPoint()).x();
        wish.y = set->pos.value_or(QPoint()).y();
    }
    if (const auto [fault, screen] = Facet::facet_outputs_check(wishes.data(), wishes.size()); fault != Facet::OutputFault::None) {
        const QString name = allOutputs.isEmpty() ? QString() : allOutputs[screen]->name();
        const auto position = [&](const KLocalizedString &words) {
            return words.subs(name).subs(wishes[screen].x).subs(wishes[screen].y).toString();
        };
        switch (fault) {
        case Facet::OutputFault::None: break;
        case Facet::OutputFault::AllDisabled: sendFailure(resource, i18n("Disabling all outputs through configuration changes is not allowed")); break;
        case Facet::OutputFault::MirrorsItself: sendFailure(resource, i18n("%1 cannot mirror itself", name)); break;
        case Facet::OutputFault::EmptyMode: sendFailure(resource, i18n("Cannot add a custom mode with an empty size")); break;
        case Facet::OutputFault::ModeWithoutRefresh: sendFailure(resource, i18n("Cannot add a custom mode with a refresh rate of zero Hz")); break;
        case Facet::OutputFault::TooNegative: sendFailure(resource, position(ki18n("Position of output %1 is way too negative (%2, %3)"))); break;
        case Facet::OutputFault::Negative: sendFailure(resource, position(ki18n("Position of enabled output %1 is negative (%2, %3)"))); break;
        case Facet::OutputFault::TooLarge: sendFailure(resource, position(ki18n("Position of output %1 is way too large (%2, %3)"))); break;
        }
        return;
    }

    config.source = OutputConfiguration::Source::User;
    const auto result = workspace()->applyOutputConfiguration(config);
    if (result) {
        send_applied();
        return;
    }
    switch (result.error().code) {
    case OutputErrorCode::NotActive:
        sendFailure(resource, i18n("The session is not active"));
        return;
    case OutputErrorCode::NotEnoughCrtcs:
        sendFailure(resource, i18n("More displays are enabled than are supported by the graphics card."));
        return;
    default:
        sendFailure(resource, i18n("The driver rejected the output configuration: %s", qPrintable(result.error().message)));
        return;
    }
}

}
#include "outputmanagement_v2.moc"

#include "moc_outputmanagement_v2.cpp"
