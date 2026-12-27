// Stand-ins for everything around DrmOutput. monitor.cpp includes this twice, once around KWin's original code and once
// around ours.
class DrmGpu;
class DrmOutput;
class DrmPipeline;
class DrmConnector;
struct DrmBackend;
struct DrmLease
{
};
struct OutputMode;
struct Anything
{
    template<typename T> operator T() const { return T{}; }
};
struct RenderLoop
{
    void setMaxPendingFrameCount(int count) { note("frames", {double(count)}); }
    void setPresentationMode(PresentationMode mode) { note("render loop", {double(mode)}); }
    void setRefreshRate(int rate) { note("rate", {double(rate)}); }
    void inhibit() { note("inhibit", {}); }
    void uninhibit() { note("uninhibit", {}); }
};
struct QTimer
{
    static void singleShot(int, DrmBackend *, auto &&) { note("outputs get read again", {}); }
};

struct OutputTransform
{
    enum Kind { Normal, Rotate90, Rotate180, Rotate270, FlipX, FlipX90, FlipX180, FlipX270 } now = Normal;
    OutputTransform(Kind kind = Normal) : now(kind) { }
    Kind kind() const { return now; }
    bool operator==(const OutputTransform &) const = default;
};
struct OutputModeline
{
    enum class Flag : uint { Preferred = 0x1, Generated = 0x2, Custom = 0x8, ReducedBlanking = 0x10 };
    Q_DECLARE_FLAGS(Flags, Flag)
    int number = 0;
    Flags flags;
    bool operator==(const OutputModeline &) const = default;
    OutputModeline withFlags(Flags with) const { return {number, with}; }
    std::shared_ptr<OutputMode> match(const QList<std::shared_ptr<OutputMode>> &modes) const;
};
Q_DECLARE_OPERATORS_FOR_FLAGS(OutputModeline::Flags)
struct OutputMode
{
    OutputModeline line;
    bool removed = false;
    OutputMode(const OutputModeline &line) : line(line) { }
    virtual ~OutputMode() = default;
    void setRemoved() { removed = true; }
    uint32_t refreshRate() const { return 60000 + line.number; }
};
struct DrmConnectorMode : OutputMode
{
    using OutputMode::OutputMode;
};
std::shared_ptr<OutputMode> OutputModeline::match(const QList<std::shared_ptr<OutputMode>> &modes) const
{
    const auto it = std::ranges::find_if(modes, [this](const auto &mode) { return mode->line.number == number; });
    return it == modes.end() ? nullptr : *it;
}

struct AutoBrightnessCurve
{
    int number = 0;
    bool operator==(const AutoBrightnessCurve &) const = default;
};
struct BrightnessDevice
{
    bool ddc = false;
    bool usesDdcCi() const { return ddc; }
    void setBrightness(double brightness) { note("backlight", {brightness}); }
};
struct IccProfile
{
    const Profile *from;
    const Colorimetry &colorimetry() const { return from->colors; }
    std::optional<double> maxFALL() const { return from->average; }
    std::optional<double> maxCLL() const { return from->max; }
    std::optional<double> relativeBlackPoint() const { return from->black; }
    bool hasMHC2Tag() const { return from->calibrated; }
    QMatrix4x4 mhc2Matrix() const { return from->matrix; }
    std::shared_ptr<ColorTransformation> inverseTransferFunction() const { return from->curve; }
    std::shared_ptr<ColorTransformation> vcgt() const { return from->vcgt; }
};
struct Edid
{
    const Facts *from = nullptr;
    bool isValid() const { return from && from->edid; }
    bool supportsPQ() const { return from->pq; }
    bool supportsBT2020() const { return from->bt2020; }
    std::optional<Colorimetry> nativeColorimetry() const { return from->colors; }
    std::optional<double> desiredMaxFrameAverageLuminance() const { return from->average; }
    std::optional<double> desiredMaxLuminance() const { return from->max; }
    double desiredMinLuminance() const { return from->min; }
    std::optional<uint32_t> minVrrRefreshRateHz() const { return std::nullopt; }
    QByteArray manufacturerString() const { return {}; }
    QByteArray serialNumber() const { return {}; }
    QByteArray eisaId() const { return {}; }
};

