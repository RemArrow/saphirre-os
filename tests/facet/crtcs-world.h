// Stand-ins for everything around drm_gpu.cpp, with a made-up kernel. crtcs.cpp includes this twice, once around KWin's
// original code and once around ours.
class DrmGpu;
static int64_t inAnyOrder = 0; // what happens in the order of addresses, summed up
class DrmOutput;
class DrmPipeline;
struct OutputFrame
{
    int number;
    void presented(std::chrono::nanoseconds, PresentationMode) { inAnyOrder += number * 1000; }
};

struct Clock
{
    int64_t time = 0, step = 1;
    std::chrono::steady_clock::time_point now() { return std::chrono::steady_clock::time_point(std::chrono::milliseconds(time += step)); }
};
static Clock theClock;
static std::chrono::milliseconds s_checkCrtcTimeout = 3s;
static const std::optional<bool> s_colorPipelineEnv = true;
static Kernel kernel; // the state of the card on this side

struct drmModeRes
{
    int count_crtcs;
    const uint32_t *crtcs;
    int count_connectors;
    const uint32_t *connectors;
    std::vector<uint32_t> all[2];
};
struct drmModePlaneRes
{
    uint32_t count_planes;
    const uint32_t *planes;
    std::vector<uint32_t> all;
};
struct drmModeLesseeListRes
{
    uint32_t count;
    const uint32_t *lessees;
};
template<typename T> using DrmUniquePtr = std::unique_ptr<T>;
static int drmSetClientCap(int, uint64_t capability, uint64_t value)
{
    note("capability", {int(capability), int(value)});
    return capability == DRM_CLIENT_CAP_ATOMIC && !kernel.atomic ? -1 : capability == DRM_CLIENT_CAP_CURSOR_PLANE_HOTSPOT && !kernel.hotspot ? -1 : 0;
}
static std::vector<uint32_t> numbers(const auto &objects)
{
    std::vector<uint32_t> all;
    for (const auto &object : objects) {
        all.push_back(object.id);
    }
    return all;
}
static drmModeRes *drmModeGetResources(int)
{
    if (kernel.broken) {
        return nullptr;
    }
    auto list = new drmModeRes{0, nullptr, 0, nullptr, {numbers(kernel.crtcs), numbers(kernel.connectors)}};
    list->crtcs = list->all[0].data(), list->count_crtcs = list->all[0].size();
    list->connectors = list->all[1].data(), list->count_connectors = list->all[1].size();
    return list;
}
static drmModePlaneRes *drmModeGetPlaneResources(int)
{
    auto list = new drmModePlaneRes{0, nullptr, numbers(kernel.planes)};
    list->planes = list->all.data(), list->count_planes = list->all.size();
    return list;
}
static drmModeLesseeListRes *drmModeListLessees(int) { return kernel.broken ? nullptr : new drmModeLesseeListRes{uint32_t(kernel.lessees.size()), kernel.lessees.data()}; }
static int drmModeCreateLease(int, const uint32_t *objects, int count, int, uint32_t *lessee)
{
    note("lease", std::vector<int>(objects, objects + count));
    if (kernel.refusesLeases) {
        return -1;
    }
    kernel.lessees.push_back(*lessee = ++kernel.lastLessee);
    return 5;
}
static int drmModeRevokeLease(int, uint32_t lessee)
{
    note("revoke", {int(lessee)});
    std::erase(kernel.lessees, lessee);
    return 0;
}
struct FileDescriptor
{
    int fd;
    bool isValid() const { return fd >= 0; }
};

