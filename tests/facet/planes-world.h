// A pretend computer for planes.cpp: displays with layers, windows, buffers and graphics cards that say yes or no at random.
// Everything that the compositor does to them is written down in order.
#pragma once
#include <QtCore>
#include <QtGui/QVector2D>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <deque>
#include <expected>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <ranges>
#include <span>
#include <sys/stat.h>
#include <unordered_map>
#include <unordered_set>

#include "compare.h"
#include "core/output.h"
#include "core/outputlayer.h"
#include "core/rect.h"
#include "core/region.h"
#include "effect/globals.h"

#undef qCDebug
#define qCDebug(category, ...) QNoDebug()
#undef qCWarning
#define qCWarning(category, ...) QNoDebug()
#define fTraceDuration(...)
#define KWIN_BUILD_SCREENLOCKER 0
// So that a timer goes off when the test wants it to.
#define QTimer Alarm

using namespace std::chrono_literals;

namespace KWin
{

struct Entry
{
    const char *what;
    std::array<double, 7> numbers;
    bool operator==(const Entry &other) const
    {
        return !strcmp(what, other.what) && std::ranges::equal(numbers, other.numbers, [](double a, double b) { return a == b || (std::isnan(a) && std::isnan(b)); });
    }
};
// What one side of the comparison does, and the answers it gets.
struct Journal
{
    std::vector<Entry> entries;
    std::mt19937 dice;
    int refusals = 0; // how many of eight attempts fail
    const char *only = nullptr; // the only thing that fails
};
inline Journal *journal = nullptr;
inline bool writing = true;
inline void note(const char *what, std::initializer_list<double> numbers = {})
{
    if (writing) {
        journal->entries.push_back({what, {}});
        std::ranges::copy(numbers, journal->entries.back().numbers.begin());
    }
}
inline void note(const char *what, double number, const RectF &r) { note(what, {number, r.left(), r.top(), r.right(), r.bottom()}); }
// Something that can fail, and does so for both sides.
inline bool works(const char *what, double number = 0)
{
    const bool yes = !writing || int(journal->dice() % 8) >= journal->refusals || (journal->only && strcmp(journal->only, what));
    note(what, {number, double(yes)});
    return yes;
}

using Outcome = std::expected<void, OutputError>;
inline Outcome outcome(bool yes) { return yes ? Outcome() : std::unexpected(OutputError{OutputErrorCode::Other, {}}); }

struct TransferFunction
{
    enum Type { linear, gamma22 };
    TransferFunction(Type type = gamma22, double minLuminance = 0, double maxLuminance = 100) : type(type), minLuminance(minLuminance), maxLuminance(maxLuminance) { }
    Type type;
    double minLuminance, maxLuminance;
};
struct ColorDescription
{
    int number = 0;
    double reference = 100;
    std::optional<double> most;
    TransferFunction function;
    double referenceLuminance() const { return reference; }
    std::optional<double> maxHdrLuminance() const { return most; }
    TransferFunction transferFunction() const { return function; }
    std::shared_ptr<ColorDescription> withHdrMetadata(double reference, double most) const
    {
        return std::make_shared<ColorDescription>(ColorDescription{number, reference, most, function});
    }
    std::shared_ptr<ColorDescription> withTransferFunction(const TransferFunction &function) const
    {
        return std::make_shared<ColorDescription>(ColorDescription{number, reference, most, function});
    }
};
using Color = std::shared_ptr<ColorDescription>;
enum class RenderingIntent { Perceptual, AbsoluteColorimetricNoAdaptation };
struct ColorPipeline
{
    enum class InputType { FixedPoint, FloatingPoint };
    double number = -1;
    bool identity = true;
    bool isIdentity() const { return identity; }
    static ColorPipeline create(const Color &from, const Color &to, RenderingIntent intent, InputType type)
    {
        return {from->number * 1000 + to->number * 10 + int(intent) * 2 + int(type) + (to->function.type == TransferFunction::linear ? 0.5 : 0), from->number == to->number};
    }
};

enum class Tradeoff { PreferEfficiency, PreferAccuracy };
struct FormatInfo
{
    uint32_t bitsPerColor, alphaBits, bitsPerPixel;
    bool floatingPoint;
    uint32_t drmFormat = 0;
    static inline std::map<uint32_t, FormatInfo> all;
    static std::optional<FormatInfo> get(uint32_t format)
    {
        const auto it = all.find(format);
        return it == all.end() ? std::nullopt : std::optional(it->second);
    }
};
struct Formats
{
    int number = 0;
    bool containsFormat(uint32_t format, uint64_t modifier) const { return (format + modifier + number) % 4 != 0; }
};

struct DrmDevice
{
    dev_t number;
    dev_t deviceId() const { return number; }
};
struct EglDisplay
{
    bool software;
    bool isSoftwareRenderer() const { return software; }
};
struct RenderDevice
{
    dev_t number;
    EglDisplay display;
    dev_t deviceId() const { return number; }
    const EglDisplay *eglDisplay() const { return &display; }
};
struct GpuManager
{
    std::vector<std::unique_ptr<RenderDevice>> devices;
    static GpuManager *self()
    {
        static GpuManager manager;
        return &manager;
    }
    const std::vector<std::unique_ptr<RenderDevice>> &renderDevices() const { return devices; }
    RenderDevice *compatibleRenderDevice(dev_t number) const
    {
        const auto it = std::ranges::find(devices, number, [](const auto &device) { return device->number; });
        return it == devices.end() ? nullptr : it->get();
    }
    // Some displays belong to a card that can't draw, and another one draws for it.
    RenderDevice *compatibleRenderDevice(DrmDevice *device) const { return compatibleRenderDevice(device->number % 10); }
    RenderDevice *softwareDevice() const { return nullptr; }
};

struct DmaBuf
{
    dev_t device;
    uint32_t format;
    uint64_t modifier;
};
struct GraphicsBuffer
{
    std::optional<DmaBuf> attributes;
    const DmaBuf *dmabufAttributes() const { return attributes ? &*attributes : nullptr; }
};
struct Fence
{
    int duplicate() const { return 7; }
};

struct RenderView;
struct Item
{
    virtual ~Item() = default;
    int number = 0;
    RectF area, bounds;
    PresentationModeHint hint = PresentationModeHint::VSync;
    QList<Item *> children;
    bool visible = true;
    RectF rect() const { return area; }
    RectF boundingRect() const { return bounds; }
    PresentationModeHint presentationHint() const { return hint; }
    QList<Item *> childItems() const { return children; }
    RectF mapToView(const RectF &rect, const RenderView *) const { return rect.translated(QPointF(number * 100.25, 40)); }
};
struct CursorItem : Item
{
};
struct SurfaceItem : Item
{
    std::optional<GraphicsBuffer> content;
    Color color;
    OutputTransform turn;
    GraphicsBuffer *buffer() { return content ? &*content : nullptr; }
    Fence syncFd() const { return {}; }
    RectF bufferSourceBox() const { return area.translated(QPointF(1, 2)); }
    OutputTransform bufferTransform() const { return turn; }
    const Color &colorDescription() const { return color; }
    RenderingIntent renderingIntent() const { return RenderingIntent::Perceptual; }
    ContentType contentType() const { return ContentType::Video; }
    void setScanoutHint(DrmDevice *device, const Formats &formats) { note("hint", {double(number), device ? double(device->number) : -1, double(formats.number)}); }
};

struct Alarm
{
    std::function<void()> callback;
    int number = 0;
    ~Alarm() { note("timer gone"); }
    void setSingleShot(bool) { }
    void setInterval(int) { }
    void start() { }
    void start(int) { }
    void stop() { note("timer stops"); }
    void timeout() { }
};

struct OutputFrame;
struct RenderTarget
{
    Rect area;
    Rect transformedRect() const { return area; }
};
struct BeginInfo
{
    RenderTarget renderTarget;
    Region repaint;
};
struct OutputLayer
{
    int number;
    OutputLayerType kind;
    int least, most, place;
    QList<QSize> sizes;
    DrmDevice *device;
    bool enabled = false, scheduled = false;
    Region repaints;
    Rect target;

