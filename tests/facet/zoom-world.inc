// Everything around the magnifier, for tests/facet/zoom.cpp. It's there once for each side.
struct ScreenPrePaintData
{
    int mask = 0;
    int view = 0; // here the time that has gone by
};
struct RenderTarget;
struct RenderViewport;
struct GLTexture { };
struct GLFramebuffer { };
struct GLShader { };
struct ColorDescription
{
    inline static const std::shared_ptr<ColorDescription> sRGB;
};
struct LogicalOutput
{
    Rect rect;
    Rect geometry() const { return rect; }
};
struct AnimationClock
{
    std::chrono::milliseconds tick(int time) const { return std::chrono::milliseconds(time); }
    void reset();
};
struct QAction : Sender
{
    QAction(void * = nullptr) { }
    void setObjectName(const QString &name);
    void setText(const QString &) { }
    void triggered() { }
};
struct QTimer : Sender
{
    void setInterval(std::chrono::milliseconds) { }
    void setSingleShot(bool) { }
    void start();
    void timeout() { }
};
struct QTimeLine : Sender
{
    enum State { NotRunning, Running };
    State now = NotRunning;
    State state() const { return now; }
    void setDuration(int) { }
    void setFrameRange(int, int) { }
    void start() { now = Running; }
    void stop() { now = NotRunning; }
    void frameChanged(int) { }
};
struct KGlobalAccel
{
    static void setGlobalShortcut(auto &&...) { }
    static void setInverseShortcutActions(auto &&...) { }
};
struct KStandardActions
{
    template<typename To, typename Call>
    static QAction *make(const char *name, To *to, Call call)
    {
        auto *action = new QAction;
        action->setObjectName(QLatin1StringView(name));
        Sender::connect(action, &QAction::triggered, to, call);
        return action;
    }
    static QAction *zoomIn(auto *to, auto call, void *) { return make("in", to, call); }
    static QAction *zoomOut(auto *to, auto call, void *) { return make("out", to, call); }
    static QAction *actualSize(auto *to, auto call, void *) { return make("off", to, call); }
};
// A clock that nobody sets, with the names of QTime
struct Moment
{
    int64_t count = -1;
    bool isNull() const { return count < 0; }
    int64_t msecsTo(const Moment &other) const { return other.count - count; }
};
struct TextCaretTracker : Sender
{
    TextCaretTracker();
    ~TextCaretTracker();
    std::optional<RectF> caret() const;
    void moved(const QPointF &) { }
};
struct FocusTracker : Sender
{
    FocusTracker();
    ~FocusTracker();
    void moved(const QPointF &) { }
};
struct EffectWindow : Sender
{
    void windowDamaged() { }
};
enum class PinchDirection { Expanding, Contracting };
enum PointerAxisDirection { PointerAxisDown, PointerAxisUp };

struct EffectsHandler : Sender
{
    std::vector<std::unique_ptr<LogicalOutput>> all;
    QSize size;
    QPointF pointer;
    int repaints = 0, frames = 0;
    std::function<void(qreal)> pinches[2];
    QAction *pinched = nullptr, *axis[2] = {};
    EffectWindow window;

