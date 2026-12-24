// The original Item tree, surface, viewport and paint passes next to ours. See tree.sh for the cuts from git.
// We reject a parent cycle instead of recursing forever. We also count the first view's pixels when choosing a
// surface's primary view. Those two cases are checked separately from the random edits.
#include <QtCore>
#include <QtGui>
#include <ranges>
#include <optional>
#include "compare.h"
#include "core/pixelgrid.h"
#include "core/regionbridge.h"
#include "scene/itemgeometry.h"
#include "scene/borderradius.h"
#include "facet/paint.h"
#include "facet/surface.h"

using namespace std::chrono_literals;
Q_LOGGING_CATEGORY(KWIN_CORE, "compare")
namespace KWin
{
#include "output-type.inc"
#include "radius.inc"
}
#include "transform.inc"
namespace KWin
{
#include "output.inc"
using WindowQuadList = QList<WindowQuad>;
struct ColorDescription { static inline std::shared_ptr<ColorDescription> sRGB; };
enum class RenderingIntent { Perceptual };
enum class PresentationModeHint { VSync };
struct Workspace {
    std::nullptr_t outputAt(const QPointF &) { return nullptr; }
};
static Workspace *workspace() { static Workspace w; return &w; }
struct RenderTarget
{
    OutputTransform turn;
    QSize size() const { return QSize(2560, 1440); }
    QSize transformedSize() const { return turn.map(size()); }
    OutputTransform transform() const { return turn; }
};
struct FormatInfo
{
    uint32_t bitsPerPixel;
    static std::optional<FormatInfo> get(int bits) { return FormatInfo{uint32_t(bits)}; }
};
struct WindowPrePaintData { int mask = 0; };
struct Effects
{
    bool blocked = false;
    bool blocksDirectScanout() const { return blocked; }
    void prePaintWindow(auto *, int *mask, WindowPrePaintData &data) { data.mask |= *mask; }
};
static Effects instance, *effects = &instance;
}
#include "moc_tree-old.cpp"
#include "moc_tree-new.cpp"
#include "tree-old.inc"
#include "tree-new.inc"

using namespace KWin;
int main(){}
