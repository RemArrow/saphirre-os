// Compares how KWin's original changes colors for people who see some of them less with how ours does. The whole effect takes part.
// The rest of KWin and the graphics card are made up and write down what they are told.
// Ours corrects one mistake, and compare.sh does the same there: a strength that is no number went to the screen as it was.
#include "opengl.h"
#include "things.h"

#include "facet/sight.h"

#include <QGenericMatrix>
#include <QLoggingCategory>
#include <unordered_set>

Q_LOGGING_CATEGORY(KWIN_COLORBLINDNESS_CORRECTION, "sight", QtFatalMsg)

namespace KWin
{
struct Region { };
struct RenderTarget { };
struct RenderViewport { };
struct EffectWindow
{
    int number;
};
struct WindowPaintData
{
    double amount;
    double saturation() const { return amount; }
    void setSaturation(double value) { amount = value; }
};
enum class ShaderTrait { MapTexture };
struct GLShader
{
    bool setUniform(const char *name, float value) { return told("set", name, value), true; }
    bool setUniform(const char *name, const QMatrix3x3 &value) { return told("set", name, contents(value.constData(), 9 * sizeof(float))), true; }
};
static bool hasShader = true;
struct ShaderManager
{
    static ShaderManager *instance()
    {
        static ShaderManager all;
        return &all;
    }
    std::unique_ptr<GLShader> generateShaderFromFile(ShaderTrait, const QString &vertex, const QString &fragment)
    {
        told("shader", vertex.toStdString(), fragment.toStdString());
        return hasShader ? std::make_unique<GLShader>() : nullptr;
    }
};
struct ShaderBinder
{
    ShaderBinder(GLShader *shader) { told("bind", shader != nullptr); }
};

struct EffectsHandler : Thing
{
    QList<EffectWindow *> windows;
    uint mode = 0;
    double intensity = 1;
    int config() const { return 0; }
    bool isOpenGLCompositing() const { return true; }
    void addRepaintFull() { told("repaint all"); }
    QList<EffectWindow *> stackingOrder() const { return windows; }
    void windowAdded(EffectWindow *w) { tell(&EffectsHandler::windowAdded, w); }
    void windowDeleted(EffectWindow *w) { tell(&EffectsHandler::windowDeleted, w); }
};
static EffectsHandler *effects = nullptr;
struct ColorBlindnessCorrectionSettings
{
    static void instance(int) { }
    static ColorBlindnessCorrectionSettings *self()
    {
        static ColorBlindnessCorrectionSettings all;
        return &all;
    }
    void read() { told("read"); }
    static uint mode() { return effects->mode; }
    static double intensity() { return effects->intensity; }
};

struct Effect : Thing
{
    enum ReconfigureFlag { ReconfigureAll = 1 };
    using ReconfigureFlags = QFlags<ReconfigureFlag>;
    enum Feature { Nothing, Contrast };
};
struct OffscreenEffect : Effect
{
    void redirect(EffectWindow *w) { told("redirect", w->number); }
    void unredirect(EffectWindow *w) { told("unredirect", w->number); }
    void setShader(EffectWindow *w, GLShader *shader) { told("use", w->number, shader != nullptr); }
    bool drawWindow(const RenderTarget &, const RenderViewport &, EffectWindow *w, int, const Region &, WindowPaintData &data) { return told("draw", w->number, data.amount), true; }
    template<typename T, typename... A> static void disconnect(auto *sender, void (T::*signal)(A...), auto *, auto)
    {
        std::erase_if(sender->listeners, [&](const auto &listener) { return listener.signal == nameOf(signal); });
    }
};
static void ensureResources() { }

namespace Original
{
#include "sight-old.inc"
}
namespace Ours
{
#include "sight-new.inc"
}

template<typename Effect>
struct Side
{
    Card log;
    EffectsHandler world;
    std::unique_ptr<Effect> effect;

    void use() { card = &log, effects = &world; }
    void start(QList<EffectWindow *> windows, uint mode, double intensity)
    {
        use();
        world.windows = windows, world.mode = mode, world.intensity = intensity;
        effect = std::make_unique<Effect>();
    }
    ~Side() { use(), effect.reset(); }
};
}

using namespace KWin;

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    long events = 0, again = 0;
    const auto anyMode = [] { return roll(8) ? uint(roll(4)) : uint(dice()); };
    // Also those that nearly are the same, that are none, and that aren't even numbers
    const auto anyIntensity = [](double before) {
        switch (roll(8)) {
        case 0: return before;
        case 1: return before * (1 + roll(-2e-5, 2e-5));
        case 2: return double(roll(2));
        case 3: return roll(-2.0, 3.0);
        case 4: return roll(20) ? 0.0 : double(NAN);
        default: return roll(0.0, 1.0);
        }
    };
    for (int round = 0; round < rounds; ++round) {
        EffectWindow windows[6];
        QList<EffectWindow *> open;
        for (int i = 0; i < 6; ++i) {
            windows[i].number = i;
            if (roll(2)) {
                open << &windows[i];
            }
        }
        Side<Original::ColorBlindnessCorrectionEffect> before;
        Side<Ours::ColorBlindnessCorrectionEffect> after;
        const auto both = [&](auto &&work) { before.use(), work(before), after.use(), work(after); };
        uint mode = anyMode();
        double intensity = anyIntensity(1);
        hasShader = roll(10);
        both([&](auto &side) { side.start(open, mode, intensity); });
        for (int step = roll(25); step > 0; --step, ++events) {
            const int which = roll(6);
            EffectWindow *const window = &windows[which];
            switch (roll(5)) {
            case 0:
                hasShader = roll(10), mode = roll(2) ? mode : anyMode(), intensity = anyIntensity(intensity);
                both([&](auto &side) {
                    side.world.mode = mode, side.world.intensity = intensity;
                    side.effect->reconfigure(which ? Effect::ReconfigureFlags(Effect::ReconfigureAll) : Effect::ReconfigureFlags());
                });
                break;
            case 1:
                if (!open.contains(window)) {
                    open << window;
                }
                both([&](auto &side) { side.world.windows = open, side.world.windowAdded(window); });
                break;
            case 2:
                open.removeAll(window);
                both([&](auto &side) { side.world.windows = open, side.world.windowDeleted(window); });
                break;
            default:
                const double saturation = roll(0.0, 2.0);
                both([&](auto &side) {
                    WindowPaintData data{saturation};
                    told("drew", side.effect->drawWindow({}, {}, window, 0, {}, data), data.amount, side.effect->isActive());
                });
            }
        }
        // They go through their windows in the order of the addresses, which are the same for both.
        compareLogs("colors", before.log, after.log);
        again += std::ranges::count_if(before.log.log, [](const std::string &line) { return line.starts_with("shader"); });
    }
    printf("%d rounds, %ld events, %ld shaders chosen: %d differ\n", rounds, events, again, differences);

    printTimesHeader();
    Side<Original::ColorBlindnessCorrectionEffect> before;
    Side<Ours::ColorBlindnessCorrectionEffect> after;
    before.log.writes = after.log.writes = false;
    EffectWindow window{1};
    before.start({&window}, 3, 0.5), after.start({&window}, 3, 0.5);
    const auto draw = [&](auto &side) {
        side.use();
        WindowPaintData data{1};
        side.effect->drawWindow({}, {}, &window, 0, {}, data);
        keep(data);
    };
    printTimes("a window", nanoseconds([&] { draw(before); }), nanoseconds([&] { draw(after); }));
    return differences != 0;
}
