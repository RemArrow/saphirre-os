// Asks KWin's original code and ours who may take the keyboard or come to the front, in every possible situation. The
// functions are cut out of activation.cpp and x11window.cpp, and get simple stand-ins. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/policy.h"

#define KWIN_BUILD_X11 1
#undef qCDebug
#define qCDebug(category) QNoDebug()

namespace KWin
{
enum class FocusStealingPreventionLevel { None, Low, Medium, High, Extreme };
}
using namespace KWin;
using xcb_timestamp_t = uint32_t;
enum class SessionState { Normal, Saving, Quitting };
namespace NET
{
// As in KWindowSystem's netwm.cpp
static int timestampCompare(unsigned long time1, unsigned long time2) { return time1 == time2 ? 0 : quint32(time1 - time2) < 0x7fffffffU ? 1 : -1; }
}

struct Rules
{
    std::optional<FocusStealingPreventionLevel> level; // a window rule for this window
    FocusStealingPreventionLevel protection = FocusStealingPreventionLevel::Medium;
    bool accept = false;
    FocusStealingPreventionLevel checkFSP(FocusStealingPreventionLevel usual) const { return level.value_or(usual); }
    FocusStealingPreventionLevel checkFPP(FocusStealingPreventionLevel) const { return protection; }
    bool checkAcceptFocus(bool) const { return accept; }
};
struct LayerSurfaceV1Interface
{
    enum Layer { BackgroundLayer, BottomLayer, TopLayer, OverlayLayer } kind;
    Qt::Edges edges;
    Layer layer() const { return kind; }
    Qt::Edges anchor() const { return edges; }
};
struct Window
{
    enum class SameApplicationCheck { RelaxedForActive };
    Rules rule;
    uint32_t time = 0, serial = 0;
    const Window *parent = nullptr;
    bool child = false, family = false, desktop = false, splash = false, here = true, layered = false;
    int screen = 0;
    QString app;
    LayerSurfaceV1Interface surface{};

    const Rules *rules() const { return &rule; }
    uint32_t userTime() const { return time; }
    uint32_t lastUsageSerial() const { return serial; }
    const Window *transientFor() const { return parent; }
    bool hasTransient(const Window *window, bool) const { return window->child; }
    bool isDesktop() const { return desktop; }
    bool isSplash() const { return splash; }
    bool isOnActiveOutput() const { return here; }
    int output() const { return screen; }
    QString desktopFileName() const { return app; }
    QString activationToken() const { return QStringLiteral("token"); }
    static bool belongToSameApplication(const Window *a, const Window *, SameApplicationCheck) { return a->family; }
};
struct LayerShellV1Window : Window
{
    const LayerSurfaceV1Interface *shellSurface() const { return &surface; }
};
template<typename To, typename From>
static To qobject_cast(From *window) { return window->layered ? static_cast<To>(window) : nullptr; }

static struct Input
{
    uint32_t last = 100;
    uint32_t lastInteractionSerial() const { return last; }
} theInput;
static Input *input() { return &theInput; }
static struct Options
{
    FocusStealingPreventionLevel level;
    FocusStealingPreventionLevel focusStealingPreventionLevel() const { return level; }
} theOptions, *options = &theOptions;
struct SessionManager
{
    SessionState now = SessionState::Normal;
    SessionState state() const { return now; }
};
struct Facts
{
    Window *m_activeWindow = nullptr;
    QString m_activationToken, m_activationTokenAppId;
    uint32_t m_activationTokenSerial = 0;
    SessionManager session;
    Window *activeWindow() const { return m_activeWindow; }
    const SessionManager *sessionManager() const { return &session; }
};
static Facts theFacts;
static Facts *workspace() { return &theFacts; }

#define WINDOWS                                                                     \
    struct X11Window : Window                                                       \
    {                                                                               \
        bool allowWindowActivation(xcb_timestamp_t time);                           \
    };                                                                              \
    struct Workspace : Facts                                                        \
    {                                                                               \
        bool allowFullClientRaising(const KWin::Window *window, uint32_t time);     \
        bool mayActivate(Window *window, const QString &token) const;               \
        bool mayActivateOnMap(Window *window);                                      \
    };
namespace KWin
{
using ::Window;
}
namespace Before
{
WINDOWS
#include "permission-old.inc"
}
namespace After
{
WINDOWS
#include "permission-new.inc"
}

static void count(bool before, bool after, const char *what)
{
    if (before != after && ++differences <= 10) {
        printf("differs: %s, KWin says %s\n", what, before ? "yes" : "no");
    }
}

