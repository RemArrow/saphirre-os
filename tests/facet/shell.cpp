// Where popups, panels and the on-screen keyboard go, with KWin's original code and with ours. Both are cut out of
// xdgshell.cpp, layershellv1integration.cpp and inputpanelv1window.cpp and get the same wishes. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "core/rect.h"
#include "facet/shell.h"

#undef qCWarning
#define qCWarning(category) QNoDebug()

using namespace KWin;

struct LogicalOutput
{
    Rect area;
    Rect geometry() const { return area; }
};
#include "positioner-data.inc"
struct LayerSurfaceV1Interface
{
    enum Layer { BackgroundLayer, BottomLayer, TopLayer, OverlayLayer };
    Layer level;
    Qt::Edges edges;
    Qt::Edge side;
    double zone;
    QSizeF size;
    QMarginsF space;
    Layer layer() const { return level; }
    Qt::Edges anchor() const { return edges; }
    Qt::Edge exclusiveEdge() const { return side; }
    qreal exclusiveZone() const { return zone; }
    QSizeF desiredSize() const { return size; }
    QMarginsF margins() const { return space; }
};
struct LayerShellV1Window
{
    LayerSurfaceV1Interface *surface;
    LogicalOutput *output;
    RectF keyboard, geometry;
    bool closed = false;
    LayerSurfaceV1Interface *shellSurface() const { return surface; }
    LogicalOutput *desiredOutput() const { return output; }
    RectF virtualKeyboardGeometry() const { return keyboard; }
    void updateLayer() { }
    void place(const RectF &to) { geometry = to; }
    void closeWindow() { closed = true; }
};

// Everything that the on-screen keyboard asks for.
enum { FullScreenArea, MaximizeArea, PlacementArea };
struct Everything
{
    LogicalOutput screen;
    RectF areas[3], cursor, shape;
    QSizeF size_;
    bool locked = false;
    static Everything *self();
    LogicalOutput *activeOutput() { return &screen; }
    template<typename Window, typename Where>
    RectF clientArea(int area, Window *, const Where &) const { return areas[area]; }
    bool isScreenLocked() const { return locked; }
    Everything *inputMethod() { return this; }
    RectF cursorRectangle() const { return cursor; }
    Everything &input() { return *this; }
    RectF boundingRect() const { return shape; }
    QSizeF size() const { return size_; }
};
static Everything everything;
Everything *Everything::self() { return &everything; }
using Workspace = Everything;
static Everything *workspace() { return &everything; }
static Everything *waylandServer() { return &everything; }
static Everything *kwinApp() { return &everything; }
static RectF snapToPixels(const RectF &rect, qreal) { return rect; }

#define CLASSES                                             \
    struct XdgPositioner                                    \
    {                                                       \
        XdgPositionerData *d;                               \
        qreal m_popupScale, m_parentScale;                  \
        RectF placement(const RectF &bounds) const;         \
    };                                                      \
    struct InputPanelV1Window                               \
    {                                                       \
        enum class Mode { None, VirtualKeyboard, Overlay }; \
        Mode m_mode;                                        \
        RectF m_windowGeometry, moved;                      \
        bool isDeleted() const { return false; }            \
        Everything *surface() const { return &everything; } \
        qreal targetScale() const { return 1; }             \
        void moveResize(const RectF &to) { moved = to; }    \
        void resetPosition();                               \
    };

namespace Original
{
CLASSES
#include "shell-old.inc"
}
namespace Ours
{
CLASSES
#include "shell-new.inc"
}

static void check(const char *what, bool same)
{
    if (!same && ++differences < 20) {
        printf("%s differs\n", what);
    }
}

static double somewhere(double to) { return roll(3) ? roll(int(to)) : roll(-0.2, 1.2) * to; }
static RectF someScreen()
{
    const double scale = roll(3) ? 1 : 1 + roll(5) * 0.25;
    return RectF(roll(3) * 1920 - 1920, roll(3) * 1080 - 1080, (800 + roll(3000)) / scale, (600 + roll(2000)) / scale);
}
static Qt::Edges someEdges()
{
    // Never two opposite ones, as in the protocol.
    return Qt::Edges(roll(2) ? 0 : roll(2) ? Qt::LeftEdge : Qt::RightEdge) | Qt::Edges(roll(2) ? 0 : roll(2) ? Qt::TopEdge : Qt::BottomEdge);
}

