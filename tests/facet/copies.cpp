// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Copies pictures from one pretend graphics card (copies-world.h) to another, with KWin's original code and with ours, and
// compares every step: which memory and formats they try, and which commands they give to Vulkan. See compare.sh.
//
// Two things are not like the original, and don't happen here. It reads the size of a pixel from nowhere if the format is not
// one of those that KWin knows. And if two cards want shared memory to begin at such large numbers that their least common
// multiple doesn't fit in 64 bits, the result is undefined. Ours draws the picture, and does without shared memory.
#include "copies-world.h"

namespace KWin
{
namespace Old
{
#include "copies-old.inc"
}
namespace New
{
#include "copies-new.inc"
}
}
using namespace KWin;

static QMap<QString, int> seen;

// OpenGL has nothing to decide.
#define DRAWS(SIDE)                                                                                                                          \
    std::optional<SIDE::MultiGpuSwapchain::Ret> SIDE::EglMultiGpuCopy::copy(GraphicsBuffer *buffer, const Region &damage, FileDescriptor &&, \
                                                                            OutputFrame *, const std::shared_ptr<SyncReleasePoint> &)        \
    {                                                                                                                                        \
        if (!works("copy with OpenGL", buffer->id, damage) || !(m_currentSlot = m_swapchain->acquire())) {                                   \
            return std::nullopt;                                                                                                             \
        }                                                                                                                                    \
        return SIDE::MultiGpuSwapchain::Ret{m_currentSlot->buffer(), FileDescriptor(9), m_currentSlot->releasePoint()};                      \
    }
namespace KWin
{
DRAWS(Old)
DRAWS(New)
}

static const std::vector<uint32_t> usual{DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888, DRM_FORMAT_ABGR8888, DRM_FORMAT_XBGR8888, DRM_FORMAT_ARGB2101010, DRM_FORMAT_XBGR2101010, DRM_FORMAT_ABGR16161616F, DRM_FORMAT_ARGB4444, DRM_FORMAT_NV12};
static const std::vector<uint64_t> arrangements{DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_INVALID, 1, 2, 3, I915_FORMAT_MOD_X_TILED};

static uint32_t someFormat(bool known)
{
    static const auto all = std::ranges::to<std::vector>(std::views::keys(FormatInfo::s_knownFormats));
    return !known && rarely(20) ? roll(1000) : rarely(4) ? all[roll(all.size())] : usual[roll(usual.size())];
}
static ModifierList someModifiers()
{
    ModifierList list;
    for (int i = rarely(12) ? 0 : 1 + roll(5); i > 0; --i) {
        const uint64_t modifier = arrangements[roll(arrangements.size())];
        rarely(30) ? list.push_back(modifier) : list.insert(modifier);
    }
    return list;
}
static FormatModifierMap someFormats(bool known)
{
    FormatModifierMap map;
    for (int i = rarely(20) ? 0 : roll(rarely(3) ? 40 : 10); i > 0; --i) {
        map[someFormat(known)] = someModifiers();
    }
    return map;
}

static RenderDevice someCard(int id)
{
    RenderDevice card;
    card.buffers.name = QStringLiteral("card %1").arg(id);
    if (!rarely(8)) {
        const int maker = roll(4);
        card.device = DrmDevice{maker == 0, maker == 1, maker == 2, GraphicsBufferAllocator(QStringLiteral("screens of card %1").arg(id))};
    }
    if (!rarely(5)) {
        card.vulkan.emplace();
        card.vulkan->formats = someFormats(true);
        card.vulkan->canMove = !rarely(4);
        if (roll(3)) {
            card.vulkan->alignment = std::array<VkDeviceSize, 7>{1, 64, 4096, 4096, 65536, 6000, 0}[roll(7)];
        }
    }
    card.display.all = someFormats(true);
    card.display.own = rarely(3) ? someFormats(true) : card.display.all;
    if (!rarely(12)) {
        card.context = std::make_shared<EglContext>(EglContext{id});
    }
    card.importable = rarely(2) ? someFormats(false) : card.vulkan ? card.vulkan->formats : card.display.all;
    card.internal = rarely(2);
    card.reset = rarely(60);
    return card;
}

static Region someDamage(QSize size)
{
    Region region;
    for (int i = roll(4); i > 0; --i) {
        region += Rect(roll(size.width() + 40) - 20, roll(size.height() + 40) - 20, 1 + roll(size.width()), 1 + roll(size.height()));
    }
    return region;
}