int main()
{
    long asked = 0, allowed = 0, stricter = 0;
    const auto level = [](int number) { return FocusStealingPreventionLevel(number); };
    const uint32_t times[]{0, 1, 2, 1000, 1001, 0x7ffffffe, 0x7fffffff, 0x80000000, 0x80000001, 0x80000002, 0xfffffffe, 0xffffffff};
    // X11: both levels, whether there is an active window, a desktop, the same program, the state of the session, whether
    // the rules say it takes the keyboard, and times that are equal, close, or on both sides of where the clock starts again
    for (int own = 0; own < 5; ++own) for (int other = 0; other < 5; ++other) for (int bits = 0; bits < 32; ++bits) for (int state = 0; state < 3; ++state) {
        theOptions.level = level(own);
        Window active;
        active.rule.protection = level(other);
        active.desktop = bits & 2;
        theFacts = {.m_activeWindow = bits & 1 ? &active : nullptr, .session = {SessionState(state)}};
        for (uint32_t used : times) for (uint32_t last : times) for (int given = 0; given < 2; ++given) {
            active.time = last;
            Window window;
            window.family = bits & 4;
            window.rule.accept = bits & 8;
            if (bits & 16) {
                window.rule.level = level((own + 2) % 5);
            }
            window.time = given ? 1000 : used; // it is only asked if there is no other time
            const uint32_t time = given ? used : -1U;
            const bool focus = Before::X11Window{window}.allowWindowActivation(time);
            count(focus, After::X11Window{window}.allowWindowActivation(time), "X11, keyboard");
            const bool raise = Before::Workspace{theFacts}.allowFullClientRaising(&window, used);
            count(raise, After::Workspace{theFacts}.allowFullClientRaising(&window, used), "X11, front");
            asked += 2;
            allowed += focus + raise;
        }
    }
    printf("X11: %ld questions, %ld times yes\n", asked, allowed);
    asked = allowed = 0;
    // Wayland: the same with tokens, parents and layers
    for (int own = 0; own < 5; ++own) for (int rule = -1; rule < 5; ++rule) for (int bits = 0; bits < 512; ++bits) for (int serial = 99; serial < 102; ++serial) for (int layer = -1; layer < 4; ++layer) for (int edges = 0; edges < 16; ++edges) {
        if (layer < 0 && edges) {
            break;
        }
        theOptions.level = level(own);
        Window active, parent, grandparent, window;
        theFacts = {.m_activeWindow = bits & 1 ? &active : nullptr, .m_activationToken = bits & 2 ? QStringLiteral("token") : bits & 4 ? QStringLiteral("other") : QString(),
                    .m_activationTokenAppId = QStringLiteral("app"), .m_activationTokenSerial = uint32_t(serial)};
        window.app = bits & 8 ? QStringLiteral("app") : QStringLiteral("another");
        window.child = bits & 16;
        if (bits & 32) {
            window.parent = &parent;
            parent.serial = bits & 64 ? serial : 0;
            parent.parent = &grandparent;
            grandparent.serial = bits & 128 ? serial : 0;
        }
        window.screen = bits & 256 ? 1 : 0;
        if (layer >= 0) {
            window.layered = true;
            window.surface = {LayerSurfaceV1Interface::Layer(layer), Qt::Edges(edges)};
        }
        if (rule >= 0) {
            window.rule.level = level(rule);
        }
        Before::Workspace before{theFacts};
        After::Workspace after{theFacts};
        for (const QString &token : {QStringLiteral("token"), QString()}) {
            const bool result = before.mayActivate(&window, token);
            count(result, after.mayActivate(&window, token), "Wayland, asked");
            asked++;
            allowed += result;
        }
        if (layer < 0) {
            for (int kind = 0; kind < 6; ++kind) {
                window.desktop = kind % 3 == 1;
                window.splash = kind % 3 == 2;
                window.here = kind < 3;
                const bool original = before.mayActivateOnMap(&window), ours = after.mayActivateOnMap(&window);
                // Ours also asks the window rules first; without one, both have to say the same.
                if (rule < 0) {
                    count(original, ours, "Wayland, new");
                } else if (original != ours) {
                    stricter++;
                    const auto wanted = level(rule);
                    count(ours, wanted <= FocusStealingPreventionLevel::Low ? true : before.mayActivate(&window, window.activationToken()), "Wayland, new with a rule");
                }
                asked++;
                allowed += original;
            }
        }
    }
    printf("Wayland: %ld questions, %ld times yes, %ld times a window rule counts that KWin overlooked\n%d differ\n\n", asked, allowed, stricter, differences);

    printTimesHeader();
    Window active, parent, window;
    window.parent = &parent;
    theOptions.level = FocusStealingPreventionLevel::Medium;
    theFacts = {.m_activeWindow = &active, .m_activationToken = QStringLiteral("other"), .m_activationTokenAppId = QStringLiteral("app"), .m_activationTokenSerial = 100};
    Before::Workspace before{theFacts};
    After::Workspace after{theFacts};
    const QString token = QStringLiteral("token");
    printTimes("new window", nanoseconds([&] { keep(before.mayActivate(&window, token)); }), nanoseconds([&] { keep(after.mayActivate(&window, token)); }));
    return differences != 0;
}
