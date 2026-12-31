// Stand-ins for everything around DrmPipeline, with a made-up driver behind the properties. modeset.cpp includes this
// twice, once around KWin's original code and once around ours.
class DrmGpu;
class DrmAtomicCommit;
class DrmConnector;
class DrmConnectorMode;
class DrmCrtc;
class DrmOutput;
class DrmPipeline;
class DrmPipelineLayer;
class DrmPlane;
struct IccProfile;
struct DrmObject;
struct OutputFrame
{
    int number;
};

static Driver driver; // what it has been asked on this side
#ifdef ORIGINAL
static const DrmCrtc *shownCrtc = nullptr; // where the only screen really is
static bool toldHdr = false, toldWideColor = false; // what it was told to expect
#endif
static int answer(int result)
{
    if (result != 0) {
        errno = result;
    }
    return result ? -1 : 0;
}

// The library that talks to the kernel
template<typename T> using DrmUniquePtr = std::unique_ptr<T>;
static drmModePropertyBlobRes *drmModeGetPropertyBlob(int, uint32_t) { return nullptr; }
static int drmModeObjectSetProperty(int, uint32_t object, uint32_t type, uint32_t property, uint64_t value)
{
    note("set at once", {object, type, property, value});
    return answer(driver.refuses());
}
static int drmModeSetCrtc(int, uint32_t crtc, uint32_t buffer, uint32_t x, uint32_t y, void *, int count, void *) { return note("CRTC off", {crtc, buffer, x, y, uint64_t(count)}), answer(driver.refuses()); }
static int drmModeSetCursor(int, uint32_t crtc, uint32_t buffer, uint32_t, uint32_t) { return note("no cursor", {crtc, buffer}), 0; }
static int drmModeCrtcSetGamma(int, uint32_t crtc, uint32_t size, const uint16_t *red, const uint16_t *green, const uint16_t *blue)
{
    std::vector<uint64_t> all{crtc, size};
    for (const uint16_t *channel : {red, green, blue}) {
        all.insert(all.end(), channel, channel + size);
    }
    note("gamma", all);
    return answer(driver.refuses());
}
static int drmPrimeFDToHandle(int, int fd, uint32_t *handle)
{
    note("handle", {uint64_t(fd)});
    *handle = 7;
    return answer(driver.refuses());
}
static int drmCloseBufferHandle(int, uint32_t handle) { return note("handle closed", {handle}), 0; }
static int drmIoctl(int, unsigned long what, void *with)
{
    const auto cursor = static_cast<const drm_mode_cursor2 *>(with);
    note("cursor", {what, cursor->flags, cursor->crtc_id, uint64_t(cursor->x), uint64_t(cursor->y), cursor->width, cursor->height, cursor->handle, uint64_t(cursor->hot_x), uint64_t(cursor->hot_y)});
    return answer(driver.refuses());
}

struct DrmDevice
{
    const Card *card;
    bool isNvidia() const { return card->maker == 1; }
    bool isVmwgfx() const { return card->maker == 2; }
    bool isRadeon() const { return card->maker == 3; }
    bool isAmdgpu() const { return card->maker == 4; }
    bool isNouveau() const { return card->maker == 5; }
};
class DrmGpu
{
public:
    DrmDevice device;
    int fd() const { return 3; }
    bool atomicModeSetting() const { return device.card->atomic; }
    const DrmDevice *drmDevice() const { return &device; }
    QSize cursorSize() const { return QSize(64, 64); }
    QList<DrmPipeline *> all;
    bool wantsModeset = false;
    int startedOver = 0, askedForModesets = 0;
    QList<DrmPipeline *> pipelines() const { return all; }
    bool needsModeset() const { return wantsModeset; }
    void startOver() { ++startedOver; }
    void maybeModeset(DrmPipeline *pipeline, const std::shared_ptr<OutputFrame> &)
    {
        ++askedForModesets;
        note("maybe modeset", {pipeline != nullptr});
    }
};