static void popups()
{
    int moved = 0;
    for (int round = 0; round < 2000000; ++round) {
        const RectF bounds = someScreen().translated(1920, 1080);
        XdgPositionerData data;
        data.anchorRect = Rect(somewhere(bounds.width()), somewhere(bounds.height()), 1 + roll(300), 1 + roll(100));
        data.offset = roll(2) ? QPoint() : QPoint(roll(100) - 50, roll(100) - 50);
        data.size = QSize(1 + roll(roll(5) ? 500 : 4000), 1 + roll(roll(5) ? 500 : 4000));
        data.anchorEdges = someEdges();
        data.gravityEdges = someEdges();
        data.flipConstraintAdjustments = Qt::Orientations(roll(4));
        data.slideConstraintAdjustments = Qt::Orientations(roll(4));
        data.resizeConstraintAdjustments = Qt::Orientations(roll(4));
        const double parentScale = roll(2) ? 1 : 1 + roll(12) / 8.0, popupScale = roll(2) ? 1 : 1 + roll(12) / 8.0;
        const RectF a = Original::XdgPositioner{&data, popupScale, parentScale}.placement(bounds);
        const RectF b = Ours::XdgPositioner{&data, popupScale, parentScale}.placement(bounds);
        check("a popup", a == b);
        data.flipConstraintAdjustments = data.slideConstraintAdjustments = data.resizeConstraintAdjustments = {};
        moved += !(a == Original::XdgPositioner{&data, popupScale, parentScale}.placement(bounds));
    }
    printf("%d popups had to move or shrink\n", moved);
}

static void panels()
{
    int closed = 0;
    for (int round = 0; round < 200000; ++round) {
        LogicalOutput output{someScreen().toRect()};
        LayerSurfaceV1Interface surfaces[6];
        QList<LayerShellV1Window *> a, b;
        LayerShellV1Window windowsA[6], windowsB[6];
        for (int i = 0; i < 6; ++i) {
            const Qt::Edges edges(roll(16));
            surfaces[i] = {
                LayerSurfaceV1Interface::Layer(roll(4)),
                edges,
                Qt::Edge(roll(5) ? 1 << roll(4) : 0),
                roll(3) ? roll(2) ? roll(200) : roll(0.0, 200.0) : roll(2) - 1,
                QSizeF(roll(3) ? roll(1500) : 0, roll(3) ? roll(1500) : 0) / (roll(2) ? 1 : 1.25),
                roll(2) ? QMarginsF() : QMarginsF(roll(-20.0, 50.0), roll(30), roll(-20.0, 50.0), roll(600)),
            };
            windowsA[i] = {&surfaces[i], &output, roll(5) ? RectF() : RectF(output.area).adjusted(100, roll(int(output.area.height())), -100, 0), RectF()};
            windowsB[i] = windowsA[i];
            a << &windowsA[i];
            b << &windowsB[i];
        }
        Rect workA = output.area, workB = output.area;
        for (bool exclusive : {true, false}) {
            for (int layer = 3; layer >= 0; --layer) {
                Original::rearrangeLayer(a, &workA, LayerSurfaceV1Interface::Layer(layer), exclusive);
                Ours::rearrangeLayer(b, &workB, LayerSurfaceV1Interface::Layer(layer), exclusive);
                check("the work area", workA == workB);
            }
        }
        for (int i = 0; i < 6; ++i) {
            check("a panel", windowsA[i].geometry == windowsB[i].geometry && windowsA[i].closed == windowsB[i].closed);
            closed += windowsA[i].closed;
        }
    }
    printf("%d panels had no room\n", closed);
}

static void keyboards()
{
    for (int round = 0; round < 500000; ++round) {
        const RectF screen = someScreen();
        everything.screen.area = screen.toRect();
        for (RectF &area : everything.areas) {
            area = roll(2) ? screen : screen.adjusted(roll(100), roll(100), -roll(200), -roll(200));
        }
        everything.locked = roll(2);
        everything.shape = RectF(roll(100), roll(100), roll(3000), roll(700));
        everything.size_ = QSizeF(roll(roll(5) ? 600 : 4000), roll(roll(5) ? 300 : 3000)) / (roll(2) ? 1 : 1.5);
        everything.cursor = RectF(screen.x() + somewhere(screen.width()), screen.y() + somewhere(screen.height()), roll(4), roll(40));
        Original::InputPanelV1Window a{Original::InputPanelV1Window::Mode(1 + roll(2)), {}, {}};
        Ours::InputPanelV1Window b{Ours::InputPanelV1Window::Mode(int(a.m_mode)), {}, {}};
        a.resetPosition();
        b.resetPosition();
        check("the on-screen keyboard", a.moved == b.moved && a.m_windowGeometry == b.m_windowGeometry);
    }
}

template<typename Positioner>
static double time()
{
    XdgPositionerData data;
    data.anchorRect = Rect(1800, 1000, 100, 30);
    data.size = QSize(300, 500);
    data.anchorEdges = Qt::BottomEdge | Qt::LeftEdge;
    data.gravityEdges = Qt::BottomEdge | Qt::RightEdge;
    data.flipConstraintAdjustments = data.slideConstraintAdjustments = Qt::Horizontal | Qt::Vertical;
    const Positioner positioner{&data, 1.25, 1.25};
    return nanoseconds([&] { keep(positioner.placement(RectF(0, 0, 1536, 864))); });
}

int main()
{
    popups();
    panels();
    keyboards();
    printf("shell: %d differences\n", differences);
    printTimesHeader();
    printTimes("a menu near a corner", time<Original::XdgPositioner>(), time<Ours::XdgPositioner>());
    return differences != 0;
}
