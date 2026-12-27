// Everything around the slide between virtual desktops, for tests/facet/slide.cpp: screens, desktops and windows that write down
// what happens to them.
struct VirtualDesktop
{
    QPoint place;
};
struct LogicalOutput
{
    Rect rect;
    Rect geometry() const { return rect; }
};
enum DataRole { WindowForceBackgroundContrastRole, WindowForceBlurRole };
struct EffectWindow
{
    enum { PAINT_DISABLED_BY_DESKTOP = 1 };
    // What each side has done with it
    struct Marks
    {
        int shown = 0, elevated = 0, data[2] = {};
        bool operator==(const Marks &) const = default;
    };
    LogicalOutput *output = nullptr;
    QList<VirtualDesktop *> desktops;
    bool wallpaper = false, dock = false;
    mutable Marks marks[2];

    LogicalOutput *screen() const { return output; }
    bool isOnAllDesktops() const { return desktops.isEmpty(); }
    bool isOnDesktop(VirtualDesktop *desktop) const { return desktops.isEmpty() || desktops.contains(desktop); }
    bool isDesktop() const { return wallpaper; }
    bool isDock() const { return dock; }
    void setData(int role, const QVariant &value) { marks[side].data[role] = value.toBool(); }
};
struct EffectWindowVisibleRef
{
    const EffectWindow *window = nullptr;
    int of = side;
    EffectWindowVisibleRef() = default;
    EffectWindowVisibleRef(const EffectWindow *window, int) : window(window) { add(1); }
    EffectWindowVisibleRef(const EffectWindowVisibleRef &other) : window(other.window), of(other.of) { add(1); }
    EffectWindowVisibleRef &operator=(const EffectWindowVisibleRef &other)
    {
        add(-1);
        window = other.window, of = other.of;
        add(1);
        return *this;
    }
    ~EffectWindowVisibleRef() { add(-1); }
    void add(int count)
    {
        if (window) {
            window->marks[of].shown += count;
        }
    }
};
struct ScreenPrePaintData
{
    int mask = 0;
    LogicalOutput *screen = nullptr;
    int view = 0; // here the time that has gone by
};
struct WindowPrePaintData
{
    void setTransformed() { }
};
struct WindowPaintData
{
    double x = 0, y = 0;
    WindowPaintData &operator+=(const QPoint &by) { return x += by.x(), y += by.y(), *this; }
};
struct RenderView;
struct RenderTarget { };
struct RenderViewport
{
    Rect mapToDeviceCoordinatesAligned(const Rect &rect) const { return rect; }
};
struct AnimationClock
{
    std::chrono::milliseconds tick(int time)
    {
        notes.push_back(1);
        return std::chrono::milliseconds(time);
    }
    void reset() { notes.push_back(2); }
};
struct Effect
{
    enum ReconfigureFlags { ReconfigureAll };
    enum { PAINT_SCREEN_TRANSFORMED = 4 };
    virtual ~Effect() = default;
    virtual void reconfigure(ReconfigureFlags) { }
    virtual void prePaintScreen(ScreenPrePaintData &) { }
    virtual bool paintScreen(const RenderTarget &, const RenderViewport &, int, const Region &, LogicalOutput *) { return true; }
    virtual void postPaintScreen() { }
    virtual void prePaintWindow(RenderView *, EffectWindow *, WindowPrePaintData &) { }
    virtual bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *, int, const Region &, WindowPaintData &) { return true; }
    virtual bool isActive() const { return false; }
    virtual int requestedEffectChainPosition() const { return 0; }
    static void connect(auto &&...) { } // the test calls the slots itself
};
struct SlideConfig
{
    static inline int across = 0, down = 0;
    static inline bool wallpaper = false;
    static void instance(int) { }
    static SlideConfig *self()
    {
        static SlideConfig all;
        return &all;
    }
    void read() { }
    static int horizontalGap() { return across; }
    static int verticalGap() { return down; }
    static bool slideBackground() { return wallpaper; }
};
struct EffectsHandler
{
    std::vector<std::unique_ptr<VirtualDesktop>> all;
    std::vector<std::unique_ptr<LogicalOutput>> outputs;
    std::vector<std::unique_ptr<EffectWindow>> windows;
    VirtualDesktop *now = nullptr;
    QPoint grid;
    QSize size;
    double factor = 1;
    bool around = false;
    int fails = -1; // which window can't be painted
    Effect *full[2] = {};

    void desktopChanged() { }
    void desktopChanging() { }
    void desktopChangingCancelled() { }
    void windowAdded() { }
    void windowDeleted() { }
    void desktopAdded() { }
    void desktopRemoved() { }
    void screenAdded() { }
    void screenRemoved() { }
    void currentActivityAboutToChange() { }
    void currentActivityChanged() { }

    int config() const { return 0; }
    bool animationsSupported() const { return true; }
    double animationTimeFactor() const { return factor; }
    bool optionRollOverDesktops() const { return around; }
    QSize virtualScreenSize() const { return size; }
    int desktopGridWidth() const { return grid.x(); }
    int desktopGridHeight() const { return grid.y(); }
    QPoint desktopGridCoords(VirtualDesktop *desktop) const { return desktop ? desktop->place : QPoint(-1, -1); }
    VirtualDesktop *currentDesktop(LogicalOutput *) const { return now; }
    template<typename T>
    static QList<T *> list(const std::vector<std::unique_ptr<T>> &from)
    {
        QList<T *> result;
        for (const auto &one : from) {
            result << one.get();
        }
        return result;
    }
    QList<VirtualDesktop *> desktops() const { return list(all); }
    QList<LogicalOutput *> screens() const { return list(outputs); }
    QList<EffectWindow *> stackingOrder() const { return list(windows); }
    void setElevatedWindow(EffectWindow *window, bool on) { window->marks[side].elevated += on ? 1 : -1; }
    Effect *activeFullScreenEffect() const { return full[side]; }
    bool hasActiveFullScreenEffect() const { return full[side]; }
    void setActiveFullScreenEffect(Effect *effect)
    {
        notes.push_back(effect ? 3 : 4);
        full[side] = effect;
    }
    void addRepaint(const Rect &) { notes.push_back(5); }
    void addRepaintFull() { notes.push_back(6); }
    void prePaintScreen(ScreenPrePaintData &data) { notes.push_back(data.mask); }
    bool paintScreen(auto &&...) { return true; }
    void postPaintScreen() { }
    void prePaintWindow(auto &&...) { }
    bool paintWindow(const RenderTarget &, const RenderViewport &, EffectWindow *window, int, const Region &region, WindowPaintData &data)
    {
        const Rect around = region.boundingRect();
        notes.insert(notes.end(), {7, data.x, data.y, double(around.x()), double(around.y()), double(around.width()), double(around.height())});
        return fails < 0 || window != windows[fails % windows.size()].get();
    }
};
static EffectsHandler world, *const effects = &world;