struct DrmDevice
{
    const Facts *facts;
    bool isI915() const { return facts->maker == 1; }
    bool isNvidia() const { return facts->maker == 2; }
};
static Version linuxKernelVersion() { return kernel; }
class DrmGpu
{
public:
    const Facts *facts;
    DrmDevice device{facts};
    bool wantsModeset = false;
    bool atomicModeSetting() const { return facts->atomic; }
    bool asyncPageflipSupported() const { return facts->tearing; }
    bool sharpnessSupported() const { return facts->sharpness; }
    bool colorPipelineSupported() const { return facts->steps; }
    std::optional<Version> nvidiaDriverVersion() const { return facts->nvidia; }
    const DrmDevice *drmDevice() const { return &device; }
    DrmBackend *platform() const { return nullptr; }
    bool needsModeset() const { return wantsModeset; }
    void maybeModeset(DrmPipeline *, const std::shared_ptr<OutputFrame> &) { note("maybe modeset", {}); }
};
struct DrmBackend
{
    void updateOutputs() { }
};

struct Property
{
    const Offer *from;
    bool isValid() const { return from->there; }
    uint64_t value() const { return from->value; }
    uint64_t minValue() const { return from->min; }
    uint64_t maxValue() const { return from->max; }
};
template<typename Enum> struct EnumProperty : Property
{
    bool hasEnum(Enum value) const { return from->names >> int(value) & 1; }
    Enum enumValue() const { return Enum(from->value); }
};
class DrmConnector
{
public:
    enum class Colorspace : uint64_t { Default, BT709_YCC, opRGB, BT2020_RGB, BT2020_YCC };
    enum class DrmContentType : uint64_t { None, Graphics, Photo, Cinema, Game };
    const Facts *facts;
    DrmGpu *m_gpu;
    Edid m_edid{facts};
    Property overscan{&facts->offers[0]}, underscan{&facts->offers[1]}, vrrCapable{&facts->offers[2]}, broadcastRGB{&facts->offers[3]}, hdrMetadata{&facts->offers[4]}, maxBpc{&facts->offers[5]}, abmLevel{&facts->offers[6]};
    EnumProperty<Colorspace> colorspace{&facts->offers[7]};
    EnumProperty<int> panelOrientation{&facts->offers[8]};
    static OutputTransform toKWinTransform(int orientation) { return OutputTransform::Kind(orientation); }
    DrmGpu *gpu() const { return m_gpu; }
    uint32_t id() const { return 1; }
    const Edid *edid() const { return &m_edid; }
    bool isInternal() const { return facts->internal; }
    bool isNonDesktop() const { return false; }
    QByteArray mstPath() const { return facts->dock ? "mst:1" : ""; }
    QString connectorName() const { return {}; }
    QString modelName() const { return {}; }
    QSize physicalSize() const { return {}; }
    Anything subpixel() const { return {}; }
    QList<std::shared_ptr<DrmConnectorMode>> modes() const
    {
        static const QList<std::shared_ptr<DrmConnectorMode>> all{std::make_shared<DrmConnectorMode>(OutputModeline{1}), std::make_shared<DrmConnectorMode>(OutputModeline{2})};
        return all;
    }
    std::shared_ptr<DrmConnectorMode> generateMode(const OutputModeline &line) const { return std::make_shared<DrmConnectorMode>(line); }
};
struct DrmPlaneId
{
    uint32_t id() const { return 3; }
};
struct DrmCrtc
{
    uint32_t id() const { return 2; }
    const DrmPlaneId *primaryPlane() const { return nullptr; }
};

