// Shows frames with KWin's original compositor and with ours. Both are cut out of compositor.cpp and run on the same pretend
// displays (planes-world.h), which refuse some of what they get. Everything that the compositor does is written down in
// order: what is tested, drawn and presented, on which layer, where, and how bright. See tests/facet/compare.sh.
//
// The original is not asked where it stops with an error or where its answer is a matter of luck:
// - a display that has layers for everything, but none for the scene and the mouse pointer alone. When it refuses the first
//   try, the original uses an answer that isn't there. Ours goes on with the scene only. The same is done here to the original.
// - two layers at the same height. The original does that when the primary layer takes over from another one. It keeps layers
//   sorted by their address in memory, so which one counts as the lower one changes from start to start, and the driver may
//   see it the other way round. Ours looks for another layer, or for a simpler picture. Those frames are only counted.
// - a display that can be made less bright than normal at most. std::clamp stops the program then.
//
// compare.sh corrects two things in the original:
// - it asks whether the display gets darker step by step with what the display already knows from this frame, so that the
//   steps end after the first one. Ours asks whether it is as dark as it should be.
// - it stops up to 0.001 away from the wanted light, which is a lot in the dark. In ours, the last step goes all the way.
//
// When it chooses a graphics card, the original counts displays that are off like all others. compareCards() only shows it
// those that are on. If there are none, as when KWin starts, it sees those that the user has switched on with these displays
// the last time, or all of them if nobody knows.
#include "planes-world.h"

#include "facet/choice.h"
#include "facet/light.h"
#include "facet/planes.h"

#undef QByteArrayLiteral
using namespace KWin;

static double settled(double value, double wish) { return std::abs(value - wish) <= 0.001 ? wish : value; }
static int ties = 0;
static bool tied = false;
static void noteTies(const QList<OutputLayer *> &sorted)
{
    tied |= std::ranges::adjacent_find(sorted, {}, &OutputLayer::zpos) != sorted.end();
}

namespace KWin::Original
{
struct Compositor : CompositorBase
{
#include "planes-class-old.inc"
    void composite(RenderLoop *renderLoop);
};
static const QList<QByteArray> s_drmDevicesEnv;
#include "planes-old.inc"
}
namespace KWin::Ours
{
struct LayerPlan;
struct Compositor : CompositorBase
{
#include "planes-class-new.inc"
    void composite(RenderLoop *renderLoop);
};
static const QList<QByteArray> s_drmDevicesEnv;
#include "planes-new.inc"
}

static QList<DrmDevice> drmDevices{{1}, {2}, {11}, {5}};
static double some(std::initializer_list<double> values) { return values.begin()[roll(values.size())]; }

static Color color()
{
    auto result = std::make_shared<ColorDescription>();
    result->number = roll(3);
    result->reference = some({100, 203, 300});
    if (roll(2)) {
        result->most = roll(80.0, 1000.0);
    }
    return result;
}