struct Property
{
    uint64_t now = 0;
    bool valid = true;
    uint64_t value() const { return now; }
    bool isValid() const { return valid; }
};
template<typename Enum> struct EnumProperty : Property
{
    Enum enumValue() const { return Enum(now); }
};
struct DrmObject
{
    uint32_t number = 0;
    virtual ~DrmObject() = default;
    uint32_t id() const { return number; }
};
struct DrmPlane : DrmObject
{
    enum class TypeIndex : uint64_t { Overlay, Primary, Cursor };
    EnumProperty<TypeIndex> type;
    Property crtcId;
    uint32_t m_possibleCrtcs = 0;
    DrmPlane(DrmGpu *, uint32_t id) { number = id; }
    bool init() { return updateProperties(); }
    bool updateProperties()
    {
        const auto &plane = kernel.plane(number);
        type.now = plane.kind;
        crtcId.now = plane.crtc;
        m_possibleCrtcs = plane.possible;
        return !plane.broken;
    }
    bool isCrtcSupported(int pipeIndex) const { return (m_possibleCrtcs & (1 << pipeIndex)); }
    uint32_t possibleCrtcs() const { return m_possibleCrtcs; }
    void releaseCurrentBuffer() { note("plane released", {int(number)}); }
};
struct DrmCrtc : DrmObject
{
    int index;
    DrmPlane *primary;
    DrmCrtc(DrmGpu *, uint32_t id, int index, DrmPlane *primary)
        : index(index)
        , primary(primary)
    {
        number = id;
        note("new CRTC", {int(id), index, primary ? int(primary->number) : -1});
    }
    bool init() { return updateProperties(); }
    bool updateProperties() { return !kernel.crtc(number).broken; }
    int pipeIndex() const { return index; }
    DrmPlane *primaryPlane() const { return primary; }
    void releaseCurrentBuffer() { note("CRTC released", {int(number)}); }
};
struct DrmConnectorMode
{
    QSize size() const { return QSize(1920, 1080); }
};
struct DrmConnector : DrmObject
{
    enum class LinkStatus : uint64_t { Good, Bad };
    Property crtcId;
    EnumProperty<LinkStatus> linkStatus;
    uint32_t m_possibleCrtcs = 0;
    bool connected = false, nonDesktop = false;
    DrmConnector(DrmGpu *, uint32_t id) { number = id; }
    bool init() { return updateProperties(); }
    bool updateProperties()
    {
        const auto &connector = kernel.connector(number);
        crtcId.now = connector.crtc;
        linkStatus.now = connector.badLink;
        linkStatus.valid = kernel.atomic;
        m_possibleCrtcs = connector.possible;
        connected = connector.connected;
        nonDesktop = connector.nonDesktop;
        return !connector.broken;
    }
    bool isConnected() const { return connected; }
    bool isNonDesktop() const { return nonDesktop; }
    bool isCrtcSupported(DrmCrtc *crtc) const { return (m_possibleCrtcs & (1 << crtc->pipeIndex())); }
    uint32_t possibleCrtcs() const { return m_possibleCrtcs; }
    QList<std::shared_ptr<DrmConnectorMode>> modes() const { return {std::make_shared<DrmConnectorMode>()}; }
    QString connectorName() const { return QString(); }
    QString modelName() const { return QString(); }
};

struct DrmPipelineLayer
{
    int number; // of the plane, or below 0 without planes
    OutputLayerType kind;
    DrmOutput *output = nullptr;
    Rect target, source;
    bool enabled = false, plain = true;
    OutputLayerType type() const { return kind; }
    void setTargetRect(const Rect &rect) { target = rect; }
    void setSourceRect(const Rect &rect) { source = rect; }
    void setEnabled(bool on) { enabled = on; }
    // A program's own picture comes with its own rotation, colors and transparency.
    void setOffloadTransform(OutputTransform) { plain = true; }
    void setColor(int, RenderingIntent, ColorPipeline) { }
    void setRequiredAlphaBits(int) { }
    bool preparePresentationTest() const { return kernel.says(number) % 200 != 0; }
    void setOutput(DrmOutput *to) { output = to; }
    void releaseBuffers() { inAnyOrder += number * number; }
};
struct DrmCommitThread
{
    bool pending = false;
    bool pageflipsPending() const { return pending; }
};