struct OutputLayer
{
    OutputLayerType kind = OutputLayerType::Primary;
    bool enabled = true;
    OutputLayerType type() const { return kind; }
    bool isEnabled() const { return enabled; }
    void addDeviceRepaint(const Region &) { note("repaint", {double(kind)}); }
};
using DrmPipelineLayer = OutputLayer;
struct BackendOutput
{
    using QPoint = ::QPoint;
#include "monitor-types.inc"
    std::unique_ptr<RenderLoop> m_renderLoop = std::make_unique<RenderLoop>();
    State m_state;
    Information m_information;
    explicit BackendOutput(const DrmDevice *) { }
    virtual ~BackendOutput() = default;
    void setState(const State &state)
    {
        m_state = state;
        describe("new state", state);
    }
    void setInformation(const Information &information)
    {
        m_information = information;
        note("new information", {double(information.capabilities.toInt()), information.maxPeakBrightness.value_or(-1), information.maxAverageBrightness.value_or(-1), information.minBrightness, double(information.bitsPerColorRange.min), double(information.bitsPerColorRange.max)});
    }
    Capabilities capabilities() const { return m_information.capabilities; }
    bool isInternal() const { return m_information.internal; }
    uint32_t maxBitsPerColor() const { return m_state.maxBitsPerColor; }
    uint32_t refreshRate() const { return m_state.currentMode ? m_state.currentMode->refreshRate() : 0; }
    void aboutToChange(const void *) { note("about to change", {}); }
    void changed() { note("changed", {}); }
    static void describe(const char *what, const State &state);
    virtual std::expected<void, OutputError> testPresentation(const std::shared_ptr<OutputFrame> &) = 0;
    virtual std::expected<void, OutputError> present(const QList<OutputLayer *> &, const std::shared_ptr<OutputFrame> &) = 0;
    virtual void repairPresentation() = 0;
    virtual bool recommendsOverlayUse() const = 0;
    virtual std::expected<void, OutputError> presentAsync(OutputLayer *, std::optional<std::chrono::nanoseconds>) = 0;
    virtual void setAutoRotateAvailable(bool) = 0;
    virtual void setAutoBrightnessAvailable(bool) = 0;
    virtual void setChannelFactors(const QVector3D &) = 0;
    virtual bool setPostBlendPipeline(const ColorPipeline &, const std::shared_ptr<ColorDescription> &) = 0;
    virtual void resetPostBlendPipeline() = 0;
    virtual void unsetBrightnessDevice() = 0;
};
Q_DECLARE_OPERATORS_FOR_FLAGS(BackendOutput::Capabilities)
#include "monitor-changes.inc"

