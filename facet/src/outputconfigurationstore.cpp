/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "outputconfigurationstore.h"
#include "core/iccprofile.h"
#include "core/inputdevice.h"
#include "core/outputbackend.h"
#include "core/outputconfiguration.h"
#include "facet/displays.h"
#include "facet/displaystore.h"
#include "input.h"
#include "input_event.h"
#include "kscreenintegration.h"
#include "outputconfiglogging.h"
#include "utils/orientationsensor.h"
#include "workspace.h"

#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QUuid>
#include <ranges>
#include <span>

namespace KWin
{

// rust/displays/src/file.rs has a word for each of these numbers, and modes.rs the flags.
static_assert(OutputTransform::Rotate90 == 1 && OutputTransform::FlipX == 4 && OutputTransform::FlipX270 == 7);
static_assert(int(BackendOutput::RgbRange::Limited) == 2 && int(VrrPolicy::Automatic) == 2 && int(BackendOutput::AutoRotationPolicy::Always) == 2);
static_assert(int(BackendOutput::ColorProfileSource::EDID) == 2 && int(BackendOutput::ColorPowerTradeoff::PreferAccuracy) == 1 && int(BackendOutput::EdrPolicy::Always) == 1);
static_assert(uint(OutputModeline::Flag::Custom) == 8 && uint(OutputModeline::Flag::ReducedBlanking) == 16);

static Facet::Modeline toRust(const OutputModeline &mode)
{
    const QSize size = mode.size();
    const auto timings = mode.cvt();
    return {size.width(), size.height(), mode.refreshRate(), uint32_t(mode.flags()), timings.has_value(), timings.value_or(CvtModeline{})};
}

static OutputModeline fromRust(const Facet::Modeline &mode)
{
    const auto flags = OutputModeline::Flags(mode.flags);
    return mode.exact ? OutputModeline(mode.timings, flags) : OutputModeline(QSize(mode.width, mode.height), mode.refresh, flags);
}

static Facet::Maybe<Facet::Modeline> toRust(const std::optional<OutputModeline> &mode)
{
    return mode.transform([](const OutputModeline &mode) {
        return toRust(mode);
    });
}

static Facet::Many<char16_t> toRust(const QString &text)
{
    return {reinterpret_cast<const char16_t *>(text.constData()), size_t(text.size()), true};
}

static Facet::Many<char16_t> toRust(const std::optional<QString> &text)
{
    return text ? toRust(*text) : Facet::Many<char16_t>{};
}

template<typename T>
static Facet::Many<T> toRust(const QList<T> &list)
{
    return {list.constData(), size_t(list.size()), true};
}

static std::optional<QString> fromRust(const Facet::Many<char16_t> &text)
{
    return text.known ? std::optional(QString(reinterpret_cast<const QChar *>(text.data), text.len)) : std::nullopt;
}

static void newUuid(char16_t *letters)
{
    const QString uuid = QUuid::createUuid().toString(QUuid::StringFormat::WithoutBraces);
    std::copy_n(uuid.utf16(), 36, letters);
}

/**
 * The displays the way that Rust sees them, and everything that this points to.
 */
class ConnectedDisplays
{
public:
    explicit ConnectedDisplays(const QList<BackendOutput *> &outputs)
    {
        m_kept.reserve(outputs.size());
        for (BackendOutput *output : outputs) {
            const auto &edid = output->edid();
            Kept &kept = m_kept.emplace_back(edid.identifier(), edid.hash(), output->mstPath(), output->name());
            const auto modes = output->modes();
            kept.modes.reserve(modes.size());
            for (const auto &mode : modes) {
                kept.modes.append(Facet::Offered{toRust(mode->modeline()), mode->isRemoved()});
            }
            const QSize size = output->physicalSize();
            const QSize native = edid.likelyNativeResolution().value_or(QSize(0, 0));
            m_displays.push_back({
                .edid = toRust(kept.edid),
                .hash = toRust(kept.hash),
                .path = toRust(kept.mstPath),
                .connector = toRust(kept.connector),
                .modes = toRust(kept.modes),
                .scale = output->scale(),
                .averageBrightness = output->maxAverageBrightnessOverride().value_or(output->advertisedMaxAverageBrightness().value_or(200)),
                .size = {size.width(), size.height()},
                .native = {native.width(), native.height()},
                .panel = uint32_t(output->panelOrientation().kind()),
                .relevant = !output->isNonDesktop() && !output->isPlaceholder(),
                .internal = output->isInternal(),
                .canBeOff = output->capabilities().testFlag(BackendOutput::Capability::Disable),
                .dimsByItself = output->brightnessDevice() != nullptr,
                .brokenDdc = output->isDdcCiKnownBroken(),
            });
        }
    }