// Which properties an object has
struct DrmPropertyList
{
    uint32_t object;
    const Card *card;
    std::optional<std::pair<std::shared_ptr<drmModePropertyRes>, uint64_t>> takeProperty(const QByteArray &name) const
    {
        const Card::Property *property = card->property(object, name);
        return property ? std::optional(std::pair(property->kernels, property->value)) : std::nullopt;
    }
};
struct DrmObject
{
    DrmGpu *m_gpu;
    uint32_t number, kind;
    DrmObject(DrmGpu *gpu, uint32_t number, uint32_t kind)
        : m_gpu(gpu)
        , number(number)
        , kind(kind)
    {
    }
    virtual ~DrmObject() = default;
    virtual void disable(DrmAtomicCommit *commit) = 0;
    DrmGpu *gpu() const { return m_gpu; }
    uint32_t id() const { return number; }
    uint32_t type() const { return kind; }
    DrmPropertyList list() const { return {number, m_gpu->device.card}; }
};

#ifdef ORIGINAL
#include "modeset-property-old.inc"
#else
#include "modeset-property-new.inc"
#endif

struct DrmBlob
{
    uint32_t number;
    uint32_t blobId() const { return number; }
    static std::shared_ptr<DrmBlob> create(DrmGpu *, const void *data, size_t size)
    {
        // The last two bytes are only there because of the alignment.
        const auto bytes = static_cast<const uint8_t *>(data);
        note("blob", std::vector<uint64_t>(bytes, bytes + size - 2));
        if (driver.noBlobs) {
            return answer(ENOMEM), nullptr;
        }
        return std::make_shared<DrmBlob>(uint32_t(9000 + ++driver.blobs));
    }
};
struct DrmFramebuffer;
struct DrmAbstractColorOp;

class DrmCommit
{
public:
    static std::expected<void, OutputError> errnoToError() { return std::unexpected(OutputError{OutputErrorCode::Other, QString::number(errno)}); }
};
class DrmAtomicCommit : public DrmCommit
{
public:
    explicit DrmAtomicCommit(DrmGpu *, const QList<DrmPipeline *> &pipelines) { note("commit", {uint64_t(pipelines.size())}); }
    void addProperty(const DrmProperty &property, uint64_t value) { note("property", {property.drmObject()->id(), property.propId(), property.isValid(), value}); }
    template<typename T> void addEnum(const DrmEnumProperty<T> &property, T value) { addProperty(property, property.valueForEnum(value)); }
    void addBlob(const DrmProperty &property, const std::shared_ptr<DrmBlob> &blob)
    {
        note("blob for", {blob != nullptr});
        addProperty(property, blob ? blob->blobId() : 0);
    }
    void addBuffer(DrmPlane *plane, const std::shared_ptr<DrmFramebuffer> &buffer, const std::shared_ptr<OutputFrame> &frame);
    void setVrr(DrmCrtc *crtc, bool vrr);
    void setPresentationMode(PresentationMode mode) { note("presentation", {uint64_t(mode)}); }
    void requestPageflipEvent(uint32_t crtc) { note("event", {crtc}); }
    void setAllowedVrrDelay(std::optional<std::chrono::nanoseconds> delay) { note("delay", {uint64_t(delay.value_or(-1ns).count())}); }
    void pageFlipped(std::chrono::nanoseconds) { note("done", {}); }
    std::expected<void, OutputError> ask(const char *what)
    {
        note(what, {});
        return answer(driver.refuses()) ? errnoToError() : std::expected<void, OutputError>();
    }
    std::expected<void, OutputError> test() { return ask("test"); }
    std::expected<void, OutputError> testAllowModeset() { return ask("test of a modeset"); }
    std::expected<void, OutputError> commitModeset() { return ask("modeset"); }
};
class DrmLegacyCommit : public DrmCommit
{
public:
    DrmLegacyCommit(DrmPipeline *, const std::shared_ptr<DrmFramebuffer> &, const std::shared_ptr<OutputFrame> &frame) { note("legacy commit", {frame != nullptr}); }
    bool doModeset(DrmConnector *, DrmConnectorMode *) { return note("legacy modeset", {}), !answer(driver.refuses()); }
    bool doPageflip(PresentationMode mode) { return note("page flip", {uint64_t(mode)}), !answer(driver.refuses()); }
};
class DrmCommitThread
{
public:
    DrmCommitThread(DrmGpu *, const QString &) { }
    void addCommit(std::unique_ptr<DrmAtomicCommit>) { note("sent", {}); }
    void setPendingCommit(std::unique_ptr<DrmLegacyCommit>) { note("pending", {}); }
    std::chrono::nanoseconds setModeInfo(uint32_t rate, std::chrono::nanoseconds vblank) { return note("mode", {rate, uint64_t(vblank.count())}), 1ns; }
    std::chrono::nanoseconds pageFlipped(std::chrono::nanoseconds) { return 2ns; }
};