static void add(std::vector<double> &into, const Colorimetry &colors)
{
    for (const XYZ &color : {colors.red(), colors.green(), colors.blue(), colors.white()}) {
        into.insert(into.end(), {color.X, color.Y, color.Z});
    }
}
static std::vector<double> numbersOf(const ColorDescription &color)
{
    const TransferFunction curve = color.transferFunction();
    std::vector<double> all{double(curve.type), curve.minLuminance, curve.maxLuminance, color.referenceLuminance(), color.minLuminance(), color.maxAverageLuminance().value_or(-1), color.maxHdrLuminance().value_or(-1)};
    add(all, color.containerColorimetry());
    add(all, color.masteringColorimetry());
    add(all, color.sdrColorimetry());
    return all;
}
void BackendOutput::describe(const char *what, const State &state)
{
    std::vector<double> all{state.scale, double(state.transform.kind()), double(state.manualTransform.kind()), double(state.position.x()), double(state.position.y()), double(state.modes.size()), double(state.dpmsMode), double(state.enabled), double(state.overscan), double(state.rgbRange),
                            double(state.wideColorGamut), double(state.highDynamicRange), double(state.referenceLuminance), double(state.autoRotatePolicy), state.maxPeakBrightnessOverride.value_or(-1), state.maxAverageBrightnessOverride.value_or(-1), state.minBrightnessOverride.value_or(-1), state.sdrGamutWideness,
                            double(state.colorProfileSource), double(state.hdrColorProfileSource), double(state.vrrPolicy), state.brightnessSetting, state.currentBrightness.value_or(-1), state.currentDimming, double(state.allowSdrSoftwareBrightness), state.artificialHdrHeadroom, state.maxPossibleArtificialHdrHeadroom,
                            double(state.colorPowerTradeoff), state.dimming, double(state.brightnessDevice != nullptr), double(state.detectedDdcCi), double(state.allowDdcCi), double(state.maxBitsPerColor), double(state.automaticMaxBitsPerColorLimit.value_or(99)), double(state.edrPolicy), state.sharpnessSetting,
                            double(state.priority), state.scaleSetting, double(state.automaticBrightness), double(state.autoBrightnessCurve.number), double(state.lastBrightnessAdjustmentReason), double(state.abmLevel), double(state.currentMode ? state.currentMode->line.number : -1), double(state.currentMode && state.currentMode->removed),
                            double(state.iccProfile != nullptr), double(state.hdrIccProfile != nullptr), double(state.desiredMode.number), double(state.customModes.size())};
    for (const auto &mode : state.modes) {
        all.push_back(mode->line.number * 100 + mode->line.flags.toInt());
    }
    for (const auto &color : {state.originalColorDescription, state.colorDescription, state.blendingColor, state.layerBlendingColor}) {
        if (journal) {
            all.append_range(color ? numbersOf(*color) : std::vector<double>{-7});
        }
    }
    note(what, all);
}

class DrmPipeline
{
public:
    enum class CommitMode { Test, TestAllowModeset, CommitModeset };
    DrmGpu *m_gpu;
    DrmConnector *m_connector;
    DrmCrtc m_crtc;
    std::vector<OutputLayer> all;
    struct State
    {
        std::vector<double> settings = std::vector<double>(10);
        ColorPipeline colors{};
        bool active = false;
        PresentationMode presentation = PresentationMode::VSync;
        const IccProfile *profile = nullptr;
    } pending, next;

    void set(int which, double value) { pending.settings[which] = value; }
    void describe(const char *what) const
    {
        std::vector<double> now = pending.settings;
        now.insert(now.end(), {double(pending.active), double(pending.presentation), double(pending.profile ? pending.profile->from->number : -1), double(pending.colors.ops.size())});
        QVector3D light(0.2, 0.5, 0.9);
        light = pending.colors.evaluate(light);
        now.insert(now.end(), {light.x(), light.y(), light.z()});
        note(what, now);
    }
    std::expected<void, OutputError> ask(const char *what) const
    {
        describe(what);
        return driver.refuses() ? std::unexpected(OutputError{OutputErrorCode::Other, QString::number(driver.asked)}) : std::expected<void, OutputError>();
    }
    void setOutput(DrmOutput *) { }
    DrmGpu *gpu() const { return m_gpu; }
    DrmConnector *connector() const { return m_connector; }
    const DrmCrtc *crtc() const { return &m_crtc; }
    QList<OutputLayer *> layers()
    {
        QList<OutputLayer *> list;
        for (OutputLayer &layer : all) {
            list << &layer;
        }
        return list;
    }
    bool activePending() const { return pending.active; }
    PresentationMode presentationMode() const { return pending.presentation; }
    const ColorPipeline &crtcColorPipeline() const { return pending.colors; }
    void setPresentationMode(PresentationMode mode) { pending.presentation = mode; }
    void setContentType(DrmConnector::DrmContentType type) { set(0, double(type)); }
    void setMode(const std::shared_ptr<DrmConnectorMode> &mode) { set(1, mode ? mode->line.number : -1); }
    void setOverscan(uint32_t overscan) { set(2, overscan); }
    void setRgbRange(BackendOutput::RgbRange range) { set(3, double(range)); }
    void setEnable(bool on) { set(4, on); }
    void setActive(bool on) { pending.active = on; }
    void setHighDynamicRange(bool on) { set(5, on); }
    void setWideColorGamut(bool on) { set(6, on); }
    void setMaxBpc(uint32_t bits) { set(7, bits); }
    void setIccProfile(const std::shared_ptr<IccProfile> &profile) { pending.profile = profile.get(); }
    void setCrtcColorPipeline(const ColorPipeline &colors) { pending.colors = colors; }
    void applyPendingChanges() { next = pending, describe("applied"); }
    void revertPendingChanges() { pending = next, describe("taken back"); }
    void maybeModeset(const std::shared_ptr<OutputFrame> &) { note("modeset", {}); }
    std::expected<void, OutputError> testPresent(const std::shared_ptr<OutputFrame> &) { return ask("test of a frame"); }
    std::expected<void, OutputError> present(const QList<OutputLayer *> &, const std::shared_ptr<OutputFrame> &) { return ask("frame"); }
    std::expected<void, OutputError> presentAsync(OutputLayer *, std::optional<std::chrono::nanoseconds>) { return ask("layer"); }
    static std::expected<void, OutputError> commitPipelines(const QList<DrmPipeline *> &pipelines, DrmGpu *, CommitMode) { return pipelines.front()->ask("test"); }
};

