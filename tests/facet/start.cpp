// What the compositor draws to, which protocols a program gets to see, which Linux has timelines that work, and which backlight belongs to
// which display: KWin's original pieces of main_wayland.cpp, wayland_server.cpp and workspace.cpp, and ours. See tests/facet/compare.sh.
// What this doesn't ask for: ours also hides kde_output_management_v2 and org_kde_kwin_dpms_manager from programs in a sandbox. Any of them
// could turn off the screens or change them for good. The original shows them, see facet/rust/policy/src/start.rs.
#include <QtCore>

#include "compare.h"
#include "facet/backlight.h"
#include "facet/start.h"
#include "utils/version.h"

#include <ranges>

#define KWIN_BUILD_X11 1

using namespace KWin;

// The options of the program and its environment, as main() asks for them.
static bool set[6];
struct Parser
{
    bool isSet(int option) const { return set[option]; }
};
static const Parser parser;
static const int drmOption = 0, x11DisplayOption = 1, waylandDisplayOption = 2, virtualFbOption = 3;
static QByteArray said;
static bool environmentHas(const char *name) { return set[qstrcmp(name, "WAYLAND_DISPLAY") == 0 ? 4 : 5]; }
static void say(const char *text) { said = text; }
static void say(const char *text, const char *what) { said = QByteArray(text).replace("%s", what); }
#define qEnvironmentVariableIsSet environmentHas
#undef qInfo
#define qInfo say

struct FilteredDisplay
{
    FilteredDisplay(QObject *) { }
    virtual ~FilteredDisplay() = default;
    virtual bool allowInterface(struct ClientConnection *client, const QByteArray &interfaceName) = 0;
};
struct ClientConnection
{
    bool sandboxed;
    bool isSandboxed() const { return sandboxed; }
};
struct WaylandServer
{
    ClientConnection *xwayland = nullptr, *method = nullptr;
    ClientConnection *xWaylandConnection() const { return xwayland; }
    ClientConnection *inputMethodConnection() const { return method; }
    WaylandServer *externalBrightness() { return this; }
    QList<struct BrightnessDevice *> lights;
    QList<BrightnessDevice *> devices() const { return lights; }
};
static WaylandServer theServer;
static WaylandServer *waylandServer() { return &theServer; }

struct BrightnessDevice
{
    bool internal, ddc;
    QByteArray edid;
    std::optional<double> observed;
    bool isInternal() const { return internal; }
    bool usesDdcCi() const { return ddc; }
    QByteArray edidBeginning() const { return edid; }
    std::optional<double> observedBrightness() const { return observed; }
};
struct Edid
{
    QByteArray data;
    bool valid;
    bool isValid() const { return valid; }
    QByteArray raw() const { return data; }
};
struct BackendOutput
{
    bool internal, broken, ddc, software;
    Edid theEdid;
    BrightnessDevice *device;
    bool isInternal() const { return internal; }
    bool isDdcCiKnownBroken() const { return broken; }
    bool allowDdcCi() const { return ddc; }
    bool allowSdrSoftwareBrightness() const { return software; }
    const Edid &edid() const { return theEdid; }
    BrightnessDevice *brightnessDevice() const { return device; }
};
struct ChangeSet
{
    std::optional<bool> allowDdcCi, allowSdrSoftwareBrightness, detectedDdcCi;
    std::optional<double> brightness, currentHardwareBrightness;
    std::optional<BrightnessDevice *> brightnessDevice;
    bool operator==(const ChangeSet &) const = default;
};
struct OutputConfiguration
{
    QMap<BackendOutput *, std::shared_ptr<ChangeSet>> sets;
    std::shared_ptr<ChangeSet> changeSet(BackendOutput *output)
    {
        auto &set = sets[output];
        if (!set) {
            set = std::make_shared<ChangeSet>();
        }
        return set;
    }
    std::shared_ptr<ChangeSet> constChangeSet(BackendOutput *output) const { return sets[output]; }
};
struct Application
{
    QList<BackendOutput *> all;
    Application *outputBackend() { return this; }
    const QList<BackendOutput *> &outputs() const { return all; }
};
static Application theApplication;
static Application *kwinApp() { return &theApplication; }

namespace Original
{
struct Workspace
{
    void assignBrightnessDevices(OutputConfiguration &outputConfig);
};
#include "start-old.inc"
static int backend()
{
#include "start-backend-old.inc"
    return int(backendType);
}
static bool timelines(const Version &linuxVersion)
{
    const auto check = [&] {
#include "start-timelines-old.inc"
        said = "yes";
    };
    said.clear();
    check();
    return !said.isEmpty();
}
}
namespace KWin
{
struct Workspace
{
    void assignBrightnessDevices(OutputConfiguration &outputConfig);
};
#include "start-new.inc"
static int backend()
{
#include "start-backend-new.inc"
    return int(backendType);
}
static bool timelines(const Version &linuxVersion)
{
    const auto check = [&] {
#include "start-timelines-new.inc"
        said = "yes";
    };
    said.clear();
    check();
    return !said.isEmpty();
}
}