// Everything that changes colours says what it would do, and matches whatever the dice say.
struct DrmAbstractColorOp
{
    const DrmProperty *property;
    DrmAbstractColorOp *after = nullptr;
    DrmAbstractColorOp *next() const { return after; }
    void bypass(DrmAtomicCommit *commit) { commit->addProperty(*property, 0); }
    bool matchPipeline(DrmAtomicCommit *commit, const ColorPipeline &pipeline)
    {
        commit->addProperty(*property, 100 + pipeline.ops.size());
        return !driver.refuses();
    }
};
struct DrmColorOp
{
    uint32_t number;
    DrmAbstractColorOp op;
    uint32_t id() const { return number; }
    DrmAbstractColorOp *colorOp() { return &op; }
};

struct OutputTransform
{
    enum Kind { Normal, Rotate90, Rotate180, Rotate270, FlipX, FlipX90, FlipX180, FlipX270, FlipY = FlipX180, FlipY90 = FlipX270, FlipY180 = FlipX, FlipY270 = FlipX90 } now = Normal;
    OutputTransform(Kind kind = Normal) : now(kind) { }
    Kind kind() const { return now; }
};
struct OutputModeline
{
    enum class Flag : uint { Preferred = 0x1, Generated = 0x2, Custom = 0x8, ReducedBlanking = 0x10 };
    Q_DECLARE_FLAGS(Flags, Flag)
};
struct BackendOutput
{
    enum class RgbRange { Automatic, Full, Limited };
    enum class ColorPowerTradeoff { PreferEfficiency, PreferAccuracy };
};
struct Edid
{
    const Card *card;
    bool supportsPQ() const { return card->supportsPQ; }
    std::optional<Colorimetry> nativeColorimetry() const { return card->colors; }
    std::optional<double> desiredMaxFrameAverageLuminance() const { return card->averageLuminance; }
    double desiredMinLuminance() const { return card->minLuminance; }
};
struct GraphicsBuffer
{
    struct Attributes
    {
        struct
        {
            int get() const { return 12; }
        } fd[1];
    } attributes;
    QSize extent;
    QSize size() const { return extent; }
    const Attributes *dmabufAttributes() const { return &attributes; }
};
using DmaBufAttributes = GraphicsBuffer::Attributes;
struct DrmFramebuffer
{
    GraphicsBuffer real;
    GraphicsBuffer *buffer() { return &real; }
};