    void windowAdded(EffectWindow *) { }
    void screenRemoved(LogicalOutput *) { }
    void mouseChanged(const QPointF &, const QPointF &) { }
    int config() const { return 0; }
    QList<EffectWindow *> stackingOrder() { return {&window}; }
    void registerTouchpadPinchShortcut(PinchDirection direction, int, QAction *action, const std::function<void(qreal)> &call)
    {
        pinches[int(direction)] = call;
        pinched = action;
    }
    void registerAxisShortcut(Qt::KeyboardModifiers, PointerAxisDirection direction, QAction *action) { axis[direction] = action; }
    void addRepaintFull() { ++repaints; }
    void makeOpenGLContextCurrent() { }
    void prePaintScreen(ScreenPrePaintData &) { ++frames; }
    void postPaintScreen() { ++frames; }
    QPointF cursorPos() const { return pointer; }
    QSize virtualScreenSize() const { return size; }
    QList<LogicalOutput *> screens() const
    {
        QList<LogicalOutput *> result;
        for (const auto &output : all) {
            result << output.get();
        }
        return result;
    }
    // The closest one, as Workspace::outputAt
    LogicalOutput *screenAt(const QPoint &pos) const
    {
        LogicalOutput *best = nullptr;
        double least = 0;
        for (const auto &output : all) {
            const Rect &geometry = output->rect;
            const double x = double(std::clamp(pos.x(), geometry.left(), geometry.right() - 1)) - pos.x();
            const double y = double(std::clamp(pos.y(), geometry.top(), geometry.bottom() - 1)) - pos.y();
            if (!best || x * x + y * y < least) {
                least = x * x + y * y;
                best = output.get();
            }
        }
        return best;
    }
};

struct World
{
    Settings settings;
    Moment time;
    std::optional<RectF> typing; // where somebody types
    bool withPointer = false; // somebody zooms with the wheel or the fingers
    std::map<QString, QAction *> actions;
    TextCaretTracker *caret = nullptr;
    FocusTracker *focus = nullptr;
    int started = 0, rested = 0, saved = 0;
    double initial = 0;
};
static World *world;
static EffectsHandler *effects;

void AnimationClock::reset() { ++world->rested; }
void QAction::setObjectName(const QString &name) { world->actions[name] = this; }
void QTimer::start() { ++world->started; }
std::optional<RectF> TextCaretTracker::caret() const { return world->typing; }
TextCaretTracker::TextCaretTracker() { world->caret = this; }
TextCaretTracker::~TextCaretTracker() { world->caret = nullptr; }
FocusTracker::FocusTracker() { world->focus = this; }
FocusTracker::~FocusTracker() { world->focus = nullptr; }
static Qt::KeyboardModifiers stringToKeyboardModifiers(const QString &text) { return Qt::KeyboardModifiers(text.toInt()); }

struct ZoomConfig
{
    static void instance(int) { }
    static ZoomConfig *self()
    {
        static ZoomConfig config;
        return &config;
    }
    void read() { }
    void save() { ++world->saved; }
    static double zoomFactor() { return world->settings.factor; }
    static double moveFactor() { return world->settings.moving; }
    static double pixelGridZoom() { return 15; }
    static double initialZoom() { return world->settings.initial; }
    static void setInitialZoom(double zoom) { world->initial = zoom; }
    static uint mouseTracking() { return world->settings.tracking; }
    static uint focusDelay() { return world->settings.delay; }
    static bool enableFocusTracking() { return world->settings.focus; }
    static bool enableTextCaretTracking() { return world->settings.caret; }
    static bool usePatternUpscaler() { return world->settings.upscaler; }
    static QString pointerAxisGestureModifiers() { return QString::number(world->settings.modifiers); }
};
static QString i18n(const char *text) { return QString::fromUtf8(text); }

struct Effect : Sender
{
    enum ReconfigureFlag { ReconfigureAll };
    Q_DECLARE_FLAGS(ReconfigureFlags, ReconfigureFlag)
    enum { PAINT_SCREEN_TRANSFORMED = 2 };
    virtual void reconfigure(ReconfigureFlags) = 0;
    virtual void prePaintScreen(ScreenPrePaintData &) = 0;
    virtual bool paintScreen(const RenderTarget &, const RenderViewport &, int, const Region &, LogicalOutput *) = 0;
    virtual void postPaintScreen() = 0;
    virtual bool isActive() const = 0;
    virtual int requestedEffectChainPosition() const = 0;
    static std::chrono::milliseconds animationTime(std::chrono::milliseconds time) { return std::chrono::milliseconds(std::max(int(time.count() * speed), 1)); }
};