class DrmPipeline
{
public:
    enum class CommitMode { Test, TestAllowModeset, CommitModeset };
    struct State
    {
        DrmCrtc *crtc = nullptr;
        bool active = true, enabled = true, needsModeset = false;
        std::shared_ptr<DrmConnectorMode> mode;
        QList<DrmPipelineLayer *> layers;
    } m_pending, m_next;
    DrmCrtc *m_shownCrtc = nullptr;
    DrmConnector *m_connector;
    DrmOutput *m_output = nullptr;
    bool m_modesetPresentPending = false;
    mutable DrmCommitThread thread;

    explicit DrmPipeline(DrmConnector *connector) : m_connector(connector) { }
    DrmConnector *connector() const { return m_connector; }
    DrmCrtc *crtc() const { return m_pending.crtc; }
    void setCrtc(DrmCrtc *crtc) { m_pending.crtc = crtc; }
    bool enabled() const { return m_pending.enabled; }
    void setEnable(bool on) { m_pending.enabled = on; }
    void setActive(bool on) { m_pending.active = on; }
    bool activePending() const { return m_pending.crtc && m_pending.mode && m_pending.active; }
    bool isActiveOn(const DrmCrtc *crtc) const { return m_shownCrtc == crtc || (m_next.crtc == crtc && m_next.enabled && m_next.active); }
    static void forgetShownCrtc(DrmGpu *gpu, const DrmCrtc *crtc);
    void setMode(const std::shared_ptr<DrmConnectorMode> &mode) { m_pending.mode = mode; }
    std::shared_ptr<DrmConnectorMode> mode() const { return m_pending.mode; }
    QList<DrmPipelineLayer *> layers() const { return m_pending.layers; }
    void setLayers(const QList<DrmPipelineLayer *> &layers)
    {
        m_pending.layers = layers;
        claimLayers();
    }
    void claimLayers()
    {
        for (const auto layer : m_pending.layers) {
            layer->setOutput(m_output);
        }
    }
    void applyPendingChanges() { m_next = m_pending; }
    void revertPendingChanges()
    {
        m_pending = m_next;
        claimLayers();
    }
    bool needsModeset() const { return m_pending.needsModeset; }
    bool modesetPresentPending() const { return m_modesetPresentPending; }
    void resetModesetPresentPending() { m_modesetPresentPending = false; }
    DrmOutput *output() const { return m_output; }
    DrmCommitThread *commitThread() const { return &thread; }
    void describe(std::vector<int> &into) const;
    static std::expected<void, OutputError> commitPipelines(const QList<DrmPipeline *> &pipelines, DrmGpu *gpu, CommitMode mode, const QList<DrmObject *> &unusedObjects = {});
};

struct BackendOutput
{
    enum class ColorPowerTradeoff { PreferEfficiency, PreferAccuracy };
};
class DrmLease
{
public:
    DrmLease(DrmGpu *gpu, FileDescriptor &&fd, uint32_t lesseeId, const QList<DrmOutput *> &outputs);
    ~DrmLease();
    FileDescriptor &fd();
    uint32_t lesseeId() const;
    void revokeRequested()
    {
        note("should be revoked", {int(m_lesseeId)});
        unwanted = true;
    }
    bool unwanted = false;