class DrmPlane : public DrmObject
{
public:
    DrmPlane(DrmGpu *gpu, uint32_t planeId);
    void disable(DrmAtomicCommit *commit) override;
    void set(DrmAtomicCommit *commit, const Rect &src, const Rect &dst);
    bool supportsTransformation(OutputTransform transform) const;
    QList<DrmColorOp *> m_colorPipelines;
    QList<DrmColorOp *> colorPipelines() const { return m_colorPipelines; }
#ifdef ORIGINAL
#include "modeset-plane-old.inc"
#else
#include "modeset-plane-new.inc"
#endif
    void update()
    {
        const DrmPropertyList props = list();
        for (DrmProperty *property : std::initializer_list<DrmProperty *>{&srcX, &srcY, &srcW, &srcH, &crtcX, &crtcY, &crtcW, &crtcH, &fbId, &crtcId, &rotation, &alpha, &pixelBlendMode, &colorEncoding, &colorRange, &vmHotspotX, &vmHotspotY, &zpos, &colorPipeline, &fbDamage}) {
            property->update(const_cast<DrmPropertyList &>(props));
        }
    }
};
Q_DECLARE_OPERATORS_FOR_FLAGS(DrmPlane::Transformations)
class DrmConnector : public DrmObject
{
public:
    DrmConnector(DrmGpu *gpu, uint32_t connectorId);
    void disable(DrmAtomicCommit *commit) override;
    Edid m_edid{gpu()->device.card};
    const Edid *edid() const { return &m_edid; }
    bool isInternal() const { return gpu()->device.card->internal; }
    QString connectorName() const { return QString(); }
#ifdef ORIGINAL
#include "modeset-connector-old.inc"
#else
#include "modeset-connector-new.inc"
#endif
    void update()
    {
        const DrmPropertyList props = list();
        for (DrmProperty *property : std::initializer_list<DrmProperty *>{&crtcId, &dpms, &overscan, &underscan, &underscanVBorder, &underscanHBorder, &broadcastRGB, &maxBpc, &linkStatus, &contentType, &hdrMetadata, &scalingMode, &colorspace, &abmLevel}) {
            property->update(const_cast<DrmPropertyList &>(props));
        }
    }
    bool updateProperties() { return note("connector read again", {}), update(), true; }
};
class DrmConnectorMode
{
public:
    drmModeModeInfo info{};
    OutputModeline::Flags m_flags;
    OutputModeline::Flags flags() const { return m_flags; }
    QSize size() const { return QSize(info.hdisplay, info.vdisplay); }
    uint32_t refreshRate() const { return info.vrefresh * 1000; }
    std::chrono::nanoseconds vblankTime() const { return std::chrono::nanoseconds(info.clock); }
    std::shared_ptr<DrmBlob> blob() const { return std::make_shared<DrmBlob>(info.clock); }
    const drmModeModeInfo *nativeMode() const { return &info; }
    bool operator==(const drmModeModeInfo &other) const { return info.clock == other.clock; }
};
class DrmCrtc : public DrmObject
{
public:
    DrmCrtc(DrmGpu *gpu, uint32_t crtcId);
    void disable(DrmAtomicCommit *commit) override;
    int gammaRampSize() const { return 16; }
    drmModeModeInfo queryCurrentMode() const
    {
        drmModeModeInfo info{};
        info.clock = gpu()->device.card->clock;
        return info;
    }
#ifdef ORIGINAL
#include "modeset-crtc-old.inc"
#else
#include "modeset-crtc-new.inc"
#endif
    std::vector<std::unique_ptr<DrmAbstractColorOp>> ops;
    void update()
    {
        const DrmPropertyList props = list();
        for (DrmProperty *property : std::initializer_list<DrmProperty *>{&modeId, &active, &vrrEnabled, &gammaLut, &ctm, &degammaLut, &sharpnessStrength}) {
            property->update(const_cast<DrmPropertyList &>(props));
        }
        const auto op = [this](const DrmProperty *property, DrmAbstractColorOp *next) { return ops.emplace_back(new DrmAbstractColorOp{property, next}).get(); };
        postBlendingPipeline = gammaLut.isValid() ? op(&gammaLut, nullptr) : nullptr;
        legacyPreBlendPipeline = degammaLut.isValid() ? op(&degammaLut, ctm.isValid() ? op(&ctm, nullptr) : nullptr) : nullptr;
    }
    bool updateProperties() { return note("CRTC read again", {}), update(), true; }
};
DrmCrtc::DrmCrtc(DrmGpu *gpu, uint32_t crtcId)
    : DrmObject(gpu, crtcId, DRM_MODE_OBJECT_CRTC)
    , modeId(this, "MODE_ID")
    , active(this, "ACTIVE")
    , vrrEnabled(this, "VRR_ENABLED")
    , gammaLut(this, "GAMMA_LUT")
    , gammaLutSize(this, "GAMMA_LUT_SIZE")
    , ctm(this, "CTM")
    , degammaLut(this, "DEGAMMA_LUT")
    , degammaLutSize(this, "DEGAMMA_LUT_SIZE")
    , sharpnessStrength(this, "SHARPNESS_STRENGTH")
{
}
void DrmAtomicCommit::addBuffer(DrmPlane *plane, const std::shared_ptr<DrmFramebuffer> &buffer, const std::shared_ptr<OutputFrame> &frame) { note("buffer", {plane->id(), buffer != nullptr, frame != nullptr}); }
void DrmAtomicCommit::setVrr(DrmCrtc *crtc, bool vrr) { note("vrr", {crtc->id(), vrr}); }

