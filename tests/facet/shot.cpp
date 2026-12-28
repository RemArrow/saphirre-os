// Single pictures of windows, screens and parts of the desktop: KWin's three functions against ours, with everything that draws
// only writing down what it was asked, and sometimes failing.
//
// Sizes that don't fit into 32 bits are not compared. C++ leaves them open, and no graphics card has room for them either way.
//
// These things are wrong with the original. compare.sh repairs them there, and what a program can ask for is looked at below:
// - A picture without any pixels, or with more bytes than OpenGL can count, is made all the same. Then OpenGL thinks that
//   there is no room for it, and doesn't write anything.
// - Nobody looks whether a window can be drawn, or whether the picture has arrived. If it hasn't, the program gets whatever was
//   in the compositor's memory before.
// - The edges of a part of the desktop can overflow before anybody looks at them.
#include <QtGui>
#include <optional>

#include "compare.h"
#include "core/rect.h"
#include "core/region.h"
#include "facet/shot.h"

#include <GL/gl.h>

using namespace KWin;

static std::vector<double> notes;
static uint failsAt; // which one of the steps doesn't work
static uint steps;
static bool works() { return steps++ != failsAt; }
static bool broken; // OpenGL has an error to tell
static bool checkGLError(const char *) { return std::exchange(broken, false); }
static bool fits(const QSize &size) { return size.width() > 0 && size.height() > 0 && qint64(size.width()) * size.height() * 4 <= INT_MAX; }
static void note(std::initializer_list<double> what) { notes.insert(notes.end(), what); }
static void note(const RectF &r) { note({r.x(), r.y(), r.width(), r.height()}); }
static void note(const QSize &size) { note({double(size.width()), double(size.height())}); }