    DrmGpu *const m_gpu;
    FileDescriptor m_fd;
    const uint32_t m_lesseeId;
    const QList<DrmOutput *> m_outputs;
};
class DrmOutput
{
public:
    std::shared_ptr<DrmConnector> m_connector;
    DrmPipeline *m_pipeline;
    DrmLease *m_lease = nullptr;
    BackendOutput::ColorPowerTradeoff tradeoff{};
    int references = 1;
    DrmOutput(const std::shared_ptr<DrmConnector> &connector, DrmPipeline *pipeline)
        : m_connector(connector)
        , m_pipeline(pipeline)
    {
        pipeline->m_output = this;
        note("new screen", {int(connector->number)});
    }
    ~DrmOutput() { note("screen is gone", {int(m_connector->number)}); }
    void unref()
    {
        if (--references == 0) {
            delete this;
        }
    }
    DrmConnector *connector() const { return m_connector.get(); }
    DrmPipeline *pipeline() const { return m_pipeline; }
    void removePipeline() { m_pipeline = nullptr; }
    void updateConnectorProperties() { note("screen updated", {int(m_connector->number)}); }
    DrmLease *lease() const { return m_lease; }
    void leased(DrmLease *lease)
    {
        m_lease = lease;
        note("leased", {int(m_connector->number)});
    }
    void leaseEnded() { m_lease = nullptr; }
    bool addLeaseObjects(QList<uint32_t> &objects)
    {
        if (!m_pipeline->crtc()) {
            return false;
        }
        objects << m_connector->number << m_pipeline->crtc()->number;
        return true;
    }
    BackendOutput::ColorPowerTradeoff colorPowerTradeoff() const { return tradeoff; }
    int layerBlendingColor() const { return 0; }
};

struct DrmRenderBackend
{
    DrmGpu *gpu;
    std::unique_ptr<DrmPipelineLayer> createDrmPlaneLayer(DrmPlane *plane)
    {
        static constexpr OutputLayerType kinds[]{OutputLayerType::GenericLayer, OutputLayerType::Primary, OutputLayerType::CursorOnly};
        return std::make_unique<DrmPipelineLayer>(int(plane->number), kinds[plane->type.now]);
    }
    std::unique_ptr<DrmPipelineLayer> createDrmPlaneLayer(DrmGpu *, DrmPlane::TypeIndex type)
    {
        return std::make_unique<DrmPipelineLayer>(-int(type), type == DrmPlane::TypeIndex::Primary ? OutputLayerType::Primary : OutputLayerType::CursorOnly);
    }
};
struct DrmBackend
{
    DrmRenderBackend render;
    bool wantsUpdate = false;
    DrmRenderBackend *renderBackend() { return &render; }
    void updateOutputs() { wantsUpdate = true; }
    // Nothing here changes settings that have worked.
    void goBack() { updateOutputs(); }
    void checkTrial() { }
};
struct QTimer
{
    bool running = false;
    void start() { running = true; }
    static void singleShot(int, DrmBackend *, auto &&what) { what(); }
};
struct DrmDevice
{
    bool isVirtualMachine() const { return kernel.virtualMachine; }
    QString path() const { return QString(); }
};

class DrmGpu
{
public:
    int m_fd = 3;
    std::unique_ptr<DrmDevice> m_drmDevice = std::make_unique<DrmDevice>();
    bool m_atomicModeSetting = false, m_addFB2ModifiersSupported = false, m_colorPipelineSupported = false, m_forceModeset = false, m_forceLowBandwidthMode = false, m_lastLowBandwidthMode = false;
    DrmBackend backend, *m_platform = &backend;
    std::vector<std::unique_ptr<DrmPlane>> m_planes;
    std::vector<std::unique_ptr<DrmCrtc>> m_crtcs;
    std::vector<std::shared_ptr<DrmConnector>> m_connectors;
    std::unordered_map<DrmConnector *, std::unique_ptr<DrmPipeline>> m_pipelineMap;
    std::unordered_map<DrmPlane *, std::unique_ptr<DrmPipelineLayer>> m_planeLayerMap;
    std::unordered_map<DrmCrtc *, std::unique_ptr<DrmPipelineLayer>> m_legacyLayerMap, m_legacyCursorLayerMap;
    QList<DrmObject *> m_allObjects;
    QList<DrmPipeline *> m_pipelines;
    QList<DrmOutput *> m_drmOutputs;
    std::unordered_map<DrmPipeline *, std::shared_ptr<OutputFrame>> m_pendingModesetFrames;
    bool m_inModeset = false;
    QTimer m_delayedModesetTimer;
    std::vector<std::unique_ptr<DrmLease>> leases;
    std::vector<int> m_defunctCommits;

