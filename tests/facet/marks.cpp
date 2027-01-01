// Compares how KWin's original draws on the screen with the mouse and with fingers, free or as arrows, with how ours does. The
// whole effect takes part. The rest of KWin and the graphics card are made up and write down what they are told.
// Ours corrects three mistakes of the original, and compare.sh does the same there:
// - Whether something was being drawn was never set before the mouse moved for the first time, so what a finger did until then
//   was up to chance.
// - The far corner of a stroke was taken for its size, so far too much was painted again. Now it's the stroke, rounded outwards.
// - A width that the settings don't offer was taken as it was. Without any width, strokes weren't painted again.
#include "opengl.h"
#include "things.h"

#include "facet/marks.h"

#include <QColor>
#include <QKeySequence>
#include <QLoggingCategory>
#include <QMatrix4x4>
#include <QSet>

Q_LOGGING_CATEGORY(KWIN_MOUSEMARK, "marks", QtDebugMsg)

#undef glLineWidth
#define glLineWidth(width) told("line width", width)

namespace KWin
{
static std::string asText(const Rect &rect) { return contents(&rect, sizeof(rect)); }

struct Region { };
struct LogicalOutput { };
struct RenderTarget
{
    int colorDescription() const { return 0; }
};
struct RenderViewport
{
    double factor;
    double scale() const { return factor; }
    QMatrix4x4 projectionMatrix() const { return {}; }
};
enum class ShaderTrait { UniformColor = 1, TransformColorspace = 2 };
static int operator|(ShaderTrait a, ShaderTrait b) { return int(a) | int(b); }
struct ColorDescription
{
    enum { sRGB };
};
enum class RenderingIntent { Perceptual };
struct GLShader
{
    enum class Mat4Uniform { ModelViewProjectionMatrix };
    enum class ColorUniform { Color };
    void setUniform(Mat4Uniform, const QMatrix4x4 &) { }
    void setUniform(ColorUniform, const QColor &color) { told("color", color.rgba()); }
    void setColorspaceUniforms(int, int, RenderingIntent) { }
};
struct ShaderBinder
{
    GLShader all;
    ShaderBinder(int traits) { told("bind", traits); }
    ~ShaderBinder() { told("unbind"); }
    GLShader *shader() { return &all; }
};
struct GLVertexBuffer
{
    static GLVertexBuffer *streamingBuffer()
    {
        static GLVertexBuffer all;
        return &all;
    }
    void reset() { told("reset"); }
    void setVertices(const auto &all) { told("line", std::size(all), contents(std::data(all), std::size(all) * sizeof(QVector2D))); }
    void render(int mode) { told("draw", mode); }
};

struct Effect : Thing
{
    enum ReconfigureFlags { ReconfigureAll };
};
struct QAction : Thing
{
    using Thing::Thing;
    void setText(const QString &) { }
    void triggered() { tell(&QAction::triggered); }
};
struct EffectsHandler : Thing
{
    std::vector<QAction *> actions;
    bool isLocked = false, hasCard = true;
    int width = 3;
    unsigned keys = 0; // eight settings, a bit for each

    int config() const { return 0; }
    bool isScreenLocked() const { return isLocked; }
    bool openglContext() const { return hasCard; }
    bool paintScreen(const RenderTarget &, const RenderViewport &, int, const Region &, LogicalOutput *) { return true; }
    void addRepaintFull() { told("repaint all"); }
    void addRepaint(const Rect &rect) { told("repaint", rect); }
    void screenLockingChanged(bool locked) { tell(&EffectsHandler::screenLockingChanged, locked); }
    void mouseChanged(const QPointF &pos, const QPointF &old, Qt::MouseButtons buttons, Qt::MouseButtons before, Qt::KeyboardModifiers modifiers, Qt::KeyboardModifiers oldModifiers)
    {
        tell(&EffectsHandler::mouseChanged, pos, old, buttons, before, modifiers, oldModifiers);
    }
};
static EffectsHandler *effects = nullptr;
struct KGlobalAccel
{
    static KGlobalAccel *self() { return nullptr; }
    void setGlobalShortcut(QAction *action, const QKeySequence &) { effects->actions.push_back(action); }
};
static QString i18n(const char *) { return {}; }

struct MouseMarkConfig
{
    static void instance(int) { }
    static MouseMarkConfig *self()
    {
        static MouseMarkConfig config;
        return &config;
    }
    void read() { }
    static int lineWidth() { return effects->width; }
    static QColor color() { return QColor(1, 2, 3, 4); }
    static bool key(int bit) { return effects->keys >> bit & 1; }
    static bool freedrawshift() { return key(0); }
    static bool freedrawalt() { return key(1); }
    static bool freedrawcontrol() { return key(2); }
    static bool freedrawmeta() { return key(3); }
    static bool arrowdrawshift() { return key(4); }
    static bool arrowdrawalt() { return key(5); }
    static bool arrowdrawcontrol() { return key(6); }
    static bool arrowdrawmeta() { return key(7); }
};

namespace Original
{
#include "marks-old.inc"
}
namespace Ours
{
#include "marks-new.inc"
}

template<typename Effect>
struct Side
{
    Card log;
    EffectsHandler world;
    std::unique_ptr<Effect> effect;