    OutputLayerType type() const { return kind; }
    int minZpos() const { return least; }
    int maxZpos() const { return most; }
    int zpos() const { return place; }
    void setZpos(int to) { place = to; }
    QList<QSize> recommendedSizes() const { return sizes; }
    DrmDevice *scanoutDevice() const { return device; }
    void setScanoutCandidate(SurfaceItem *item) { note("candidate", {double(number), item ? double(item->number) : -1}); }
    void setTargetRect(const Rect &rect) { note("target", number, target = rect); }
    Rect targetRect() const { return target; }
    void setSourceRect(const RectF &rect) { note("source", number, rect); }
    RectF sourceRect() const { return {}; }
    void setHotspot(const QPointF &spot) { note("hotspot", {double(number), spot.x(), spot.y()}); }
    void setEnabled(bool yes) { note("enable", {double(number), double(enabled = yes)}); }
    bool isEnabled() const { return enabled; }
    void setBufferTransform(const OutputTransform &turn) { note("buffer turn", {double(number), double(turn.kind())}); }
    void setOffloadTransform(const OutputTransform &turn) { note("offload turn", {double(number), double(turn.kind())}); }
    void setColor(const Color &color, RenderingIntent intent, const ColorPipeline &pipeline)
    {
        note("color", {double(number), double(color->number), color->reference, color->most.value_or(-1), double(intent), pipeline.number});
    }
    void setRequiredAlphaBits(uint32_t bits) { note("alpha", {double(number), double(bits)}); }
    bool preparePresentationTest() { return works("prepare", number); }
    bool earlyScanoutChecks() { return works("early", number); }
    bool importScanoutBuffer(GraphicsBuffer *, int, const std::shared_ptr<OutputFrame> &) { return works("import", number); }
    Formats supportedDrmFormats() const { return {number}; }
    Formats supportedAsyncDrmFormats() const { return {number + 1}; }
    bool needsRepaint() const { return scheduled || !repaints.isEmpty(); }
    Region deviceRepaints() const { return repaints; }
    void resetRepaints()
    {
        note("reset", {double(number)});
        repaints = Region();
        scheduled = false;
    }
    std::optional<BeginInfo> beginFrame(OutputFrame *frame)
    {
        if (!works(frame ? "begin" : "begin alone", number)) {
            return std::nullopt;
        }
        return BeginInfo{{Rect(0, 0, 500, 500)}, Region(3, 3, 5, 5)};
    }
    bool endFrame(const Region &rendered, const Region &damaged, OutputFrame *)
    {
        note("rendered", number, rendered.boundingRect());
        note("damaged", number, damaged.boundingRect());
        return works("end", number);
    }
    void repaintScheduled() { }
};

struct RenderLoop
{
    int number;
    int rate;
    std::chrono::nanoseconds next{0};
    Item *driver = nullptr;
    void prepareNewFrame() { note("prepare new frame"); }
    void newFramePrepared() { note("new frame prepared"); }
    std::chrono::nanoseconds nextPresentationTimestamp() const { return next; }
    Item *repaintDriver() const { return driver; }
    int refreshRate() const { return rate; }
    void scheduleRepaint() { note("schedule"); }
};
struct CpuRenderTimeQuery
{
    void end() { note("time"); }
};
struct OutputFrame
{
    OutputFrame(RenderLoop *, std::chrono::nanoseconds duration) : duration(duration) { note("frame", {double(duration.count())}); }
    std::chrono::nanoseconds duration;
    std::optional<double> light, dim, headroom;
    PresentationMode mode = PresentationMode::VSync;
    std::chrono::nanoseconds refreshDuration() const { return duration; }
    void setBrightness(double value) { note("brightness", {*(light = value)}); }
    void setDimmingFactor(double value) { note("dimming", {*(dim = value)}); }
    void setArtificialHdrHeadroom(double value) { note("headroom", {*(headroom = value)}); }
    std::optional<double> brightness() const { return light; }
    std::optional<double> dimmingFactor() const { return dim; }
    std::optional<double> artificialHdrHeadroom() const { return headroom; }
    void setContentType(ContentType type) { note("content", {double(type)}); }
    void setPresentationMode(PresentationMode value) { note("mode", {double(mode = value)}); }
    PresentationMode presentationMode() const { return mode; }
    void addRenderTimeQuery(std::unique_ptr<CpuRenderTimeQuery> &&) { }
};
struct BrightnessDevice
{
    int steps;
    int brightnessSteps() const { return steps; }
};

struct LogicalOutput
{
    RectF area;
    RectF geometryF() const { return area; }
};
struct BackendOutput
{
    enum class BrightnessReason { AutomaticBrightness, Other };
    enum class EdrPolicy { Never, Always };
    enum class Capability { Vrr = 1, Tearing = 2 };
    Q_DECLARE_FLAGS(Capabilities, Capability)