static void check(bool same, const char *what)
{
    if (!same && ++differences < 9) {
        printf("differ: %s\n", what);
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 200000;
    for (int bits = 0; bits < 64; ++bits) {
        for (int i = 0; i < 6; ++i) {
            set[i] = bits >> i & 1;
        }
        said.clear();
        const int first = Original::backend();
        const QByteArray before = std::exchange(said, {});
        const int second = KWin::backend();
        check(first == second && before == said, "backend");
    }

    for (uint32_t major = 0; major < 9; ++major) {
        for (uint32_t minor = 0; minor < 22; ++minor) {
            for (uint32_t patch = 0; patch < 40; ++patch) {
                check(Original::timelines({major, minor, patch}) == KWin::timelines({major, minor, patch}), "timelines");
            }
        }
    }

    Original::KWinDisplay oldDisplay(nullptr);
    KWin::KWinDisplay newDisplay(nullptr);
    QList<QByteArray> protocols{"", "nothing", "wl_compositor", "xdg_wm_base", "ORG_KDE_KWIN_FAKE_INPUT", "xwayland_shell_v", "xwayland_shell_v11"};
    for (const auto &some : {oldDisplay.restrictedInterfaces, oldDisplay.inputmethodInterfaces, oldDisplay.xwaylandInterfaces}) {
        protocols += some.values();
    }
    int hidden = 0;
    for (const QByteArray &protocol : std::as_const(protocols)) {
        for (int bits = 0; bits < 8; ++bits) {
            ClientConnection client{bool(bits & 1)}, other{false};
            theServer.xwayland = bits & 2 ? &client : &other;
            theServer.method = bits & 4 ? &client : nullptr;
            const bool first = oldDisplay.allowInterface(&client, protocol);
            hidden += !first;
            check(first == newDisplay.allowInterface(&client, protocol), "protocol");
        }
    }

    int assigned = 0;
    for (int round = 0; round < rounds; ++round) {
        const auto edid = [](int most) {
            QByteArray text(roll(most), 0);
            for (char &letter : text) {
                letter = char('a' + (roll(8) == 0));
            }
            return text;
        };
        std::vector<BrightnessDevice> lights(roll(5));
        for (BrightnessDevice &light : lights) {
            light = {roll(3) == 0, bool(roll(2)), edid(4), roll(3) ? std::optional(roll(0.0, 1.0)) : std::nullopt};
        }
        std::vector<BackendOutput> outputs(roll(5));
        for (BackendOutput &output : outputs) {
            output = {roll(3) == 0, roll(5) == 0, roll(4) != 0, bool(roll(2)), {edid(6), roll(5) != 0}, lights.empty() || roll(2) ? nullptr : &lights[roll(lights.size())]};
        }
        theServer.lights.clear();
        theApplication.all.clear();
        for (BrightnessDevice &light : lights) {
            theServer.lights.append(&light);
        }
        OutputConfiguration before, after;
        for (BackendOutput &output : outputs) {
            theApplication.all.append(&output);
            if (roll(2)) {
                const auto maybe = [] {
                    return roll(2) ? std::optional(bool(roll(2))) : std::nullopt;
                };
                const ChangeSet set{.allowDdcCi = maybe(), .allowSdrSoftwareBrightness = maybe()};
                *before.changeSet(&output) = set;
                *after.changeSet(&output) = set;
            }
        }
        Original::Workspace().assignBrightnessDevices(before);
        KWin::Workspace().assignBrightnessDevices(after);
        bool same = before.sets.keys() == after.sets.keys();
        for (BackendOutput &output : outputs) {
            same = same && *before.changeSet(&output) == *after.changeSet(&output);
            assigned += before.changeSet(&output)->brightnessDevice.value_or(nullptr) != nullptr;
        }
        check(same, "backlights");
    }
    printf("64 starts, 7920 versions of Linux, %d protocols (hidden %d times), %d desks (%d backlights found their display), %d differ\n", int(protocols.size()), hidden, rounds, assigned, differences);

    printTimesHeader();
    ClientConnection client{true};
    const QByteArray protocol = "wl_compositor";
    printTimes("protocol", nanoseconds([&] {
        keep(oldDisplay.allowInterface(&client, protocol));
    }), nanoseconds([&] {
        keep(newDisplay.allowInterface(&client, protocol));
    }));
    BrightnessDevice light{false, true, "abc", 0.5}, panel{true, false, {}, 0.5};
    BackendOutput laptop{true, false, true, false, {"xyz", true}, nullptr}, monitor{false, false, true, false, {"abcdef", true}, nullptr};
    theServer.lights = {&light, &panel};
    theApplication.all = {&laptop, &monitor};
    printTimes("backlights", nanoseconds([] {
        OutputConfiguration config;
        Original::Workspace().assignBrightnessDevices(config);
        keep(config);
    }), nanoseconds([] {
        OutputConfiguration config;
        KWin::Workspace().assignBrightnessDevices(config);
        keep(config);
    }));
    return differences != 0;
}