    int fd() const { return m_fd; }
    void outputAdded(DrmOutput *output) { note("screen added", {int(output->m_connector->number)}); }
    void outputRemoved(DrmOutput *output)
    {
        note("screen removed", {int(output->m_connector->number)});
        std::erase_if(leases, [output](const auto &lease) { return lease->m_outputs.contains(output); });
    }
    void initDrmResources();
    bool updateOutputs();
    void removeOutputs();
    void removeOutput(DrmOutput *output);
    DrmOutput *findOutput(quint32 connector);
    std::expected<void, OutputError> checkCrtcAssignment(QList<DrmConnector *> connectors, const QList<DrmCrtc *> &crtcs, std::chrono::steady_clock::time_point deadline);
    std::expected<void, OutputError> testPendingConfiguration();
    void revertPendingConfiguration();
    void keepPendingConfiguration();
    QList<DrmPipeline *> unleasedPipelines() const;
    bool leavesFor(const QList<DrmOutput *> &outputs);
    void startOver();
    void lookAgain();
    std::expected<void, OutputError> testPipelines();
    std::unique_ptr<DrmLease> leaseOutputs(const QList<DrmOutput *> &outputs);
    void releaseUnusedBuffers();
    bool isIdle() const;
    bool needsModeset() const;
    void maybeModeset(DrmPipeline *pipeline, const std::shared_ptr<OutputFrame> &frame);
    void doModeset();
    QList<DrmObject *> unusedModesetObjects() const;
    void releaseBuffers();
    void createLayers();
    void assignOutputLayers();
};

void DrmPipeline::forgetShownCrtc(DrmGpu *gpu, const DrmCrtc *crtc)
{
    for (DrmPipeline *pipeline : std::as_const(gpu->m_pipelines)) {
        pipeline->m_shownCrtc = pipeline->m_shownCrtc == crtc ? nullptr : pipeline->m_shownCrtc;
    }
}
void DrmPipeline::describe(std::vector<int> &into) const
{
    into.insert(into.end(), {-9, int(m_connector->number), m_pending.crtc ? int(m_pending.crtc->number) : -1, m_pending.enabled, m_pending.active, m_pending.needsModeset});
    for (const DrmPipelineLayer *layer : m_pending.layers) {
        into.insert(into.end(), {layer ? layer->number : -99, layer && layer->enabled, layer && layer->output == m_output, layer && layer->plain});
    }
}