// The same for the same seed.
static void build(World &world, int seed)
{
    dice.seed(seed);
    world.journal.dice.seed(seed);
    world.journal.refusals = roll(3) ? roll(5) : 0;
    if (roll(2)) {
        // Old drivers say yes to everything, and then nothing is shown.
        world.journal.only = std::to_array({"present", "present", "test", "end"})[roll(4)];
        world.journal.refusals += 2;
    }

    BackendOutput &output = world.output;
    output.loop = {0, int(some({60000, 59940, 144000, 1000, 240000})), std::chrono::nanoseconds(1000000 + seed)};
    output.zoom = some({1, 1.25, 1.5, 2, 1.0 / 3});
    output.turn = OutputTransform::Kind(roll(8));
    output.pixels = QSize(roll(4) ? 1920 : 0, 1080);
    output.offset = roll(3) ? QPoint() : QPoint(roll(200), roll(100));
    output.device = roll(8) ? &drmDevices[roll(drmDevices.size())] : nullptr;
    if (roll(5)) {
        output.now = roll(0.0, 1.0);
    }
    output.wish = roll(3) ? roll(0.0, 1.0) : output.now.value_or(1);
    output.dimWish = roll(2) ? 1 : roll(0.0, 1.0);
    output.dimNow = roll(2) ? output.dimWish : roll(0.0, 1.0);
    output.mostHeadroom = roll(1.0, 3.0);
    output.headroom = roll(1.0, 3.0);
    output.hdr = !roll(3);
    output.internal = roll(2);
    if (roll(3)) {
        output.light = BrightnessDevice{int(some({0, 4, 5, 100}))};
    }
    output.reason = roll(2) ? BackendOutput::BrightnessReason::AutomaticBrightness : BackendOutput::BrightnessReason::Other;
    output.edr = BackendOutput::EdrPolicy(roll(2));
    output.can.setFlag(BackendOutput::Capability::Vrr, roll(2));
    output.can.setFlag(BackendOutput::Capability::Tearing, roll(2));
    output.vrr = VrrPolicy(roll(3));
    if (roll(2)) {
        output.slowest = roll(5) ? roll(100) : UINT32_MAX - roll(3);
    }
    output.overlays = roll(4);
    output.postBlend = roll(2);
    std::tie(output.color, output.layerColor, output.blendColor) = std::tuple(color(), color(), color());
    world.logical.area = RectF(roll(3) * 960.5, roll(2) * 1080, 1920 / output.zoom, 1080 / output.zoom);

    // The primary layer is always there, the others may be above or below it.
    const int count = 1 + roll(6);
    const int primary = roll(count);
    for (int i = 0; i < count; ++i) {
        const int least = roll(6);
        OutputLayer layer{i, i == primary ? OutputLayerType::Primary : OutputLayerType(1 + roll(3)), least, least + (roll(2) ? roll(5) : 0)};
        layer.place = layer.least + roll(layer.most - layer.least + 1);
        if (i != primary) {
            for (int n = roll(3) ? 0 : 1 + roll(3); n > 0; --n) {
                const int size = 64 << roll(3);
                layer.sizes.push_back(QSize(size, roll(4) ? size : 256));
            }
        }
        layer.device = output.device;
        layer.scheduled = roll(2);
        world.layers.push_back(layer);
    }
    for (OutputLayer &layer : world.layers) {
        output.layers.push_back(&layer);
    }

    const auto add = [&]<typename T>(std::unique_ptr<T> item) {
        item->number = 1 + world.items.size();
        const double size = some({64, 128, 64.4, 40, 256}) / (roll(4) ? output.zoom : 1);
        item->area = RectF(0, 0, size, size);
        item->bounds = roll(2) ? item->area : item->area.adjusted(-10, -10, 0, 5);
        item->visible = roll(6);
        T *raw = item.get();
        world.items.push_back(std::move(item));
        return raw;
    };
    const auto surface = [&] {
        SurfaceItem *item = add(std::make_unique<SurfaceItem>());
        if (roll(8)) {
            item->content = GraphicsBuffer{};
            if (roll(8)) {
                item->content->attributes = DmaBuf{dev_t(some({1, 1, 1, 2, 11})), uint32_t(roll(5)), uint64_t(roll(4))};
            }
        }
        item->color = color();
        item->turn = OutputTransform::Kind(roll(8));
        if (!roll(3)) {
            Item *child = add(std::make_unique<Item>());
            child->hint = PresentationModeHint(roll(2));
            item->children.push_back(child);
        }
        return item;
    };
    if (roll(2)) {
        world.scene.candidates.push_back(add(std::make_unique<CursorItem>()));
    }
    const int above = roll(3), below = roll(4) ? 0 : 1 + roll(2);
    for (int i = 0; i < above; ++i) {
        world.scene.candidates.push_back(surface());
    }
    if (roll(4) || above + below == 0) {
        world.scene.candidates.push_back(&world.scene.container);
    }
    for (int i = 0; i < below; ++i) {
        world.scene.candidates.push_back(surface());
    }
    if (roll(3)) {
        world.window = Window{bool(roll(2)), bool(roll(2)), bool(roll(2)), RectF(roll(4000), 0, 300, 300), roll(4) ? surface() : nullptr};
    }
    world.driver.running = !roll(4);
    world.allowsTearing = roll(4);
}

template<typename Compositor>
struct Side
{
    World world;
    Compositor compositor;

