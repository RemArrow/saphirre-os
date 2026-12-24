// Picks modes and scales for made-up displays with KWin's original code and with ours. Both are cut out of
// outputconfigurationstore.cpp. See tests/facet/compare.sh.
//
// The original reads past the end of a list if all modes are interlaced and none is preferred, so that is left out.
#include <QtCore>
#include <drm_mode.h>
#include <ranges>

#include "compare.h"
#include "facet/displays.h"

struct Cvt
{
    uint32_t flags = 0;
};
struct OutputModeline
{
    enum class Flag : uint {
        Preferred = 0x1,
        Generated = 0x2,
    };
    Q_DECLARE_FLAGS(Flags, Flag)
    std::optional<Cvt> timings;
    std::optional<Cvt> cvt() const { return timings; }
};
struct OutputMode
{
    QSize pixels;
    uint32_t refresh;
    OutputModeline line;
    OutputModeline::Flags someFlags;
    bool removed;
    QSize size() const { return pixels; }
    uint32_t refreshRate() const { return refresh; }
    const OutputModeline &modeline() const { return line; }
    OutputModeline::Flags flags() const { return someFlags; }
    bool isRemoved() const { return removed; }
};
struct Edid
{
    std::optional<QSize> native;
    std::optional<QSize> likelyNativeResolution() const { return native; }
};
struct BackendOutput
{
    QList<std::shared_ptr<OutputMode>> list;
    Edid description;
    QString connector;
    QSize millimeters;
    bool internal;
    QList<std::shared_ptr<OutputMode>> modes() const { return list; }
    const Edid &edid() const { return description; }
    QString name() const { return connector; }
    QSize physicalSize() const { return millimeters; }
    bool isInternal() const { return internal; }
};
struct Device
{
    bool lid;
    bool isLidSwitch() const { return lid; }
};
struct Input
{
    QList<Device *> list;
    QList<Device *> devices() const { return list; }
};
static Input theInput;
static Input *input() { return &theInput; }

namespace Original
{
struct OutputConfigurationStore
{
    std::shared_ptr<OutputMode> chooseMode(BackendOutput *output) const;
    double chooseScale(BackendOutput *output, const QSize &modeSize) const;
};
#include "displays-old.inc"
}
namespace KWin
{
struct OutputConfigurationStore
{
    std::shared_ptr<OutputMode> chooseMode(BackendOutput *output) const;
    double chooseScale(BackendOutput *output, const QSize &modeSize) const;
};
#include "displays-new.inc"
}

int main()
{
    const Original::OutputConfigurationStore before;
    const KWin::OutputConfigurationStore after;
    const QList<QSize> sizes{{640, 480}, {1024, 768}, {1280, 720}, {1280, 800}, {1920, 1080}, {1920, 1200}, {2560, 1440}, {2880, 1800}, {3440, 1440}, {3840, 1080}, {3840, 2160}, {5120, 1440}, {7680, 2160}, {1080, 1920}, {720, 1600}};
    Device lid{true}, mouse{false};
    int checks = 0, scaled = 0, skipped = 0;
    const auto check = [&](const char *what, bool good) {
        ++checks;
        if (!good && ++differences < 10) {
            printf("differ: %s\n", what);
        }
    };
    for (int round = 0; round < 300000; ++round) {
        BackendOutput output;
        output.connector = roll(8) ? "DP-1" : "VGA-1";
        output.internal = roll(3) == 0;
        output.millimeters = roll(20) ? QSize(40 + roll(1800), 40 + roll(1100)) : QSize(roll(5), roll(5));
        if (roll(3) == 0) {
            output.description.native = sizes[roll(sizes.size())];
        }
        theInput.list = roll(2) ? QList<Device *>{&mouse, &lid} : QList<Device *>{&mouse};
        bool broken = true, progressive = false, preferred = false;
        for (int i = roll(12); i >= 0; --i) {
            OutputMode mode{
                .pixels = sizes[roll(sizes.size())],
                .refresh = std::array<uint32_t, 8>{24000, 30000, 49999, 50000, 59940, 60000, 120000, 165000}[roll(8)],
                .line = {},
                .someFlags = {},
                .removed = roll(15) == 0,
            };
            if (roll(4)) {
                mode.line.timings = Cvt{roll(6) ? 0u : uint32_t(DRM_MODE_FLAG_INTERLACE)};
            }
            mode.someFlags.setFlag(OutputModeline::Flag::Preferred, roll(6) == 0);
            mode.someFlags.setFlag(OutputModeline::Flag::Generated, roll(8) == 0);
            if (!mode.removed && !(mode.someFlags & OutputModeline::Flag::Generated)) {
                broken = false;
                progressive |= !mode.line.timings || !mode.line.timings->flags;
                preferred |= bool(mode.someFlags & OutputModeline::Flag::Preferred);
            }
            output.list.append(std::make_shared<OutputMode>(mode));
        }
        if (broken || progressive || preferred) {
            check("mode", before.chooseMode(&output) == after.chooseMode(&output));
        } else {
            ++skipped;
        }
        const QSize size = sizes[roll(sizes.size())];
        const double scale = before.chooseScale(&output, size);
        scaled += scale != 1;
        check("scale", scale == after.chooseScale(&output, size));

        const QSize target = sizes[roll(sizes.size())];
        const double sourceScale = 1 + roll(9) * 0.25;
        const double mirrored = Original::mirrorScale(size, sourceScale, target);
        int x, y;
        check("mirrored scale", mirrored == KWin::Facet::facet_display_mirror(size.width(), size.height(), sourceScale, target.width(), target.height(), x, y));
        check("mirrored offset", Original::calculateRenderOffset(size, sourceScale, target, mirrored) == QPoint(x, y));
    }
    printf("%d checks, %d differ (%d displays scaled, %d without a usable mode left out)\n", checks, differences, scaled, skipped);
    return differences != 0;
}