std::expected<void, OutputError> DrmPipeline::commitPipelines(const QList<DrmPipeline *> &pipelines, DrmGpu *gpu, CommitMode mode, const QList<DrmObject *> &unusedObjects)
{
    std::vector<int> all;
    int active = 0;
    bool possible = true;
    for (const DrmPipeline *pipeline : pipelines) {
        if (pipeline->activePending()) {
            ++active;
            possible = possible && !(kernel.connector(pipeline->m_connector->number).cannot >> pipeline->crtc()->pipeIndex() & 1);
        }
    }
    possible = possible && active <= kernel.most + (gpu->m_forceLowBandwidthMode ? kernel.moreWithLess : 0);
    if (journal) {
        all = {int(mode), gpu->m_forceLowBandwidthMode};
        for (const DrmPipeline *pipeline : pipelines) {
            pipeline->describe(all);
        }
        all.push_back(-8);
        for (const DrmObject *object : unusedObjects) {
            all.push_back(object->number);
        }
        note(mode == CommitMode::CommitModeset ? "modeset" : "test", all);
    }
    const uint32_t mood = kernel.says(++kernel.asked);
    if (mood % 100 < kernel.moody) {
        static constexpr OutputErrorCode codes[]{OutputErrorCode::Other, OutputErrorCode::Other, OutputErrorCode::Other, OutputErrorCode::ColorPipeline, OutputErrorCode::Scaling, OutputErrorCode::OtherHardwareLimitation,
                                                 OutputErrorCode::Other, OutputErrorCode::Other, OutputErrorCode::NoPermission, OutputErrorCode::InvalidApiUsage};
        return std::unexpected(OutputError{codes[mood / 100 % (kernel.strict ? 10 : 8)], QString::number(kernel.asked)});
    }
    if (!possible) {
        return std::unexpected(OutputError{OutputErrorCode::Other, QString::number(kernel.asked)});
    }
    if (mode == CommitMode::TestAllowModeset) {
        for (DrmPipeline *pipeline : pipelines) {
            pipeline->m_pending.needsModeset = kernel.says(-kernel.asked) % 3 != 0;
        }
    } else if (mode == CommitMode::CommitModeset) {
        for (auto &plane : kernel.planes) {
            plane.crtc = 0;
        }
        for (auto &connector : kernel.connectors) {
            if (std::ranges::any_of(unusedObjects, [&](const DrmObject *object) { return object->number == connector.id; })) {
                connector.crtc = 0;
            }
        }
        for (DrmPipeline *pipeline : pipelines) {
            pipeline->m_next.needsModeset = pipeline->m_pending.needsModeset = false;
            pipeline->m_shownCrtc = pipeline->activePending() ? pipeline->crtc() : nullptr;
            kernel.connector(pipeline->m_connector->number).crtc = pipeline->activePending() ? pipeline->crtc()->number : 0;
            if (pipeline->activePending() && pipeline->crtc()->primary) {
                kernel.plane(pipeline->crtc()->primary->number).crtc = pipeline->crtc()->number;
            }
        }
    }
    return {};
}

#ifdef ORIGINAL
// What the original doesn't do: a screen that is on gives up its CRTC before the lease, and not with it.
bool DrmGpu::leavesFor(const QList<DrmOutput *> &outputs)
{
    bool inUse = false;
    for (DrmOutput *output : outputs) {
        for (DrmPipeline *pipeline : std::as_const(m_pipelines)) {
            const DrmCrtc *const crtc = output->pipeline()->crtc();
            inUse |= crtc && pipeline->isActiveOn(crtc) && !pipeline->output()->lease();
        }
    }
    if (!m_atomicModeSetting || !inUse) {
        return false;
    }
    for (DrmOutput *output : outputs) {
        output->pipeline()->m_pending.enabled = false;
        output->pipeline()->m_pending.crtc = nullptr;
    }
    assignOutputLayers();
    for (DrmPipeline *pipeline : std::as_const(m_pipelines)) {
        if (!pipeline->output()->lease()) {
            pipeline->m_next = pipeline->m_pending;
        }
    }
    m_forceModeset = true;
    maybeModeset(nullptr, nullptr);
    return true;
}
#include "crtcs-old.inc"
#else
#include "crtcs-new.inc"
#endif

// A card from the moment it is found, and what happens to it.
struct Life
{
    std::unique_ptr<DrmGpu> gpu = std::make_unique<DrmGpu>();
    std::vector<std::shared_ptr<OutputFrame>> frames;

    explicit Life(const Kernel &start, bool modifiers)
    {
        kernel = start;
        theClock = Clock{};
        inAnyOrder = 0;
        gpu->m_addFB2ModifiersSupported = modifiers;
        gpu->initDrmResources();
        gpu->updateOutputs();
        gpu->createLayers();
    }
    ~Life()
    {
        gpu->leases.clear();
        gpu->removeOutputs();
    }

