// Inside each side's namespace, after the Item and RenderViewport declarations.
struct RenderView
{
    RectF box;
    double factor;
    QPoint m_renderOffset;
    Item *excluded = nullptr, *hole = nullptr, *moves = nullptr;
    QList<Item *> scheduled;
    Region damage;

    double scale() const { return factor; }
    RectF viewport() const { return box; }
    bool shouldRenderItem(Item *i) const { return i != excluded && i != hole; }
    bool shouldRenderHole(Item *i) const { return i && i == hole; }
    bool canSkipMoveRepaint(Item *i) const { return i == moves; }
    void scheduleRepaint(Item *i, std::optional<std::chrono::steady_clock::time_point> = {}) { scheduled.append(i); }
    RenderView *layer() { return this; }
    Region deviceRepaints() const { return damage; }

    Rect deviceRect() const;
    QSize deviceSize() const;
    RectF mapToDeviceCoordinates(const RectF &) const;
    Rect mapToDeviceCoordinatesAligned(const Rect &) const;
    Rect mapToDeviceCoordinatesAligned(const RectF &) const;
    Rect mapToDeviceCoordinatesContained(const Rect &) const;
    Region mapToDeviceCoordinatesAligned(const Region &) const;
    Region mapToDeviceCoordinatesContained(const Region &) const;
    RectF mapFromDeviceCoordinates(const RectF &) const;
    Rect mapFromDeviceCoordinatesAligned(const Rect &) const;
    Region mapFromDeviceCoordinatesAligned(const Region &) const;
};
class SceneView : public RenderView
{
public:
    bool shouldHideItem(Item *) { return false; }
};
class Scene : public QObject
{
    Q_OBJECT
public:
    enum { PAINT_WINDOW_TRANSLUCENT = 2, PAINT_WINDOW_TRANSFORMED = 4, PAINT_SCREEN_TRANSFORMED = 16, PAINT_SCREEN_WITH_TRANSFORMED_WINDOWS = 32 };
    QList<RenderView *> screens;
    QList<RenderView *> views() const { return screens; }
    void addDeviceRepaint(RenderView *view, const Region &r) { view->damage |= r; }
    Region pending(Item *i, RenderView *v) { return i->m_deviceRepaints.value(v); }

Q_SIGNALS:
    void viewRemoved(RenderView *);
};

struct Root : Item
{
    explicit Root(Scene *scene) { setScene(scene); }
};

struct SurfaceItem : Item
{
    using Item::Item;
    RectF m_bufferSourceBox;
    QSize m_bufferSize;
    QSizeF m_destinationSize;
    OutputTransform m_surfaceToBufferTransform, m_bufferToSurfaceTransform;
    OutputTransform bufferTransform() const { return m_surfaceToBufferTransform; }
    QSizeF destinationSize() const { return m_destinationSize; }
    QSize bufferSize() const { return m_bufferSize; }
    RectF bufferSourceBox() const { return m_bufferSourceBox; }
    RegionF shape() const override { return rect(); }
    RegionF opaque() const override { return solid ? shape() : RegionF(); }
    RegionF mapFromBuffer(const Region &) const;
    WindowQuadList buildQuads(ItemRenderer *) const override;
    bool solid = false, dma = false, rapid = false;
    int format = 32;
    const SurfaceItem *buffer() const { return this; }
    const SurfaceItem *dmabufAttributes() const { return dma ? this : nullptr; }
    std::optional<std::chrono::nanoseconds> frameTimeEstimation() const { return rapid ? std::optional(16ms) : std::nullopt; }
};
static bool checkForBlackBackground(Item *) { return false; }
struct BackgroundEffectItem : Item
{
    using Item::Item;
    uint32_t pixelsToExpandRepaintsBelowOpaqueRegions() const { return 4; }
};
struct WindowItem : Item
{
    using Item::Item;
    Item *surfaceItem() { return this; }
    Item *window() { return this; }
    int *effectWindow() { return &mask; }
    int mask = 0;
};
using Window = Item;
static bool s_forceSoftwareCursor = false;
struct WorkspaceScene : Scene
{
    struct Phase2Data {
        WindowItem *item;
        Region deviceRegion, deviceOpaque;
        int mask;
    };
    struct {
        Region deviceDamage;
        int mask = 0;
        QList<Phase2Data> phase2Data;
    } m_paintContext;
    SceneView *painted_delegate = nullptr;
    std::unique_ptr<Item> m_containerItem{new Root(this)}, m_overlayItem{new Root(this)};
    Item cursor{m_overlayItem.get()};
    Item *containerItem() const { return m_containerItem.get(); }
    Item *overlayItem() const { return m_overlayItem.get(); }
    Item *cursorItem() const { return const_cast<Item *>(&cursor); }
    QList<WindowItem *> stacking_order;
    QList<Item *> layerCandidates(ssize_t) const;
    void preparePaintSimpleScreen();
    Region collectDamage();
    Region cull(const RenderViewport &, const Region &);
    using View = SceneView;
    using Base = Item;
    using Surface = SurfaceItem;
    using Background = BackgroundEffectItem;
    using WindowType = WindowItem;
    using Viewport = RenderViewport;
};