    RenderLoop loop;
    std::optional<double> now;
    double wish = 1, dimWish = 1, dimNow = 1, headroom = 1, mostHeadroom = 1;
    bool enabled = true, hdr = false, internal = false, headset = false, overlays = false, postBlend = false;
    std::optional<BrightnessDevice> light;
    BrightnessReason reason = BrightnessReason::Other;
    EdrPolicy edr = EdrPolicy::Never;
    Capabilities can;
    VrrPolicy vrr = VrrPolicy::Never;
    std::optional<uint32_t> slowest;
    OutputTransform turn;
    double zoom = 1;
    QPoint offset;
    QSize pixels;
    std::shared_ptr<ColorDescription> color, layerColor, blendColor;
    DrmDevice *device = nullptr;
    QList<OutputLayer *> layers;

    QString name() const { return {}; }
    RenderLoop *renderLoop() { return &loop; }
    uint32_t refreshRate() const { return loop.rate; }
    std::optional<double> currentBrightness() const { return now; }
    double brightnessSetting() const { return wish; }
    double dimming() const { return dimWish; }
    double currentDimming() const { return dimNow; }
    bool highDynamicRange() const { return hdr; }
    bool isInternal() const { return internal; }
    bool isEnabled() const { return enabled; }
    bool isNonDesktop() const { return headset; }
    BrightnessDevice *brightnessDevice() const { return light ? const_cast<BrightnessDevice *>(&*light) : nullptr; }
    BrightnessReason lastBrightnessAdjustmentReason() const { return reason; }
    Capabilities capabilities() const { return can; }
    VrrPolicy vrrPolicy() const { return vrr; }
    EdrPolicy edrPolicy() const { return edr; }
    double maxPossibleArtificialHdrHeadroom() const { return mostHeadroom; }
    double artificialHdrHeadroom() const { return headroom; }
    std::optional<uint32_t> minVrrRefreshRateHz() const { return slowest; }
    bool recommendsOverlayUse() const { return overlays; }
    OutputTransform transform() const { return turn; }
    double scale() const { return zoom; }
    QPoint deviceOffset() const { return offset; }
    QSize modeSize() const { return pixels; }
    QSize pixelSize() const { return turn.map(pixels); }
    const Color &colorDescription() const { return color; }
    const Color &layerBlendingColor() const { return layerColor; }
    const Color &blendingColor() const { return blendColor; }
    DrmDevice *scanoutDevice() const { return device; }
    bool setPostBlendPipeline(const ColorPipeline &pipeline, const Color &color)
    {
        note("post blend", {pipeline.number, color->function.maxLuminance});
        return postBlend;
    }
    void resetPostBlendPipeline() { note("no post blend"); }
    Outcome testPresentation(const std::shared_ptr<OutputFrame> &) { return outcome(works("test")); }
    Outcome present(QList<OutputLayer *> list, const std::shared_ptr<OutputFrame> &frame)
    {
        std::ranges::sort(list, {}, &OutputLayer::number);
        for (OutputLayer *layer : list) {
            note("update", {double(layer->number), double(layer->enabled), double(layer->place)});
        }
        const bool yes = works("present");
        if (yes) {
            now = frame->light;
            dimNow = *frame->dim;
            headroom = *frame->headroom;
        }
        return outcome(yes);
    }
    Outcome presentAsync(OutputLayer *layer, std::optional<std::chrono::nanoseconds> delay)
    {
        note("delay", {delay ? double(delay->count()) : -1});
        return outcome(works("present alone", layer->number));
    }
    void repairPresentation() { note("repair"); }
};

struct RenderView
{
    RenderView(int number, OutputLayer *layer) : number(number), m_layer(layer) { }
    virtual ~RenderView() { note("view gone", {double(number)}); }
    int number;
    OutputLayer *m_layer;
    RectF area;
    double zoom = 1;
    QPoint offset;
    OutputLayer *layer() const { return m_layer; }
    void setLayer(OutputLayer *layer) { note("layer", {double(number), double((m_layer = layer)->number)}); }
    virtual bool isVisible() const { return true; }
    virtual SurfaceItem *scanoutCandidate() const { return nullptr; }
    virtual RectF viewport() const { return area; }
    double scale() const { return zoom; }
    QPoint renderOffset() const { return offset; }
    QPointF hotspot() const { return QPointF(3.25, number); }
    double desiredHdrHeadroom() const
    {
        note("wants headroom", {double(number)});
        return 1.75;
    }
    Region collectDamage()
    {
        note("collect", {double(number)});
        return Region(10 * number, 0, 20, 30);
    }
    void paint(const RenderTarget &, const QPoint &offset, const Region &region) { note("paint", number + offset.x() / 1000.0, region.boundingRect()); }
    void setExclusive(bool yes) { note("exclusive", {double(number), double(yes)}); }
};
struct SceneView : RenderView
{
    using RenderView::RenderView;
    void setNextPresentationTimestamp(std::chrono::nanoseconds time, uint32_t rate, Item *driver) { note("next", {double(time.count()), double(rate), double(driver ? driver->number : -1)}); }
    void prePaint(OutputFrame *) { note("before"); }
    void postPaint() { note("after"); }
};
struct ItemView : RenderView
{
    ItemView(SceneView *parent, Item *item, LogicalOutput *, BackendOutput *, OutputLayer *layer) : RenderView(100 + item->number, layer), m_item(item)
    {
        zoom = parent->zoom;
        note("view", {double(number), double(layer->number)});
    }
    Item *m_item;
    Item *item() const { return m_item; }
    bool isVisible() const override { return m_item->visible; }
    RectF viewport() const override { return m_item->mapToView(m_item->bounds, this); }
    SurfaceItem *scanoutCandidate() const override { return dynamic_cast<SurfaceItem *>(m_item); }
    void setUnderlay(bool yes) { note("underlay", {double(number), double(yes)}); }
    bool needsRepaint() const { return m_item->number % 2; }
};
struct ItemTreeView : ItemView
{
    using ItemView::ItemView;
};

struct Window
{
    bool fullScreen = false, sync = false, tears = false;
    RectF area;
    SurfaceItem *surface = nullptr;
    bool isFullScreen() const { return fullScreen; }
    RectF frameGeometry() const { return area; }
    SurfaceItem *surfaceItem() const { return surface; }
    bool wantsAdaptiveSync() const { return sync; }
    bool wantsTearing(bool asked) const { return tears || asked; }
};
struct WorkspaceScene
{
    Item container;
    QList<Item *> candidates;
    Item *containerItem() { return &container; }
    QList<Item *> layerCandidates(ssize_t most) const
    {
        note("candidates", {double(most)});
        return candidates.size() > most ? QList<Item *>{const_cast<Item *>(&container)} : candidates;
    }
    void frame(SceneView *view, OutputFrame *) { note("shown", {double(view->number)}); }
};

struct Driver
{
    bool running = false;
    bool isRunning() const { return running; }
    void advanceToNextFrame(std::chrono::nanoseconds time) { note("advance", {double(time.count())}); }
};
struct Backend
{
    QList<OutputLayer *> compatibleOutputLayers(BackendOutput *output) const { return output->layers; }
};

// Everything that there is, once for each side.
struct World
{
    std::deque<OutputLayer> layers;
    std::deque<std::unique_ptr<Item>> items;
    WorkspaceScene scene;
    BackendOutput output;
    LogicalOutput logical;
    std::optional<Window> window;
    Driver driver;
    Backend backend;
    bool allowsTearing = true;
    Journal journal;
};
inline World *world = nullptr;
inline QList<BackendOutput *> allOutputs, rememberedOutputs;
struct OutputConfigurationStore
{
    static QList<BackendOutput *> expectedOutputs(const QList<BackendOutput *> &) { return rememberedOutputs; }
};

struct Application
{
    WorkspaceScene *scene() { return &world->scene; }
    Application *outputBackend() { return this; }
    QList<BackendOutput *> outputs() const { return allOutputs; }
};
inline Application *kwinApp()
{
    static Application application;
    return &application;
}
struct Workspace
{
    Window *activeWindow() { return world->window ? &*world->window : nullptr; }
    LogicalOutput *findOutput(BackendOutput *) { return &world->logical; }
};
inline Workspace *workspace()
{
    static Workspace space;
    return &space;
}
struct Options
{
    bool allowTearing() const { return world->allowsTearing; }
};
inline Options theOptions, *options = &theOptions;

// What both compositors have and doesn't differ.
struct CompositorBase
{
    Backend *m_backend = &world->backend;
    Driver *m_renderLoopDrivenAnimationDriver = &world->driver;
    BackendOutput *findOutput(RenderLoop *) const { return &world->output; }
    void connect(OutputLayer *, void (OutputLayer::*)(), Alarm *, void (Alarm::*)()) { note("timer"); }
    void connect(Alarm *timer, void (Alarm::*)(), RenderView *, auto callback) { timer->callback = callback; }
};

}
Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::BackendOutput::Capabilities)