    Side(int seed)
        : world((KWin::world = nullptr, World()))
        , compositor((enter(seed), Compositor()))
    {
        auto view = std::make_unique<SceneView>(0, &world.layers.front());
        view->zoom = world.output.zoom;
        view->area = world.logical.area;
        view->offset = world.output.offset;
        compositor.m_primaryViews[&world.output.loop] = std::move(view);
        if (roll(3) == 0) {
            compositor.m_allowOverlaysEnv = roll(2);
        }
    }
    ~Side()
    {
        KWin::world = &world;
        journal = &world.journal;
    }
    void enter(int seed)
    {
        KWin::world = &world;
        journal = &world.journal;
        build(world, seed);
    }
    void use()
    {
        KWin::world = &world;
        journal = &world.journal;
    }
    void frame(int change)
    {
        use();
        // What happens between two frames
        if (change % 3 == 0 && !world.scene.candidates.isEmpty()) {
            std::ranges::rotate(world.scene.candidates, world.scene.candidates.begin() + change / 3 % world.scene.candidates.size());
        }
        if (change % 5 == 0) {
            world.output.wish = change / 100.0;
            world.output.dimWish = 1;
        }
        if (change % 7 == 0) {
            world.output.loop.driver = world.output.loop.driver ? nullptr : &world.scene.container;
        }
        for (OutputLayer &layer : world.layers) {
            layer.scheduled = (change >> layer.number) & 1;
            if ((change >> layer.number) & 2) {
                layer.repaints += Rect(layer.number, 0, 5, 5);
            }
        }
        compositor.composite(&world.output.loop);
        // The mouse moves.
        for (OutputLayer &layer : world.layers) {
            const auto &timers = compositor.m_overlayTimers[&world.output.loop];
            if (const auto it = timers.find(&layer); it != timers.end()) {
                note("mouse", {double(layer.number)});
                it->second->callback();
            }
        }
    }
};

static void show(const std::vector<Entry> &list, size_t from)
{
    for (size_t i = from > 6 ? from - 6 : 0; i < std::min(list.size(), from + 3); ++i) {
        printf("  %s %s", i == from ? "->" : "  ", list[i].what);
        for (const double number : list[i].numbers) {
            printf(" %.17g", number);
        }
        printf("\n");
    }
}

static void compareFrames(int rounds)
{
    long frames = 0, entries = 0;
    std::map<std::string, long> seen;
    for (int round = 0; round < rounds; ++round) {
        Side<Original::Compositor> before(round);
        Side<Ours::Compositor> after(round);
        tied = false;
        std::mt19937 changes(round);
        for (int i = 0; i < 4 && !tied; ++i, ++frames) {
            const int change = changes() % 100;
            before.frame(change);
            if (tied) {
                break;
            }
            after.frame(change);
            const auto &a = before.world.journal.entries, &b = after.world.journal.entries;
            const bool same = a == b && before.compositor.m_brokenCursors.size() == after.compositor.m_brokenCursors.size()
                && std::ranges::equal(before.world.layers, after.world.layers, {}, &OutputLayer::place, &OutputLayer::place);
            if (!same) {
                if (++differences <= 3) {
                    const size_t place = std::ranges::mismatch(a, b).in1 - a.begin();
                    printf("round %d, frame %d differs, original:\n", round, i);
                    show(a, place);
                    printf("ours:\n");
                    show(b, place);
                }
                break;
            }
        }
        ties += tied;
        entries += before.world.journal.entries.size();
        for (const Entry &entry : before.world.journal.entries) {
            seen[entry.what]++;
        }
        seen["broken cursor"] += before.compositor.m_brokenCursors.size();
    }
    printf("%ld frames, %ld things done, %d left out because two layers were at the same height: %d differ\n ", frames, entries, ties, differences);
    for (const auto &[what, count] : seen) {
        printf(" %s %ld,", what.c_str(), count);
    }
    printf("\n");
}