namespace KWin
{
#include "shot-flags.inc"

struct EglContext
{
    bool makeCurrent() { return works(); }
    void glReadnPixels(int, int, int width, int height, GLenum format, GLenum, qsizetype size, void *)
    {
        note({1, double(width), double(height), double(format), double(size)});
        broken = !works();
    }
};
struct RenderDevice
{
    EglContext context;
    EglContext *eglContext() { return works() ? &context : nullptr; }
};
struct Compositor
{
    RenderDevice device;
    static Compositor *self()
    {
        static Compositor all;
        return &all;
    }
    RenderDevice *primaryDevice() { return &device; }
};
enum class OutputTransform { Normal, FlipY };
struct GLTexture
{
    QSize asked;
    static std::unique_ptr<GLTexture> allocate(GLenum format, const QSize &size)
    {
        note({2, double(format)});
        note(size);
        return works() ? std::make_unique<GLTexture>(size) : nullptr;
    }
    void setContentTransform(OutputTransform transform) { note({3, double(transform)}); }
    void setFilter(GLenum filter) { note({4, double(filter)}); }
    void setWrapMode(GLenum mode) { note({5, double(mode)}); }
    // Small, because the picture itself doesn't matter
    QSize size() const { return QSize(std::clamp(asked.width(), 0, 4), std::clamp(asked.height(), 0, 4)); }
};
struct GLFramebuffer
{
    GLTexture *texture;
    GLFramebuffer(GLTexture *texture) : texture(texture) { }
    bool valid() const { return works(); }
    QSize size() const { return texture->asked; }
    static void pushFramebuffer(GLFramebuffer *) { note({6}); }
    static void popFramebuffer() { note({7}); }
};
struct LogicalOutput
{
    RectF place;
    double factor;
    int number;
    RectF geometryF() const { return place; }
    double scale() const { return factor; }
};
struct Item
{
    bool visible = true;
    bool isVisible() const { return visible; }
};
struct WindowItem : Item
{
    std::unique_ptr<Item> decoration, shadow;
    Item other;
    Item *decorationItem() const { return decoration.get(); }
    Item *shadowItem() const { return shadow.get(); }
};
struct Window
{
    RectF all, frame, inside;
    double factor;
    bool excluded;
    pid_t program;
    WindowItem item;
    RectF visibleGeometry() const { return all; }
    RectF frameGeometry() const { return frame; }
    RectF clientGeometry() const { return inside; }
    double targetScale() const { return factor; }
    bool excludeFromCapture() const { return excluded; }
    pid_t pid() const { return program; }
    WindowItem *windowItem() { return &item; }
};
struct RenderTarget
{
    RenderTarget(GLFramebuffer *) { }
};
struct RenderViewport
{
    RenderViewport(const RectF &area, double scale, const RenderTarget &, const QPoint &offset)
    {
        note(area);
        note({8, scale, double(offset.x())});
    }
};
struct WindowPaintData { };
struct Scene
{
    enum { PAINT_WINDOW_TRANSFORMED = 2 };
};
struct Renderer
{
    bool beginFrame(const RenderTarget &, const RenderViewport &) { return works(); }
    bool renderItem(const RenderTarget &, const RenderViewport &, Item *item, int mask, const Region &region, const WindowPaintData &, const std::function<bool(Item *)> &hides, const std::function<bool(Item *)> &)
    {
        note({9, double(mask), double(region == Region::infinite()), double(bool(hides))});
        if (hides) {
            auto *window = static_cast<WindowItem *>(item);
            for (Item *part : {window->decorationItem(), window->shadowItem(), &window->other, item}) {
                note({part ? double(hides(part)) : -1});
            }
        }
        return works();
    }
    void endFrame() { note({10}); }
};
struct WorkspaceScene
{
    Item cursor;
    Renderer all;
    Item *cursorItem() { return &cursor; }
    Renderer *renderer(RenderDevice *) { return &all; }
};
struct Application
{
    WorkspaceScene all;
    WorkspaceScene *scene() { return &all; }
};
static Application *kwinApp()
{
    static Application all;
    return &all;
}
struct Workspace
{
    std::vector<std::unique_ptr<LogicalOutput>> all;
    std::vector<std::unique_ptr<Window>> windows;
    QList<LogicalOutput *> outputs() const
    {
        QList<LogicalOutput *> result;
        for (const auto &output : all) {
            result << output.get();
        }
        return result;
    }
};
static Workspace *workspace()
{
    static Workspace all;
    return &all;
}
struct BeginInfo
{
    RenderTarget renderTarget;
};
struct ScreenshotLayer
{
    GLFramebuffer *target;
    ScreenshotLayer(LogicalOutput *output, GLFramebuffer *target) : target(target) { note({11, double(output->number)}); }
    bool preparePresentationTest() { return works(); }
    std::optional<BeginInfo> beginFrame() { return works() ? std::optional(BeginInfo{target}) : std::nullopt; }
    bool endFrame(const Region &drawn, const Region &damage, void *)
    {
        note(drawn.boundingRect());
        note(damage.boundingRect());
        return works();
    }
};
struct SceneView
{
    std::function<bool(Window *)> filter;
    SceneView(WorkspaceScene *, LogicalOutput *output, void *, ScreenshotLayer *, RenderDevice *) { note({12, double(output->number)}); }
    void addWindowFilter(const std::function<bool(Window *)> &one) { filter = one; }
    void setViewport(const RectF &area) { note(area); }
    void setScale(double scale) { note({13, scale}); }
    void prePaint() { note({14}); }
    void postPaint() { note({15}); }
    void paint(const RenderTarget &, const QPoint &offset, const Region &region)
    {
        note({16, double(offset.x())});
        note(region.boundingRect());
        for (const auto &window : workspace()->windows) {
            note({double(filter(window.get()))});
        }
    }
};
struct ItemTreeView
{
    ItemTreeView(SceneView *, Item *item, LogicalOutput *output, void *, void *) { note({17, double(item == kwinApp()->scene()->cursorItem()), double(output->number)}); }
    void setExclusive(bool exclusive) { note({18, double(exclusive)}); }
};
}
#define glClearColor(...) note({19})
#define glClear(...) note({20})

#define SIDE \
    struct ScreenShotManager \
    { \
        std::optional<QImage> takeScreenShot(LogicalOutput *screen, ScreenShotFlags flags, std::optional<pid_t> pidToHide); \
        std::optional<QImage> takeScreenShot(const Rect &area, ScreenShotFlags flags, std::optional<pid_t> pidToHide); \
        std::optional<QImage> takeScreenShot(Window *window, ScreenShotFlags flags = {}); \
    };
namespace Old
{
SIDE
#include "shot-old.inc"
}
namespace New
{
SIDE
#include "shot-new.inc"
}

static double scale()
{
    static const double usual[] = {1, 1.25, 1.5, 1.75, 2, 3, 0.5};
    return roll(3) ? usual[roll(std::size(usual))] : roll(0.3, 4.0);
}
static double place() { return roll(3) ? roll(4000) - 1000 : roll(2) ? (roll(8000) - 2000) / 4.0 : roll(-1000.0, 3000.0); }
static RectF rect() { return RectF(place(), place(), std::abs(place()), std::abs(place())); }