#ifdef ORIGINAL
#include "monitor-old.inc"
#else
#include "monitor-new.inc"
#endif

struct Life
{
    DrmGpu gpu;
    std::shared_ptr<DrmConnector> connector;
    DrmPipeline pipeline;
    BrightnessDevice devices[2]{{false}, {true}};
    std::shared_ptr<IccProfile> profiles[2];
    std::optional<DrmOutput> output;
    std::shared_ptr<OutputChangeSet> queued;

    explicit Life(const Facts &facts, const Profile *known)
        : gpu{&facts}
        , connector(std::make_shared<DrmConnector>(&facts, &gpu))
        , pipeline{&gpu, connector.get()}
        , profiles{std::make_shared<IccProfile>(known), std::make_shared<IccProfile>(known + 1)}
    {
        s_allowColorspaceIntel = s_allowColorspaceNVidia = facts.insists;
        for (int i = 0; i < facts.planes; ++i) {
            pipeline.all.push_back({i == 0 ? OutputLayerType::Primary : i == 1 ? OutputLayerType::CursorOnly : OutputLayerType::GenericLayer, i == 0});
        }
        output.emplace(connector, &pipeline);
    }

    // The same changes for the same seed
    std::shared_ptr<OutputChangeSet> changes(uint32_t seed, int often)
    {
        std::mt19937 dice(seed);
        const auto fraction = [&] { return dice() / double(dice.max()); };
        const auto maybe = [&](auto &property, auto value) {
            if (int(dice() % 100) < often) {
                property = value;
            }
        };
        const auto limit = [&](double most) { return dice() % 2 ? std::optional(fraction() * most) : std::nullopt; };
        auto set = std::make_shared<OutputChangeSet>();
        maybe(set->enabled, dice() % 6 != 0);
        maybe(set->pos, QPoint(dice() % 5, 0));
        maybe(set->scale, 1 + fraction());
        maybe(set->transform, OutputTransform(OutputTransform::Kind(dice() % 8)));
        maybe(set->overscan, dice() % 101);
        maybe(set->rgbRange, BackendOutput::RgbRange(dice() % 3));
        maybe(set->vrrPolicy, VrrPolicy(dice() % 3));
        maybe(set->highDynamicRange, dice() % 2 != 0);
        maybe(set->referenceLuminance, 100 + dice() % 400);
        maybe(set->wideColorGamut, dice() % 2 != 0);
        maybe(set->iccProfile, dice() % 3 ? profiles[dice() % 2] : nullptr);
        maybe(set->hdrIccProfile, dice() % 3 ? profiles[dice() % 2] : nullptr);
        maybe(set->maxPeakBrightnessOverride, limit(2000));
        maybe(set->maxAverageBrightnessOverride, limit(1000));
        maybe(set->minBrightnessOverride, limit(1));
        maybe(set->sdrGamutWideness, fraction());
        maybe(set->colorProfileSource, BackendOutput::ColorProfileSource(dice() % 3));
        maybe(set->hdrColorProfileSource, BackendOutput::ColorProfileSource(dice() % 3));
        maybe(set->brightness, fraction());
        maybe(set->currentHardwareBrightness, fraction());
        maybe(set->allowSdrSoftwareBrightness, dice() % 2 != 0);
        maybe(set->colorPowerTradeoff, BackendOutput::ColorPowerTradeoff(dice() % 2));
        maybe(set->dimming, fraction());
        maybe(set->brightnessDevice, dice() % 3 ? &devices[dice() % 2] : nullptr);
        maybe(set->detectedDdcCi, dice() % 2 != 0);
        maybe(set->maxBitsPerColor, dice() % 3 * 5);
        maybe(set->edrPolicy, BackendOutput::EdrPolicy(dice() % 4 != 0));
        maybe(set->sharpness, fraction());
        maybe(set->dpmsMode, BackendOutput::DpmsMode(dice() % 2 * 2));
        maybe(set->automaticBrightness, dice() % 2 != 0);
        maybe(set->abmLevel, dice() % 5);
        maybe(set->customModes, QList<OutputModeline>{{int(3 + dice() % 3)}, {6}});
        maybe(set->currentMode, OutputModeline{int(1 + dice() % 8)});
        return set;
    }