static void compareCards(int rounds)
{
    auto &devices = GpuManager::self()->devices;
    int wrong = 0;
    for (int round = 0; round < rounds; ++round) {
        devices.clear();
        for (int i = roll(5); i > 0; --i) {
            devices.push_back(std::make_unique<RenderDevice>(dev_t(i), EglDisplay{!roll(3)}));
        }
        std::deque<BackendOutput> outputs(roll(6));
        allOutputs.clear();
        for (BackendOutput &output : outputs) {
            output.enabled = roll(3);
            output.internal = !roll(4);
            output.headset = !roll(4);
            output.device = roll(6) ? &drmDevices[roll(drmDevices.size())] : nullptr;
            allOutputs.push_back(&output);
        }
        rememberedOutputs.clear();
        if (roll(2)) {
            for (BackendOutput &output : outputs) {
                output.enabled = false;
            }
            std::ranges::copy_if(allOutputs, std::back_inserter(rememberedOutputs), [](auto) { return roll(3) == 0; });
        }
        const RenderDevice *ours = Ours::selectRenderDevice();
        if (std::ranges::any_of(outputs, &BackendOutput::enabled)) {
            erase_if(allOutputs, [](const BackendOutput *output) {
                return !output->enabled;
            });
        } else if (!rememberedOutputs.isEmpty()) {
            allOutputs = rememberedOutputs;
        }
        wrong += Original::selectRenderDevice() != ours;
    }
    allOutputs.clear();
    int paths = 0;
    for (int round = 0; round < rounds; ++round) {
        QByteArray text;
        for (int i = roll(12); i > 0; --i) {
            text += "\\:ab:\\"[roll(6)];
        }
        const auto old = Original::splitPathList(text, ':');
        paths += old.size();
        wrong += old != Ours::splitPathList(text);
    }
    printf("%d choices of a graphics card, %d paths: %d differ\n", rounds, paths, wrong);
    differences += wrong;
}

static void compareFormats(int rounds)
{
    int wrong = 0;
    for (int round = 0; round < rounds; ++round) {
        FormatInfo::all.clear();
        QMap<uint32_t, int> formats;
        // Up to 16, where std::sort keeps the order of equal ones. KWin takes them out of a hash table, so nobody relies on it.
        for (uint32_t i = roll(17); i > 0; --i) {
            formats[i] = 0;
            if (roll(8)) {
                FormatInfo::all[i] = {uint32_t(some({5, 8, 8, 10, 16})), uint32_t(some({0, 0, 2, 8, 16})), uint32_t(some({16, 24, 32, 32, 64})), !roll(4), i};
            }
        }
        const uint32_t alpha = some({0, 0, 1, 2, 8});
        for (const auto tradeoff : {Tradeoff::PreferEfficiency, Tradeoff::PreferAccuracy}) {
            wrong += !std::ranges::equal(Original::filterAndSortFormats(formats, alpha, tradeoff), Ours::filterAndSortFormats(formats, alpha, tradeoff), {}, &FormatInfo::drmFormat, &FormatInfo::drmFormat);
        }
    }
    printf("%d lists of formats: %d differ\n", rounds, wrong);
    differences += wrong;
}

static void time(const char *name, int seed)
{
    writing = true;
    Side<Original::Compositor> before(seed);
    Side<Ours::Compositor> after(seed);
    writing = false;
    const auto run = [](auto &side) {
        side.use();
        return nanoseconds([&] {
            side.compositor.composite(&side.world.output.loop);
        });
    };
    const double old = run(before);
    printTimes(name, old, run(after));
    writing = true;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 200000;
    for (int i = 1; i < 5; i += 2) {
        GpuManager::self()->devices.push_back(std::make_unique<RenderDevice>(dev_t(i), EglDisplay{false}));
    }
    for (uint32_t i = 0; i < 4; ++i) {
        FormatInfo::all[i] = {8, 8, 32, i == 2, i};
    }
    compareFrames(rounds);
    printTimesHeader();
    for (const int seed : {4, 7, 8, 21}) {
        time(qPrintable(QStringLiteral("one frame, display %1").arg(seed)), seed);
    }
    compareCards(rounds);
    compareFormats(rounds);
    {
        QMap<uint32_t, int> formats;
        FormatInfo::all.clear();
        for (uint32_t i = 0; i < 16; ++i) {
            formats[i] = 0;
            FormatInfo::all[i] = {i % 3 ? 8u : 10u, i % 2 ? 8u : 0u, 32, i % 5 == 0, i};
        }
        printTimes("16 formats", nanoseconds([&] { keep(Original::filterAndSortFormats(formats, 0, Tradeoff::PreferEfficiency)); }),
                   nanoseconds([&] { keep(Ours::filterAndSortFormats(formats, 0, Tradeoff::PreferEfficiency)); }));
    }
    return differences != 0;
}