int main()
{
    constexpr int rounds = 1000000;
    Old::ScreenShotManager old;
    New::ScreenShotManager ours;
    long made = 0, failed[3] = {}, tooLarge = 0, refused = 0;
    for (int round = 0; round < rounds; ++round) {
        if (round % 16 == 0) {
            workspace()->all.clear();
            for (int i = 0, count = 1 + roll(4); i < count; ++i) {
                workspace()->all.push_back(std::make_unique<LogicalOutput>(rect(), scale(), i));
            }
            workspace()->windows.clear();
            for (int i = 0; i < 4; ++i) {
                auto window = std::make_unique<Window>(rect(), rect(), rect(), scale(), roll(6) == 0, roll(3));
                window->item.decoration.reset(roll(2) ? new Item : nullptr);
                window->item.shadow.reset(roll(2) ? new Item : nullptr);
                workspace()->windows.push_back(std::move(window));
            }
            kwinApp()->all.cursor.visible = roll(2);
        }
        const int kind = roll(3), which = roll(4), fails = roll(3) ? 100 : roll(10);
        const auto flags = ScreenShotFlags::fromInt(roll(16));
        const std::optional<pid_t> hidden = roll(2) ? std::optional<pid_t>(roll(3)) : std::nullopt;
        const int most = roll(20) ? 5000 : 60000;
        const Rect area(roll(4000) - 1000, roll(4000) - 1000, roll(most), roll(most));
        tooLarge += kind == 1 && !fits(area.size());
        const auto happen = [&](auto &side) {
            notes.clear();
            steps = 0, failsAt = fails;
            // Somebody else's error doesn't matter. Only ours has to know, because the original doesn't look.
            broken = std::is_same_v<std::remove_reference_t<decltype(side)>, New::ScreenShotManager> && roll(2);
            std::optional<QImage> image;
            switch (kind) {
            case 0: image = side.takeScreenShot(workspace()->all[which % workspace()->all.size()].get(), flags, hidden); break;
            case 1: image = side.takeScreenShot(area, flags, hidden); break;
            case 2: image = side.takeScreenShot(workspace()->windows[which].get(), flags); break;
            }
            note({double(image.has_value())});
            if (image) {
                note(image->size());
                note({image->devicePixelRatio(), double(image->format())});
            }
            return notes;
        };
        const auto a = happen(old), b = happen(ours);
        made += a.size() > 5 && a.back() > 1;
        failed[kind] += a.back() == 0;
        if (a.size() != b.size() || memcmp(a.data(), b.data(), a.size() * sizeof(double))) {
            if (++differences <= 5) {
                printf("differs: round %d, kind %d, wishes %d, fails at %d:", round, kind, int(flags), fails);
                for (size_t i = 0; i < std::max(a.size(), b.size()); ++i) {
                    printf(" %.17g|%.17g", i < a.size() ? a[i] : -99, i < b.size() ? b[i] : -99);
                }
                printf("\n");
            }
        }
    }
    // What a program can ask for
    for (int round = 0; round < rounds; ++round) {
        const auto number = [] { return roll(3) ? roll(9000) - 3000 : roll(2) ? INT_MAX - roll(3000) : INT_MIN + roll(3000); };
        const int x = number(), y = number(), width = number(), height = number();
        const bool possible = width > 0 && height > 0 && qint64(x) + width <= INT_MAX && qint64(y) + height <= INT_MAX;
        Rect area(1, 2, 3, 4);
        const bool there = Facet::facet_shot_asked(x, y, width, height, area);
        refused += !there;
        differences += there != possible || area != (possible ? Rect(x, y, width, height) : Rect(1, 2, 3, 4));
    }
    printTimesHeader();
    const auto time = [&](const char *name, auto what) {
        const auto all = [&](auto &side) { return nanoseconds([&] { notes.clear(); steps = 0, failsAt = 2; keep(side.takeScreenShot(what, ScreenShotNativeResolution, {})); }); };
        printTimes(name, all(old), all(ours));
    };
    time("where a screen goes", workspace()->all[0].get());
    time("where a part of the desktop goes", Rect(0, 0, 1000, 1000));
    printf("%d pictures, %ld made, failed for screens %ld, parts %ld, windows %ld, too large or empty %ld, refused %ld: %d differ\n", rounds, made, failed[0], failed[1], failed[2], tooLarge, refused, differences);
    return differences != 0 || !tooLarge || !refused || !made || !failed[0] || !failed[1] || !failed[2];
}