struct World
{
    RenderDevice source, target, software;
    DrmDevice screen;
    FormatModifierMap importable;
    uint32_t format;
    ModifierList modifiers;
    QSize size;
    std::optional<bool> linear, vulkan;
    bool toScreen;
};

// Everything that one side does with it, from a card's formats to the last command.
template<typename Swapchain>
static QStringList run(World &world, quint32 seed)
{
    dice.seed(seed);
    notes.clear();
    EglContext before{77};
    EglContext::current = rarely(2) ? &before : nullptr;
    std::unique_ptr<Swapchain> chain;
    if (world.toScreen) {
        auto made = Swapchain::createForScanout(&world.source, &world.screen, world.format, world.modifiers, world.size, world.importable);
        note("made", made.has_value());
        if (made) {
            note("import", QList<uint64_t>(made->importModifiers));
            chain = std::move(made->swapchain);
        }
    } else {
        chain = Swapchain::createForSampling(&world.source, &world.target, world.format, world.modifiers.value(0), world.size, world.importable);
        note("made", chain != nullptr);
    }
    if (!chain) {
        return notes;
    }
    note("result", chain->format(), chain->modifier(), chain->size(), chain->m_secondCopy != nullptr, chain->m_sourceFormat);
    OutputFrame frame;
    for (int step = 1 + roll(6); step > 0; --step) {
        GraphicsBuffer buffer{step, rarely(8) ? world.size + QSize(1, 0) : world.size, uint32_t(world.size.width() * 8 + 64 * roll(3)), {rarely(4) ? someFormat(true) : world.format, arrangements[roll(arrangements.size())]}, !rarely(10), rarely(6), {}};
        note("suits", chain->isSuitableFor(&buffer), chain->needsRecreation());
        auto point = rarely(2) ? std::make_shared<SyncReleasePoint>(SyncReleasePoint{step}) : nullptr;
        const auto copied = chain->copyRgbBuffer(&buffer, someDamage(world.size), FileDescriptor(step), rarely(2) ? &frame : nullptr, point);
        note("copied", copied ? copied->buffer->id : -1, copied ? copied->sync.id : -1, copied && copied->releasePoint ? copied->releasePoint->id : -1);
        switch (roll(20)) {
        case 0: chain->resetDamageTracking(); break;
        case 1: chain->handleGpuReset(); break;
        case 2: chain->handleDeviceRemoved(roll(2) ? &world.source : &world.target); break;
        case 3: refusals = roll(4); break;
        }
    }
    return notes;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 1000000;
    int copies = 0;
    for (int round = 0; round < rounds; ++round) {
        World world{someCard(1), someCard(2), someCard(3), DrmDevice{false, false, false, GraphicsBufferAllocator("the screen")}, someFormats(false)};
        if (rarely(2)) {
            world.importable = world.target.importable;
        }
        // Mostly something that the source can read.
        world.format = someFormat(false);
        world.modifiers = someModifiers();
        if (!rarely(6) && !world.source.importable.isEmpty()) {
            const auto it = std::next(world.source.importable.cbegin(), roll(world.source.importable.size()));
            world.format = it.key();
            world.modifiers = rarely(4) ? world.modifiers : it.value();
        }
        world.size = QSize(1 + roll(3000), 1 + roll(2000));
        world.toScreen = rarely(2);
        for (auto *setting : {&world.linear, &world.vulkan}) {
            *setting = rarely(4) ? std::optional(roll(2) == 0) : std::nullopt;
        }
        GpuManager::self()->software = rarely(3) ? nullptr : &world.software;
        GpuManager::self()->compatible = rarely(30) ? nullptr : &world.target;
        Old::s_forceLinear = New::s_forceLinear = world.linear;
        Old::s_allowVulkanCopy = New::s_allowVulkanCopy = world.vulkan;
        const int strictness = refusals = rarely(2) ? 0 : roll(6);
        const quint32 seed = dice();
        const QStringList old = run<Old::MultiGpuSwapchain>(world, seed);
        const quint32 next = dice();
        refusals = strictness;
        const QStringList ours = run<New::MultiGpuSwapchain>(world, seed);
        if (old != ours && ++differences <= 8) {
            const auto at = std::ranges::mismatch(old, ours);
            printf("round %d, step %ld of %lld\n  original %s\n  ours     %s\n", round, long(at.in1 - old.begin()), (long long)old.size(), at.in1 == old.end() ? "nothing" : qPrintable(*at.in1), at.in2 == ours.end() ? "nothing" : qPrintable(*at.in2));
        }
        dice.seed(next);
        for (const QString &line : old) {
            static const QRegularExpression details(QStringLiteral(" (\"|-?[0-9]|true|false|Q|KWin|Region|\\().*"));
            ++seen[QString(line).remove(details)];
            if (line.startsWith("buffers for") && line.endsWith("true")) {
                ++seen[line.section(u'"', 0, 1).remove(QRegularExpression(QStringLiteral(" [0-9]+$"))) + "\" made"];
            }
        }
        copies += old.size() > 4;
    }
    printf("%d pairs of cards, %d of them with copies, %d differences\n", rounds, copies, differences);
    for (const auto &[what, count] : seen.asKeyValueRange()) {
        printf("  %-52s %d\n", qPrintable(what), count);
    }
    for (const char *what : {"bytes to image", "image to bytes", "image to image", "draw image to image", "copy with OpenGL"}) {
        if (seen[what] < rounds / 1000) {
            printf("too few times: %s\n", what);
            return 1;
        }
    }

    // A usual computer: an Intel processor draws for a fast card with the cable. Each knows as many formats as a real one.
    dice.seed(1);
    const auto many = [](std::initializer_list<uint64_t> modifiers) {
        FormatModifierMap map;
        for (const auto &[format, info] : FormatInfo::s_knownFormats) {
            map[format] = ModifierList(modifiers);
        }
        return map;
    };
    World world{someCard(1), someCard(2), someCard(3), DrmDevice{false, false, false, GraphicsBufferAllocator("the screen")}};
    const auto fill = [](RenderDevice &card, const FormatModifierMap &formats, bool internal, bool intel) {
        card.device = DrmDevice{false, intel, !intel, GraphicsBufferAllocator("screens")};
        card.vulkan.emplace();
        card.vulkan->formats = card.importable = card.display.all = card.display.own = formats;
        card.vulkan->alignment = 4096;
        card.context = std::make_shared<EglContext>(EglContext{1});
        card.internal = internal;
        card.reset = false;
    };
    fill(world.source, many({0, 1, 2, 3, 4, 5, 6, DRM_FORMAT_MOD_INVALID}), true, true);
    fill(world.target, many({0, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, DRM_FORMAT_MOD_INVALID}), false, false);
    GpuManager::self()->software = nullptr;
    GpuManager::self()->compatible = &world.target;
    writing = false;
    refusals = 0;
    const auto time = [&](const char *name, uint32_t format, const FormatModifierMap &screen) {
        const auto cost = [&]<typename Swapchain>(Swapchain *) {
            return nanoseconds([&] {
                keep(Swapchain::createForSampling(&world.source, &world.target, format, 0, QSize(1920, 1080), screen));
            });
        };
        const double old = cost((Old::MultiGpuSwapchain *)nullptr);
        printTimes(name, old, cost((New::MultiGpuSwapchain *)nullptr));
    };
    printTimesHeader();
    time("buffers in the same format", DRM_FORMAT_ARGB8888, world.target.importable);
    FormatModifierMap few;
    few[DRM_FORMAT_ABGR16161616F] = {0, 1};
    time("buffers in another one", DRM_FORMAT_ARGB8888, few);

    auto old = Old::MultiGpuSwapchain::createForSampling(&world.source, &world.target, DRM_FORMAT_ARGB8888, 0, QSize(1920, 1080), world.target.importable);
    auto ours = New::MultiGpuSwapchain::createForSampling(&world.source, &world.target, DRM_FORMAT_ARGB8888, 0, QSize(1920, 1080), world.target.importable);
    GraphicsBuffer buffer{1, QSize(1920, 1080), 1920 * 4, {DRM_FORMAT_ARGB8888, 0}, true, false, {}};
    Region damage;
    for (int i = 0; i < 6; ++i) {
        damage += Rect(i * 100, i * 90, 80, 70);
    }
    const auto copy = [&](auto &chain) {
        return nanoseconds([&] {
            keep(chain->copyRgbBuffer(&buffer, damage, FileDescriptor(1), nullptr, nullptr));
        });
    };
    const double before = copy(old);
    printTimes("copy six pieces", before, copy(ours));
    return differences != 0;
}