    void happen(const Event &event)
    {
        std::mt19937 dice(event.seed);
        const auto fraction = [&] { return dice() / double(dice.max()); };
        gpu.wantsModeset = event.modeset;
        for (size_t i = 1; i < pipeline.all.size(); ++i) {
            pipeline.all[i].enabled = event.layers >> i & 1;
        }
        const auto frame = std::make_shared<OutputFrame>(event.presentation, event.brightness, event.headroom, event.dimming);
        const auto say = [](const std::expected<void, OutputError> &result) { note("result", {result ? 0.0 : 1.0 + double(result.error().code), result ? 0.0 : double(qHash(result.error().message) % 100000)}); };
        const auto colors = [&] {
            ColorPipeline all;
            all.addMultiplier(QVector3D(0.5 + fraction() / 2, 0.5 + fraction() / 2, 0.5));
            return all;
        };
        switch (event.what) {
        case 0:
            queued = changes(event.seed, event.often);
            output->queueChanges(queued);
            BackendOutput::describe("wanted", output->nextState());
            pipeline.describe("pending");
            if (event.keep) {
                output->applyQueuedChanges(queued);
            } else {
                output->revertQueuedChanges();
            }
            break;
        case 1: say(output->testPresentation(frame)); break;
        case 2: say(output->present(pipeline.layers(), frame)); break;
        case 3: output->setChannelFactors(QVector3D(fraction(), fraction(), event.keep ? 0 : fraction())); break;
        case 4: output->setAutoRotateAvailable(event.keep); break;
        case 5: output->setAutoBrightnessAvailable(event.keep); break;
        case 6: output->unsetBrightnessDevice(); break;
        case 7: output->maybeUpdateDpmsState(); break;
        case 8: output->updateConnectorProperties(); break;
        case 9: say(output->presentAsync(&pipeline.all.back(), 5ms)); break;
        case 10: note("on the CRTC", {double(output->setPostBlendPipeline(colors(), event.keep ? ColorDescription::BT2020PQ : ColorDescription::sRGB))}); break;
        case 11: output->resetPostBlendPipeline(); break;
        }
        note("shadow buffer", {double(output->needsShadowBuffer()), double(output->shouldDisableNonPrimaryPlanes()), double(output->capabilities().toInt()), double(output->recommendsOverlayUse())});
        pipeline.describe("in the end");
    }
};
