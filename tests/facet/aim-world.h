// Stand-ins for everything that the pointer knows about. aim.cpp includes this twice, once around KWin's original code and
// once around ours.
struct QMetaObject
{
    struct Connection
    {
        bool there = false;
        operator bool() const { return there; }
    };
};
template<typename T> struct QPointer
{
    T *to = nullptr;
    QPointer(T *to = nullptr) : to(to) {}
    operator T *() const { return to; }
    T *operator->() const { return to; }
};
struct Constraint
{
    bool on = false;
    bool isConfined() const { return on; }
    bool isLocked() const { return on; }
    void setConfined(bool set) { did("confined by hand", set), on = set; }
    void setLocked(bool set) { did("locked by hand", set), on = set; }
};
struct SurfaceInterface
{
    Constraint confinement, lock;
    void committed() {}
    void pointerConfinementChangedWithoutCommit() {}
    std::optional<RegionF> confinedPointerRegion() const { return facts.confinement; }
    std::optional<RegionF> lockedPointerRegion() const { return facts.lock; }
    std::optional<QPointF> lockedPointerHint() const { return facts.hint; }
    Constraint *confinedPointer() { return facts.constraints ? &confinement : nullptr; }
    Constraint *lockedPointer() { return facts.constraints ? &lock : nullptr; }
    void setPointerConfined(bool set) { did("confined", set), confinement.on = set; }
    void setPointerLocked(bool set) { did("locked", set), lock.on = set; }
};
struct Window
{
    SurfaceInterface *own;
    SurfaceInterface *surface() const { return own; }
    QPointF mapToLocal(const QPointF &at) const { return at - facts.inside.topLeft(); }
    QPointF mapFromLocal(const QPointF &at) const { return at + facts.inside.topLeft(); }
    QSizeF size() const { return facts.inside.size(); }
    double width() const { return facts.inside.width(); }
    double height() const { return facts.inside.height(); }
    bool isInteractiveMove() const { return facts.pulled == 1; }
    bool isInteractiveResize() const { return facts.pulled == 2; }
};
struct LogicalOutput
{
    int number;
    QString name() const { return QString::number(number); }
    RectF geometryF() const { return facts.screens[number]; }
    Rect geometry() const { return geometryF().rounded(); }
    bool isPlaceholder() const { return facts.placeholder; }
};
struct Workspace
{
    QList<LogicalOutput *> m_outputs;
    Window window;
    static Workspace *self();
    void windowActivated() {}
    QList<LogicalOutput *> outputs() const { return m_outputs; }
    QList<LogicalOutput *> outputOrder() const { return {m_outputs.rbegin(), m_outputs.rend()}; }
    LogicalOutput *outputAt(const QPointF &pos) const;
    const Workspace *screenEdges() const { return this; }
    bool inApproachGeometry(const QPoint &at) const { return facts.hidden && (at.x() + at.y()) % 4; }
    const Window *moveResizeWindow() const { return facts.pulled ? &window : nullptr; }
    Window *activeWindow() { return facts.active ? &window : nullptr; }
    void setActiveOutput(const QPointF &at) { did("screen", at); }
};
static LogicalOutput outputs[4]{{0}, {1}, {2}, {3}};
static SurfaceInterface theSurface;
static Workspace theWorkspace;
Workspace *Workspace::self() { return &theWorkspace; }
static Workspace *workspace() { return &theWorkspace; }

struct WaylandServer
{
    WaylandServer *seat() { return this; }
    SurfaceInterface *focusedPointerSurface() const { return facts.entered ? &theSurface : nullptr; }
    std::chrono::microseconds timestamp() const { return facts.time; }
};
static WaylandServer *waylandServer()
{
    static WaylandServer server;
    return &server;
}
struct Options
{
    int edgeBarrier() const { return facts.barrier; }
    int cornerBarrier() const { return facts.corners; }
};
static Options theOptions, *options = &theOptions;
struct Cursor
{
    void setPos(const QPointF &at) { did("cursor", at); }
    void updateCursorOutputs(const QPointF &at) { did("cursor's screens", at); }
};
struct Cursors
{
    Cursor one;
    static Cursors *self()
    {
        static Cursors cursors;
        return &cursors;
    }
    Cursor *mouse() { return &one; }
};
struct InputDevice
{
    int number;
    bool isTabletTool() const { return facts.tablets[number]; }
    QString outputName() const { return facts.tabletScreens[number]; }
    void setOutputName(const QString &name) { did("tablet", number, name.toInt()), facts.tabletScreens[number] = name; }
};
using InputDeviceTabletTool = InputDevice;
struct InputRedirection
{
    InputDevice own[3]{{0}, {1}, {2}};
    QList<InputDevice *> devices() { return {&own[0], &own[1], &own[2]}; }
    void setLastPosition(const QPointF &at) { did("last place", at); }
    void globalPointerChanged(const QPointF &at) { did("moved", at); }
};
static InputRedirection *input()
{
    static InputRedirection input;
    return &input;
}
struct OSD
{
    static void show(const QString &text, const QString &, int time) { did("message", text.size(), time); }
};
template<typename... T> static QString i18n(const char *text, const T &...) { return QString::fromLatin1(text); }

struct Device
{
    template<typename... T> static QMetaObject::Connection connect(T...) { return {true}; }
    static void disconnect(QMetaObject::Connection connection) { did("disconnect", connection.there); }
};
struct PointerInputRedirection : Device
{
#include "aim-types.inc"
    Cursor cursor, *m_cursor = &cursor;
    QPointF m_pos;
    QPointer<SurfaceInterface> m_constrainedSurface;
    QMetaObject::Connection m_surfaceCommittedConnection, m_surfaceConfinementConnection;
    bool m_confined = false, m_locked = false, m_enableConstraints = true, m_lastOutputWasPlaceholder = false;
    std::chrono::microseconds m_lastMoveTime{0};
    // The one is the original's, the other one is ours
    QPointF m_movementInEdgeBarrier;
    EdgeBarrierType m_lastEdgeBarrierType = EdgeBarrierType::NormalBarrier;
    std::unique_ptr<Facet::Barrier> m_barrier = std::make_unique<Facet::Barrier>();

    bool inited() const { return true; }
    Window *focus() { return facts.focused ? &theWorkspace.window : nullptr; }
    const Window *focus() const { return facts.focused ? &theWorkspace.window : nullptr; }
    void processWarp(const QPointF &to, std::chrono::microseconds time) { did("warp", to), updatePosition(to, QPointF(), time); }

    void warp(const QPointF &pos);
    bool supportsWarping() const;
    void breakPointerConstraints(SurfaceInterface *surface);
    void disconnectConfinedPointerRegionConnection();
    void updatePointerConstraints();
    void updateAfterScreenChange();
    void updatePosition(const QPointF &pos, const QPointF &relativeMotion, std::chrono::microseconds time);
    QPointF applyPointerConfinement(const QPointF &pos) const;
    QPointF applyEdgeBarrier(const QPointF &pos, const QPointF &relativeMotion, const LogicalOutput *currentOutput, std::chrono::microseconds time);
    EdgeBarrierType edgeBarrierType(const QPointF &pos, const RectF &lastOutputGeometry) const;
    qreal edgeBarrier(EdgeBarrierType type) const;
};
struct TabletInputRedirection : Device
{
    Cursor cursor;
    QHash<InputDeviceTabletTool *, Cursor *> m_cursorByTool{{nullptr, &cursor}};
    QPointF m_lastPosition;
    void setPosition(InputDeviceTabletTool *tool, const QPointF &position);
    void trackNextOutput();
};