    bool configure(const Event &event)
    {
        int i = 0;
        for (DrmOutput *output : std::as_const(gpu->m_drmOutputs)) {
            if (!output->lease()) {
                const uint32_t wish = event.bits >> 3 * i++ & 7;
                output->m_pipeline->setEnable(wish);
                output->m_pipeline->setActive(wish > 1);
                output->tradeoff = BackendOutput::ColorPowerTradeoff(event.accurate && wish == 7);
            }
        }
        const auto result = gpu->testPendingConfiguration();
        note("configured", {result ? -1 : int(result.error().code), result ? 0 : int(qHash(result.error().message)), gpu->m_forceLowBandwidthMode});
        if (result) {
            for (DrmPipeline *pipeline : std::as_const(gpu->m_pipelines)) {
                pipeline->applyPendingChanges();
            }
        } else if (!event.keepsWrong) { // whoever asked forgets it
            gpu->revertPendingConfiguration();
        }
        gpu->releaseUnusedBuffers();
        return result.has_value();
    }

    void happen(const Event &event)
    {
        const auto &outputs = gpu->m_drmOutputs;
        switch (event.what) {
        case 0: configure(event); break;
        case 1:
            if (!kernel.connectors.empty()) {
                auto &connector = kernel.connectors[event.which % kernel.connectors.size()];
                connector.connected = event.bits & 1;
                connector.badLink = !(event.bits >> 1 & 7);
                if (!(event.bits >> 4 & 7)) { // a dock comes or goes
                    if (event.bits & 1) {
                        kernel.connectors.push_back(connector);
                        kernel.connectors.back().id = 2000 + ++kernel.lastDock;
                        kernel.connectors.back().crtc = 0;
                    } else {
                        kernel.connectors.erase(kernel.connectors.begin() + event.which % kernel.connectors.size());
                    }
                }
            }
            gpu->updateOutputs();
            break;
        case 2: {
            QList<DrmOutput *> wanted;
            for (int i = 0; i < outputs.size(); ++i) {
                if (event.bits >> i & 1) {
                    wanted << outputs[i];
                }
            }
            if (auto lease = gpu->leaseOutputs(wanted)) {
                gpu->leases.push_back(std::move(lease));
            }
            break;
        }
        case 3:
            if (!gpu->leases.empty()) {
                gpu->leases.erase(gpu->leases.begin() + event.which % gpu->leases.size());
            }
            break;
        case 4:
            if (!kernel.lessees.empty()) { // the program has gone away
                kernel.lessees.erase(kernel.lessees.begin() + event.which % kernel.lessees.size());
            }
            gpu->updateOutputs();
            break;
        case 5:
            gpu->releaseBuffers();
            gpu->createLayers();
            break;
        case 6:
            for (DrmPipeline *pipeline : std::as_const(gpu->m_pipelines)) {
                if (event.bits & 1 << frames.size() % 16) {
                    pipeline->thread.pending = !(event.bits >> 20 & 15);
                    pipeline->m_modesetPresentPending = true;
                    for (DrmPipelineLayer *layer : pipeline->layers()) {
                        layer->plain = event.bits >> 16 & 1;
                    }
                    frames.push_back(std::make_shared<OutputFrame>(int(frames.size() % 100)));
                    gpu->maybeModeset(pipeline, frames.back());
                }
            }
            break;
        }
        if (std::exchange(gpu->m_delayedModesetTimer.running, false)) {
            gpu->doModeset();
        }
        if (std::exchange(gpu->backend.wantsUpdate, false)) {
            gpu->updateOutputs();
        }
        std::erase_if(gpu->leases, [](const auto &lease) { return lease->unwanted; });
        std::vector<int> state{gpu->m_atomicModeSetting, gpu->m_forceLowBandwidthMode, gpu->m_forceModeset, gpu->needsModeset(), int(theClock.time), int(inAnyOrder), int(gpu->m_crtcs.size()), int(gpu->m_allObjects.size())};
        for (const DrmPipeline *pipeline : std::as_const(gpu->m_pipelines)) {
            pipeline->describe(state);
        }
        note("state", state);
    }
};