    void use() { card = &log, effects = &world; }
    explicit Side(unsigned keys, int width)
    {
        use();
        world.keys = keys, world.width = width;
        effect = std::make_unique<Effect>();
    }
    ~Side() { use(), effect.reset(); }
    void move(const QPointF &at, Qt::KeyboardModifiers held) { world.mouseChanged(at, at, {}, {}, held, held); }
};

}

using namespace KWin;
using Before = Side<Original::MouseMarkEffect>;
using After = Side<Ours::MouseMarkEffect>;

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    listen();
    static const Qt::KeyboardModifiers all[] = {Qt::ShiftModifier, Qt::AltModifier, Qt::ControlModifier, Qt::MetaModifier};
    long events = 0, lines = 0, taken = 0;
    for (int round = 0; round < rounds; ++round) {
        // Often one key for each, sometimes the same or none
        const unsigned keys = roll(3) ? 1 << roll(4) | 16 << roll(4) : dice() & 0xff;
        const int width = roll(10) ? roll(20) : int(dice() % 100000) - 50000;
        Before before(keys, width);
        After after(keys, width);
        QPointF at;
        Qt::KeyboardModifiers held;
        const auto both = [&](auto &&work) { before.use(), work(before), after.use(), work(after); };
        for (int step = 10 + roll(80); step > 0; --step, ++events) {
            const unsigned which = dice();
            const int finger = roll(20) ? roll(4) - 1 : int(dice() >> 1) - 1;
            if (roll(5)) {
                at = roll(3) ? at + QPointF(roll(-20.0, 20.0), roll(41) - 20) : roll(4) ? QPointF(roll(3000), roll(2000)) : QPointF(roll(2) * 1e-13, 0);
            }
            switch (roll(12)) {
            case 0:
            case 1:
                held = {};
                for (int i = 0; i < 4; ++i) {
                    const unsigned chosen = before.world.keys >> (which & 1 ? 0 : 4);
                    held |= (which & 6 ? chosen >> i & 1 : which >> (8 + i) & 1) ? all[i] : Qt::KeyboardModifiers();
                }
                [[fallthrough]];
            case 2:
            case 3:
            case 4:
                both([&](auto &side) { side.move(at, held); });
                break;
            case 5:
            case 6:
                both([&](auto &side) { told("took", side.effect->touchDown(finger, at, {})); });
                break;
            case 7:
            case 8:
                both([&](auto &side) { told("took", side.effect->touchMotion(finger, at, {})); });
                break;
            case 9:
                both([&](auto &side) { told("took", side.effect->touchUp(finger, {})); });
                break;
            case 10:
                both([&](auto &side) { side.world.actions[which % 5 != 0]->triggered(); });
                break;
            case 11:
                both([&](auto &side) {
                    if (which & 1) {
                        side.world.isLocked = which % 5 == 1, side.world.screenLockingChanged(side.world.isLocked);
                    } else if (which & 2) {
                        side.world.keys = which >> 8 & 0xff, side.world.width = which >> 16 & 15, side.effect->reconfigure(Effect::ReconfigureAll);
                    } else {
                        side.world.hasCard = which & 12;
                    }
                });
            }
            both([&](auto &side) {
                told("active", side.effect->isActive());
                side.effect->paintScreen({}, {1 + (which >> 20) / 1024.0}, 0, {}, nullptr);
            });
        }
        compareLogs("marks", before.log, after.log);
        for (const std::string &line : before.log.log) {
            lines += line.starts_with("line "), taken += line == "took 1";
        }
    }
    printf("%d rounds, %ld events, %ld lines drawn, a finger was drawing %ld times\n%d differ\n", rounds, events, lines, taken, differences);

    printTimesHeader();
    Before before(0x21, 3);
    After after(0x21, 3);
    before.log.writes = after.log.writes = false;
    const auto draw = [](auto &side) {
        side.use();
        for (int i = 0; i < 500; ++i) {
            side.move(QPointF(i, i * 7 % 100), Qt::ShiftModifier);
        }
        side.world.actions[0]->triggered();
    };
    const auto paint = [](auto &side) { side.use(), side.effect->paintScreen({}, {1.5}, 0, {}, nullptr); };
    printTimes("500 moves", nanoseconds([&] { draw(before); }), nanoseconds([&] { draw(after); }));
    for (int i = 0; i < 500; ++i) {
        before.use(), before.move(QPointF(i, i * 7 % 100), Qt::ShiftModifier), after.use(), after.move(QPointF(i, i * 7 % 100), Qt::ShiftModifier);
    }
    printTimes("a frame with a long line", nanoseconds([&] { paint(before); }), nanoseconds([&] { paint(after); }));
    return differences != 0;
}