class OutputLayer
{
public:
    OutputLayerType kind = OutputLayerType::Primary;
    bool enabled = true;
    QPointF m_hotspot;
    int m_zpos = 0;
    OutputTransform transform;
    RectF source;
    Rect target;
    ColorPipeline pipeline;
    std::shared_ptr<ColorDescription> color = ColorDescription::sRGB;
    OutputLayerType type() const { return kind; }
    bool isEnabled() const { return enabled; }
    QPointF hotspot() const { return m_hotspot; }
    int zpos() const { return m_zpos; }
    OutputTransform offloadTransform() const { return transform; }
    RectF sourceRect() const { return source; }
    Rect targetRect() const { return target; }
    const ColorPipeline &colorPipeline() const { return pipeline; }
    const std::shared_ptr<ColorDescription> &colorDescription() const { return color; }
    void setOutput(DrmOutput *) { }
};
class DrmPipelineLayer : public OutputLayer
{
public:
    DrmPlane *m_plane = nullptr;
    std::shared_ptr<DrmFramebuffer> buffer;
    DrmPlane *plane() const { return m_plane; }
    std::shared_ptr<DrmFramebuffer> currentBuffer() const { return buffer; }
};
struct RenderLoop
{
    void setPresentationSafetyMargin(std::chrono::nanoseconds margin) { note("margin", {uint64_t(margin.count())}); }
    void setRefreshRate(int rate) { note("rate", {uint64_t(rate)}); }
};
struct RenderLoopPrivate
{
    static RenderLoopPrivate *get(RenderLoop *)
    {
        static RenderLoopPrivate one;
        return &one;
    }
    void notifyVblank(std::chrono::nanoseconds) { note("vblank", {}); }
};
class DrmOutput
{
public:
    struct State
    {
        double sharpnessSetting = 0;
    } next;
    RenderLoop loop;
    uint32_t saving = 0;
    BackendOutput::ColorPowerTradeoff tradeoff{};
    RenderLoop *renderLoop() { return &loop; }
    uint32_t abmLevel() const { return saving; }
    BackendOutput::ColorPowerTradeoff colorPowerTradeoff() const { return tradeoff; }
    const State &nextState() const { return next; }
    int repaired = 0;
    void maybeUpdateDpmsState() { }
    void repairPresentation() { ++repaired; }
};

#ifdef ORIGINAL
// What the original doesn't do: it doesn't look at the answers.
static void switchOff(std::expected<void, OutputError> &ret, const QList<DrmObject *> &unusedObjects)
{
    for (DrmObject *object : unusedObjects) {
        if (const auto crtc = dynamic_cast<DrmCrtc *>(object); crtc && ret) {
            if (drmModeSetCrtc(3, crtc->id(), 0, 0, 0, nullptr, 0, nullptr) == 0) {
                shownCrtc = crtc == shownCrtc ? nullptr : shownCrtc;
            } else if (crtc == shownCrtc) {
                ret = DrmCommit::errnoToError();
            }
        }
    }
}
static void readAgain(DrmConnector *connector, DrmCrtc *crtc)
{
    connector->updateProperties();
    if (crtc) {
        crtc->updateProperties();
    }
    shownCrtc = nullptr;
    toldHdr = toldWideColor = false;
}
#include "modeset-old.inc"
#else
#include "modeset-new.inc"
#endif

// A screen with a CRTC and a few planes, and what is wanted of it.
struct Life
{
    DrmGpu gpu;
    std::unique_ptr<DrmConnector> connector;
    std::unique_ptr<DrmCrtc> crtc;
    std::vector<std::unique_ptr<DrmPlane>> planes;
    std::vector<std::unique_ptr<DrmColorOp>> ops;
    std::vector<std::unique_ptr<DrmPipelineLayer>> layers;
    DrmOutput output;
    std::unique_ptr<DrmPipeline> pipeline;

    explicit Life(const Card &card)
        : gpu{{&card}}
    {
        driver = {card.seed, card.moody};
#ifdef ORIGINAL
        shownCrtc = nullptr;
        toldHdr = toldWideColor = false;
#endif
        connector = std::make_unique<DrmConnector>(&gpu, 1);
        crtc = std::make_unique<DrmCrtc>(&gpu, 2);
        connector->update();
        crtc->update();
        for (int i = 0; i < card.planes; ++i) {
            planes.push_back(std::make_unique<DrmPlane>(&gpu, 3 + i));
            planes.back()->update();
            for (int op = 0; op < card.ways; ++op) {
                ops.push_back(std::make_unique<DrmColorOp>(uint32_t(50 + 10 * i + op), DrmAbstractColorOp{&planes.back()->colorPipeline}));
                planes.back()->m_colorPipelines.push_back(ops.back().get());
            }
            layers.push_back(std::make_unique<DrmPipelineLayer>());
            layers.back()->m_plane = card.atomic ? planes.back().get() : nullptr;
        }
        pipeline = std::make_unique<DrmPipeline>(connector.get());
        pipeline->setOutput(&output);
        gpu.all = {pipeline.get()};
    }

