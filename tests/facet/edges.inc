// What the functions in edges.cpp use of KWin, once for the original and once for ours.
struct Pointer
{
    void warp(const QPointF &to) { warps << to; }
    QList<QPointF> warps;
};
struct Input
{
    Pointer *pointer() { return &mouse; }
    Pointer mouse;
};
static Input *input()
{
    static Input all;
    return &all;
}

class ScreenEdges;
class Edge
{
public:
    Edge(ScreenEdges *parent) : m_edges(parent) { }
    bool isLeft() const { return m_border == ElectricLeft || m_border == ElectricTopLeft || m_border == ElectricBottomLeft; }
    bool isRight() const { return m_border == ElectricRight || m_border == ElectricTopRight || m_border == ElectricBottomRight; }
    bool isTop() const { return m_border == ElectricTop || m_border == ElectricTopLeft || m_border == ElectricTopRight; }
    bool isBottom() const { return m_border == ElectricBottom || m_border == ElectricBottomLeft || m_border == ElectricBottomRight; }
    bool isCorner() const { return m_border % 2 && m_border < 8; }
    bool isScreenEdge() const { return m_border % 2 == 0; }
    ElectricBorder border() const { return m_border; }
    Window *client() const { return m_client; }
    LogicalOutput *output() const { return m_output; }
    const Rect &approachGeometry() const { return m_approachGeometry; }
    bool isApproaching() const { return m_approaching; }
    bool isReserved() const { return m_reserved != 0; }
    bool isBlocked() const { return m_blocked; }
    bool activatesForPointer() const { return pointerActive; }
    void setBorder(ElectricBorder border) { m_border = border; }
    void setOutput(LogicalOutput *output) { m_output = output; }
    void setClient(Window *client) { m_client = client; }
    void setAction(ElectricBorderAction action) { m_action = action; }
    void setTouchAction(ElectricBorderAction action) { m_touchAction = action; }
    void checkBlocking() { }
    void reserve() { ++m_reserved; }
    void reserve(QObject *, const char *) { ++m_reserved; }
    void reserveTouchCallBack(int) { }
    QHash<QObject *, QByteArray> callBacks() const { return {}; }
    QList<int> touchCallBacks() const { return {}; }
    ScreenEdges *edges() const { return m_edges; }

    void setGeometry(const Rect &geometry);
    bool triggersFor(const QPoint &cursorPos) const;
    bool check(const QPoint &cursorPos, const std::chrono::microseconds &triggerTime, bool forceNoPushBack = false);
    void markAsTriggered(const QPoint &cursorPos, const std::chrono::microseconds &triggerTime);
    void startApproaching();
    void stopApproaching();
    void updateApproaching(const QPointF &point);
    void switchDesktop(const QPoint &cursorPos);
    void pushCursorBack(const QPoint &cursorPos);
    void handle(const QPoint &pos)
    {
        ++handled;
        switches ? switchDesktop(pos) : pushCursorBack(pos);
    }
    void approaching(ElectricBorder border, qreal factor, const Rect &geometry) { news << std::tuple(int(border), factor, geometry); }

    struct Gesture
    {
        void setGeometry(const Rect &to) { geometry = to; }
        Rect geometry;
    } gesture, *m_gesture = &gesture;
    QList<std::tuple<int, qreal, Rect>> news;
    std::function<void()> unblock;
    int handled = 0;
    bool pointerActive = true, switches = false;

    ScreenEdges *m_edges;
    ElectricBorder m_border = ElectricNone;
    ElectricBorderAction m_action = ElectricActionNone, m_touchAction = ElectricActionNone;
    int m_reserved = 0;
    Rect m_geometry, m_approachGeometry;
    bool m_approaching = false;
    int m_lastApproachingFactor = 0;
    bool m_blocked = false, m_pushBackBlocked = false;
    Window *m_client = nullptr;
    LogicalOutput *m_output = nullptr;
    bool canActivate(const QPoint &cursorPos, const std::chrono::microseconds &triggerTime);
    std::optional<std::chrono::microseconds> m_lastTrigger, m_lastReset;
    QPoint m_triggeredPoint;
};

class ScreenEdges
{
public:
    std::chrono::milliseconds timeThreshold() const { return delay; }
    std::chrono::milliseconds reActivationThreshold() const { return cooldown; }
    QSize cursorPushBackDistance() const { return m_cursorPushBackDistance; }
    int cornerOffset() const { return m_cornerOffset; }
    bool isAllScreenCorners() const { return allCorners; }
    bool isDesktopSwitching() const { return switching; }
    ElectricBorderAction actionForEdge(Edge *edge) const { return edge->border() % 3 ? ElectricActionNone : ElectricActionLockScreen; }
    ElectricBorderAction actionForTouchEdge(Edge *edge) const { return edge->border() % 4 ? ElectricActionNone : ElectricActionLockScreen; }
    bool reserve(Window *client, ElectricBorder border) { return createEdgeForClient(client, border); }
    void deleteEdgeForClient(Window *) { }

    void recreateEdges();
    void handlePointerMotion(const QPointF &pos, std::chrono::microseconds timestamp);
    bool createEdgeForClient(Window *client, ElectricBorder border);
#include EDGES_MEMBERS

    std::vector<std::unique_ptr<Edge>> m_edges;
    std::chrono::milliseconds delay{75}, cooldown{350};
    QSize m_cursorPushBackDistance{1, 1};
    int m_cornerOffset = 40, m_touchTarget = 8;
    bool allCorners = false, switching = false;
    Qt::Orientations m_virtualDesktopLayout;
};