    const Facet::ConnectedDisplay *data() const
    {
        return m_displays.data();
    }

    size_t size() const
    {
        return m_displays.size();
    }

private:
    struct Kept
    {
        QString edid;
        QString hash;
        QString mstPath;
        QString connector;
        QList<Facet::Offered> modes;
    };
    std::vector<Kept> m_kept;
    std::vector<Facet::ConnectedDisplay> m_displays;
};

OutputConfigurationStore::OutputConfigurationStore()
    : m_store(Facet::facet_displays_new(), Facet::facet_displays_free)
{
    load();
}

OutputConfigurationStore::~OutputConfigurationStore()
{
    save();
}

void OutputConfigurationStore::clear()
{
    Facet::facet_displays_clear(m_store.get());
}

static QList<BackendOutput *> relevantOutputs(const QList<BackendOutput *> &outputs)
{
    return outputs | std::views::filter([](BackendOutput *output) {
        return !output->isNonDesktop() && !output->isPlaceholder();
    }) | std::ranges::to<QList>();
}

/**
 * What KScreen has written before Plasma 6
 */
static std::vector<Facet::DisplayHint> kscreenHints(const QList<BackendOutput *> &outputs, bool isLidClosed)
{
    std::vector<Facet::DisplayHint> hints(outputs.size());
    if (const auto config = KScreenIntegration::readOutputConfig(relevantOutputs(outputs), isLidClosed)) {
        for (int i = 0; i < outputs.size(); ++i) {
            if (const auto changeset = config->constChangeSet(outputs[i])) {
                hints[i] = {
                    .enabled = changeset->enabled,
                    .mode = toRust(changeset->currentMode),
                    .transform = changeset->transform.transform(&OutputTransform::kind),
                    .overscan = changeset->overscan,
                    .rgbRange = changeset->rgbRange,
                    .adaptiveSync = changeset->vrrPolicy,
                };
            }
        }
    }
    return hints;
}

static OutputChangeSet toChangeSet(const Facet::WantedDisplay &wanted)
{
    const auto &[state, mode, display, isNew] = wanted;
    const Facet::DisplayValues &values = state.values;
    const auto toMode = [](const Facet::Modeline &mode) {
        return fromRust(mode);
    };
    const auto transform = [](const Facet::Maybe<uint32_t> &transform) {
        return transform.as<OutputTransform::Kind>();
    };
    OutputChangeSet changeset{
        .currentMode = fromRust(mode),
        .desiredMode = values.mode.as().transform(toMode),
        .enabled = state.enabled,
        .pos = QPoint(state.position[0], state.position[1]),
        .scaleSetting = values.scale.as(),
        .transform = transform(values.transform),
        .manualTransform = transform(values.manualTransform),
        .overscan = values.overscan.as(),
        .rgbRange = values.rgbRange.as<BackendOutput::RgbRange>(),
        .vrrPolicy = values.adaptiveSync.as<VrrPolicy>(),
        .highDynamicRange = values.highDynamicRange.as(),
        .referenceLuminance = values.referenceLuminance.as(),
        .wideColorGamut = values.wideGamut.as(),
        .autoRotationPolicy = values.autoRotation.as<BackendOutput::AutoRotationPolicy>(),
        .colorProfileSource = values.colorSource.as<BackendOutput::ColorProfileSource>(),
        .hdrColorProfileSource = values.hdrColorSource.as<BackendOutput::ColorProfileSource>(),
        .brightness = values.brightness.as(),
        .allowSdrSoftwareBrightness = values.softwareBrightness.as(),
        .colorPowerTradeoff = values.colorPower.as<BackendOutput::ColorPowerTradeoff>(),
        .uuid = fromRust(state.uuid),
        .detectedDdcCi = values.detectedDdc.as(),
        .allowDdcCi = values.allowDdc.as(),
        .maxBitsPerColor = values.maxBits.as(),
        .edrPolicy = values.extendedRange.as<BackendOutput::EdrPolicy>(),
        .sharpness = values.sharpness.as(),
        .priority = state.priority,
        .automaticBrightness = values.automaticBrightness.as(),
        .abmLevel = values.backlightSaving.as(),
    };
    if (state.customModes.known) {
        changeset.customModes = std::span(state.customModes.data, state.customModes.len) | std::views::transform(toMode) | std::ranges::to<QList>();
    }
    if (state.curve.known) {
        QJsonArray points;
        for (const auto &[light, brightness] : std::span(state.curve.data, state.curve.len)) {
            points.append(QJsonArray{light, brightness});
        }
        changeset.autoBrightnessCurve = AutoBrightnessCurve::fromArray(points);
    }
    if (!isNew) {
        const auto profile = [](const std::optional<QString> &path) {
            return path ? IccProfile::load(*path).value_or(nullptr) : nullptr;
        };
        changeset.scale = changeset.scaleSetting;
        changeset.iccProfilePath = fromRust(state.profile);
        changeset.iccProfile = profile(changeset.iccProfilePath);
        changeset.hdrIccProfilePath = fromRust(state.hdrProfile);
        changeset.hdrIccProfile = profile(changeset.hdrIccProfilePath);
        changeset.maxPeakBrightnessOverride = values.maxPeakBrightness.as();
        changeset.maxAverageBrightnessOverride = values.maxAverageBrightness.as();
        changeset.minBrightnessOverride = values.minBrightness.as();
        changeset.sdrGamutWideness = values.gamutWideness.as();
        changeset.replicationSource = fromRust(state.source);
    }
    return changeset;
}

std::optional<std::pair<OutputConfiguration, OutputConfigurationStore::ConfigType>> OutputConfigurationStore::queryConfig(const QList<BackendOutput *> &outputs, bool isLidClosed, AccelerometerOrientation orientation, bool isTabletMode)
{
    const ConnectedDisplays displays(outputs);
    const auto answer = Facet::facet_displays_query(m_store.get(), displays.data(), displays.size(), isLidClosed, newUuid);
    if (answer == Facet::DisplayAnswer::NoDisplays) {
        return std::nullopt;
    }
    const QList<BackendOutput *> relevant = relevantOutputs(outputs);
    if (answer == Facet::DisplayAnswer::New) {
        qCDebug(KWIN_OUTPUT_CONFIG, "Generating new config for %lld outputs", relevant.size());
        const bool hasLaptopLid = std::ranges::any_of(relevant, &BackendOutput::isInternal) && std::ranges::any_of(input()->devices(), &InputDevice::isLidSwitch);
        Facet::facet_displays_invent(m_store.get(), displays.data(), displays.size(), kscreenHints(outputs, isLidClosed).data(), isLidClosed, hasLaptopLid);
    }
    OutputConfiguration config;
    Facet::WantedDisplay wanted{};
    for (size_t i = 0; Facet::facet_displays_wanted(m_store.get(), i, wanted); ++i) {
        *config.changeSet(outputs[wanted.display]) = toChangeSet(wanted);
    }
    applyOrientationReading(config, relevant, orientation, isTabletMode);
    applyMirroring(config, relevant);
    return std::make_pair(config, answer == Facet::DisplayAnswer::Known ? ConfigType::Preexisting : ConfigType::Generated);
}

void OutputConfigurationStore::applyOrientationReading(OutputConfiguration &config, const QList<BackendOutput *> &outputs, AccelerometerOrientation orientation, bool isTabletMode)
{
    const auto output = std::find_if(outputs.begin(), outputs.end(), [&config](BackendOutput *output) {
        return output->isInternal() && config.changeSet(output)->enabled.value_or(output->isEnabled());
    });
    if (output == outputs.end()) {
        return;
    }
    // TODO move other outputs to matching positions
    const auto changeset = config.changeSet(*output);
    if (!isAutoRotateActive(outputs, isTabletMode)) {
        changeset->transform = changeset->manualTransform;
        return;
    }
    // NOTE that udev "corrects" orientation sensors to match the panel orientation,
    // the sensor values we get are already relative to the display, not the device.
    switch (orientation) {
    case AccelerometerOrientation::TopUp:
        changeset->transform = OutputTransform::Kind::Normal;
        return;
    case AccelerometerOrientation::TopDown:
        changeset->transform = OutputTransform::Kind::Rotate180;
        return;
    case AccelerometerOrientation::LeftUp:
        changeset->transform = OutputTransform::Kind::Rotate90;
        return;
    case AccelerometerOrientation::RightUp:
        changeset->transform = OutputTransform::Kind::Rotate270;
        return;
    case AccelerometerOrientation::FaceUp:
    case AccelerometerOrientation::FaceDown:
        return;
    case AccelerometerOrientation::Undefined:
        changeset->transform = changeset->manualTransform;
        return;
    }
}

static QSize calculatePixelSize(OutputChangeSet *change, BackendOutput *output)
{
    const QSize modeSize = change->currentMode.transform([](const auto &modeline) {
        return modeline.size();
    }).value_or(output->modeSize());
    const auto transform = change->transform.value_or(output->transform());
    return transform.map(modeSize);
}

void OutputConfigurationStore::applyMirroring(OutputConfiguration &config, const QList<BackendOutput *> &outputs)
{
    const auto enabledOutputs = outputs | std::views::filter([&config](BackendOutput *output) {
        return config.changeSet(output)->enabled.value_or(output->isEnabled());
    }) | std::ranges::to<QList>();
    for (BackendOutput *output : enabledOutputs) {
        auto cfg = config.changeSet(output);
        const auto srcIt = std::ranges::find_if(enabledOutputs, [&cfg, &config, output](BackendOutput *other) {
            if (output == other) {
                return false;
            }
            const QString source = cfg->replicationSource.value_or(output->replicationSource());
            if (source.isEmpty()) {
                return false;
            }
            const QString uuid = config.changeSet(other)->uuid.value_or(other->uuid());
            return source == uuid;
        });
        if (srcIt == enabledOutputs.end()) {
            // not mirroring anything
            cfg->scale = cfg->scaleSetting.value_or(output->scaleSetting());
            cfg->deviceOffset = QPoint();
            continue;
        }
        // mirroring -> adjust scale and offset
        BackendOutput *source = *srcIt;
        const auto srcConfig = config.changeSet(source);
        const QSize srcPixelSize = calculatePixelSize(srcConfig.get(), source);
        const double srcScale = config.changeSet(source)->scaleSetting.value_or(source->scaleSetting());
        const QSize dstPixelSize = calculatePixelSize(cfg.get(), output);
        int x, y;
        cfg->scale = Facet::facet_display_mirror(srcPixelSize.width(), srcPixelSize.height(), srcScale, dstPixelSize.width(), dstPixelSize.height(), x, y);
        cfg->deviceOffset = QPoint(x, y);
    }
}

void OutputConfigurationStore::storeConfig(const QList<BackendOutput *> &allOutputs, bool isLidClosed)
{
    struct Kept
    {
        QString profile;
        QString hdrProfile;
        QString source;
        QList<Facet::Modeline> customModes;
        QList<Facet::CurvePoint> curve;
    };
    const ConnectedDisplays displays(allOutputs);
    std::vector<Facet::DisplayState> states(allOutputs.size());
    std::vector<Kept> all(allOutputs.size());
    for (int i = 0; i < allOutputs.size(); ++i) {
        const BackendOutput *output = allOutputs[i];
        if (output->isNonDesktop() || output->isPlaceholder()) {
            continue;
        }
        Kept &kept = all[i];
        kept = {output->iccProfilePath(), output->hdrIccProfilePath(), output->replicationSource()};
        for (const OutputModeline &mode : output->customModes()) {
            kept.customModes.append(toRust(mode));
        }
        for (const auto &point : output->autoBrightnessCurve().toArray()) {
            kept.curve.append({point[0].toDouble(), point[1].toDouble()});
        }
        OutputModeline modeline = output->desiredMode();
        if (modeline.isEmpty()) {
            modeline = output->currentMode()->modeline();
        }
        states[i] = {
            .values = {
                .mode = toRust(modeline),
                .scale = output->scaleSetting(),
                .transform = output->transform().kind(),
                .manualTransform = output->manualTransform().kind(),
                .overscan = output->overscan(),
                .rgbRange = output->rgbRange(),
                .adaptiveSync = output->vrrPolicy(),
                .highDynamicRange = output->highDynamicRange(),
                .referenceLuminance = output->referenceLuminance(),
                .wideGamut = output->wideColorGamut(),
                .autoRotation = output->autoRotationPolicy(),
                .colorSource = output->colorProfileSource(),
                .hdrColorSource = output->hdrColorProfileSource(),
                .maxPeakBrightness = output->maxPeakBrightnessOverride(),
                .maxAverageBrightness = output->maxAverageBrightnessOverride(),
                .minBrightness = output->minBrightnessOverride(),
                .gamutWideness = output->sdrGamutWideness(),
                .brightness = output->brightnessSetting(),
                .softwareBrightness = output->allowSdrSoftwareBrightness(),
                .colorPower = output->colorPowerTradeoff(),
                .detectedDdc = output->detectedDdcCi(),
                .allowDdc = output->allowDdcCi(),
                .maxBits = output->maxBitsPerColor(),
                .extendedRange = output->edrPolicy(),
                .sharpness = output->sharpnessSetting(),
                .automaticBrightness = output->automaticBrightness(),
                .backlightSaving = output->abmLevel(),
            },
            .profile = toRust(kept.profile),
            .hdrProfile = toRust(kept.hdrProfile),
            .source = toRust(kept.source),
            .customModes = toRust(kept.customModes),
            .curve = toRust(kept.curve),
            .position = {output->position().x(), output->position().y()},
            .priority = int(output->priority()),
            .enabled = output->isEnabled(),
        };
    }
    if (Facet::facet_displays_remember(m_store.get(), displays.data(), states.data(), states.size(), isLidClosed, newUuid)) {
        save();
    }
}

void OutputConfigurationStore::load()
{
    const QString jsonPath = QStandardPaths::locate(QStandardPaths::ConfigLocation, QStringLiteral("kwinoutputconfig.json"));
    if (jsonPath.isEmpty()) {
        return;
    }

    QFile f(jsonPath);
    if (!f.open(QIODevice::ReadOnly)) {
        qCWarning(KWIN_OUTPUT_CONFIG) << "Could not open file" << jsonPath;
        return;
    }
    const QByteArray data = f.readAll();
    const auto timings = [](int width, int height, uint32_t refresh, bool reduced, CvtModeline &timings) {
        timings = CvtModeline::generate(QSize(width, height), refresh, reduced);
    };
    const auto complain = [](const char *text, size_t len) {
        qCWarning(KWIN_OUTPUT_CONFIG, "%.*s", int(len), text);
    };
    if (!Facet::facet_displays_load(m_store.get(), data.constData(), data.size(), timings, complain)) {
        qCWarning(KWIN_OUTPUT_CONFIG) << "Failed to parse" << jsonPath;
    }
}

void OutputConfigurationStore::save()
{
    const QString folderPath = QStandardPaths::writableLocation(QStandardPaths::ConfigLocation);
    if (!QDir().mkpath(folderPath)) {
        qCWarning(KWIN_OUTPUT_CONFIG, "Couldn't create config folder for %s", qPrintable(folderPath));
        return;
    }
    const QString path = folderPath + "/kwinoutputconfig.json";
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly)) {
        qCWarning(KWIN_OUTPUT_CONFIG, "Couldn't open output config file %s", qPrintable(path));
        return;
    }
    Facet::facet_displays_save(m_store.get(), &f, [](void *file, const char *data, size_t len) {
        static_cast<QFile *>(file)->write(data, len);
    });
    f.flush();
}

bool OutputConfigurationStore::isAutoRotateActive(const QList<BackendOutput *> &outputs, bool isTabletMode) const
{
    const auto internalIt = std::find_if(outputs.begin(), outputs.end(), [](BackendOutput *output) {
        return output->isInternal() && output->isEnabled();
    });
    if (internalIt == outputs.end()) {
        return false;
    }
    BackendOutput *internal = *internalIt;
    // if output is not on, disable auto-rotate
    if (internal->dpmsMode() != BackendOutput::DpmsMode::On) {
        return false;
    }
    switch (internal->autoRotationPolicy()) {
    case BackendOutput::AutoRotationPolicy::Never:
        return false;
    case BackendOutput::AutoRotationPolicy::InTabletMode:
        return isTabletMode;
    case BackendOutput::AutoRotationPolicy::Always:
        return true;
    }
    Q_UNREACHABLE();
}

bool OutputConfigurationStore::isAutoBrightnessActive(const QList<BackendOutput *> &outputs) const
{
    return std::ranges::any_of(outputs, [](BackendOutput *output) {
        return output->isEnabled()
            && output->automaticBrightness()
            && output->dpmsMode() == BackendOutput::DpmsMode::On;
    });
}

}