    void want(const Wish &wish)
    {
        QList<DrmPipelineLayer *> all;
        for (size_t i = 0; i < layers.size(); ++i) {
            const Wish::Layer &from = wish.layers[i];
            DrmPipelineLayer &layer = *layers[i];
            layer.kind = i == 0 ? OutputLayerType::Primary : i == 1 ? OutputLayerType::CursorOnly : OutputLayerType::GenericLayer;
            layer.enabled = from.enabled;
            layer.m_hotspot = from.hotspot;
            layer.m_zpos = from.height;
            layer.transform = OutputTransform::Kind(from.transform);
            layer.source = from.source;
            layer.target = from.target;
            layer.pipeline = from.colors;
            layer.color = from.color;
            layer.buffer = from.buffer ? std::make_shared<DrmFramebuffer>(GraphicsBuffer{{}, from.size}) : nullptr;
            all << &layer;
        }
        auto mode = std::make_shared<DrmConnectorMode>();
        mode->info.hdisplay = wish.size.width(), mode->info.vdisplay = wish.size.height();
        mode->info.clock = wish.clock, mode->info.vrefresh = 60;
        mode->m_flags = OutputModeline::Flags::fromInt(wish.flags);
        output.saving = wish.backlightSaving;
        output.tradeoff = BackendOutput::ColorPowerTradeoff(wish.accurate);
        output.next.sharpnessSetting = wish.sharpness;
        qputenv("KWIN_DRM_FORCE_SCALING_MODE", wish.scaling);
        s_forceScalingMode = readScaling();
        pipeline->setLayers(all);
        pipeline->setCrtc(wish.crtc ? crtc.get() : nullptr);
        pipeline->setMode(mode);
        pipeline->setActive(wish.active);
        pipeline->setEnable(wish.enabled);
        pipeline->setPresentationMode(wish.presentation);
        pipeline->setOverscan(wish.overscan);
        pipeline->setRgbRange(BackendOutput::RgbRange(wish.rgb));
        pipeline->setCrtcColorPipeline(wish.colors);
        pipeline->setContentType(DrmConnector::DrmContentType(wish.content));
        pipeline->setHighDynamicRange(wish.hdr);
        pipeline->setWideColorGamut(wish.wide);
        pipeline->setMaxBpc(wish.bits);
    }

    bool happen(const Event &event)
    {
        std::expected<void, OutputError> result;
        const auto frame = event.frame ? std::make_shared<OutputFrame>(1) : nullptr;
        QList<OutputLayer *> some;
        for (size_t i = 0; i < layers.size(); ++i) {
            if (event.layers >> i & 1) {
                some << layers[i].get();
            }
        }
        const bool possible = pipeline->activePending();
        switch (event.what) {
        case 0: result = DrmPipeline::commitPipelines({pipeline.get()}, &gpu, DrmPipeline::CommitMode::TestAllowModeset, {connector.get()}); break;
        case 1: result = DrmPipeline::commitPipelines({pipeline.get()}, &gpu, DrmPipeline::CommitMode::CommitModeset, {crtc.get()}); break;
        case 2: result = DrmPipeline::commitPipelines({pipeline.get()}, &gpu, DrmPipeline::CommitMode::Test); break;
        case 3: result = pipeline->testPresent(frame); break;
        case 4:
            if (possible) {
                result = pipeline->present(some, frame);
            }
            break;
        case 5: result = pipeline->presentAsync(layers.back().get(), 5ms); break;
        case 6: pipeline->applyPendingChanges(); break;
        case 7: pipeline->revertPendingChanges(); break;
        case 8: pipeline->forceLegacyModeset(); break;
        case 9:
            for (const auto &layer : layers) {
                note("can turn", {layer->m_plane && layer->m_plane->supportsTransformation(layer->transform)});
            }
            break;
        }
        note("result", {result ? 0 : 1 + uint64_t(result.error().code), result ? 0 : qHash(result.error().message)});
        const auto &pending = pipeline->m_pending, &next = pipeline->m_next;
        note("state", {pending.overscan, next.overscan, pending.needsModeset, next.needsModeset, pending.needsModesetProperties, next.needsModesetProperties, uint64_t(pending.presentationMode), uint64_t(driver.asked)});
        return result.has_value();
    }
};
