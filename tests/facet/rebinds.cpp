// What buttons of mice and drawing tablets do instead of what they were made for: KWin's whole filter against ours, with
// settings files that make sense and others that don't, and the events of all devices.
//
// These things are wrong with the original. The first is repaired by compare.sh, and the others are looked at one by one at the
// end, because it can't do them. Otherwise, whatever goes down here goes up before the settings change, and with the same pen.
// - A button of the mouse that isn't a number is the button 0, if there are modifiers.
// - What went down instead of a button stays down if the settings change, or the plugin ends, before the button goes up.
// - A key goes up where the keyboard has it by then, and not where it was pressed.
// - A button that gets something else to do while it's down never goes up for the program that saw it go down. The same
//   happens if it stands for a button of the pen, and the first pen comes while it's down. Here, one is there from the start.
// - If another pen comes meanwhile, the button goes up on that one.
#include <QtGui>
#include <KConfig>
#include <KConfigGroup>
#include <array>
#include <linux/input-event-codes.h>
#include <set>
#include <variant>
#include <xkbcommon/xkbcommon.h>

#include "compare.h"
#include "facet/rebinds.h"
#include "input-world.h"

#undef qCWarning
#define qCWarning(...) QNoDebug()

namespace KWin
{
namespace InputFilterOrder
{
enum { ButtonRebind };
}
struct Tablet : InputDevice
{
    QString called;
    Tablet(const QString &name) : called(name) { }
    QString name() const override { return called; }
};

struct PointerButtonEvent { Qt::MouseButton button; PointerButtonState state; std::chrono::microseconds timestamp; };
struct TabletToolProximityEvent { QPointF position; };
struct TabletToolAxisEvent { QPointF position; };
struct TabletToolTipEvent { QPointF position; };
struct TabletPadButtonEvent { InputDevice *device; uint button; bool pressed; std::chrono::microseconds time; };
struct TabletToolButtonEvent { InputDevice *device; uint button; bool pressed; InputDeviceTabletTool *tool; std::chrono::microseconds time; };
struct TabletPadDialEvent { InputDevice *device; double delta; int number; std::chrono::microseconds time; };
struct TabletPadRingEvent { InputDevice *device; double position; int number; quint32 mode; std::chrono::microseconds time; };

struct InputEventFilter
{
    InputEventFilter(int) { }
    virtual ~InputEventFilter() = default;
    virtual bool pointerButton(PointerButtonEvent *) = 0;
    virtual bool tabletToolProximityEvent(TabletToolProximityEvent *) = 0;
    virtual bool tabletToolAxisEvent(TabletToolAxisEvent *) = 0;
    virtual bool tabletToolTipEvent(TabletToolTipEvent *) = 0;
    virtual bool tabletPadButtonEvent(TabletPadButtonEvent *) = 0;
    virtual bool tabletToolButtonEvent(TabletToolButtonEvent *) = 0;
    virtual bool tabletPadDialEvent(TabletPadDialEvent *) = 0;
    virtual bool tabletPadRingEvent(TabletPadRingEvent *) = 0;
};
// Ours also looks at events before the filters.
struct InputEventSpy
{
    virtual ~InputEventSpy() = default;
    virtual void pointerButton(PointerButtonEvent *) = 0;
    virtual void tabletPadButtonEvent(TabletPadButtonEvent *) = 0;
    virtual void tabletToolButtonEvent(TabletToolButtonEvent *) = 0;
};
static bool later = false; // whether it wants to do something after the filters
struct Input
{
    Xkb keys;
    void installInputEventSpy(InputEventSpy *) { }
    void uninstallInputEventSpy(InputEventSpy *) { }
    Xkb *keyboard() { return &keys; }
    void installInputEventFilter(InputEventFilter *) { notes.push_back(10); }
    void uninstallInputEventFilter(InputEventFilter *) { notes.push_back(11); }
    void addInputDevice(InputDevice *) { notes.push_back(12); }
    void removeInputDevice(InputDevice *) { notes.push_back(13); }
};
static Input *input()
{
    static Input all;
    return &all;
}
struct Plugin
{
    virtual ~Plugin() = default;
};
}
struct KConfigWatcher
{
    using Ptr = std::shared_ptr<KConfigWatcher>;
};

namespace Old
{
#include "rebinds-old.inc"
ButtonRebindsFilter::ButtonRebindsFilter() : KWin::InputEventFilter(0) { }
}
namespace New
{
#include "rebinds-new.inc"
ButtonRebindsFilter::ButtonRebindsFilter() : KWin::InputEventFilter(0) { }
}

template<typename... T>
static QString one(T... of)
{
    const char *all[] = {of...};
    return QString::fromUtf8(all[roll(sizeof...(of))]);
}
static QString number()
{
    if (roll(3)) {
        return QString::number(roll(5));
    }
    // What Qt takes for a number and what it doesn't
    static const QString odd[] = {QStringLiteral(" 1"), QStringLiteral("2 "), QStringLiteral("+3"), QStringLiteral("-1"), QStringLiteral("-0"), QStringLiteral("007"), QStringLiteral("0x1"),
                                  QStringLiteral("1.0"), QStringLiteral("1,000"), QString(), QStringLiteral(" "), QStringLiteral("4294967295"), QStringLiteral("4294967296"), QStringLiteral("2147483648"),
                                  QStringLiteral("99999999999999999999999"), QStringLiteral("\t1\n"), QStringLiteral("1 2"), QStringLiteral("one"), QStringLiteral("+"), QStringLiteral("++1"), QStringLiteral("1e1"),
                                  QString(QChar(0xa0)) + QStringLiteral("1"), QString(QChar(0x661)), QString(QChar(0xff11)), QString(QChar(0xd800)), QStringLiteral("1") + QChar(0), QStringLiteral("33554432"), QStringLiteral("-2147483648")};
    return odd[roll(std::size(odd))];
}
static QString key()
{
    return one("A", "B", "Ctrl+N", "Ctrl+Meta+Y", "Shift+A", "Alt+Shift+Ctrl+Meta+F5", "Num+Del", "Num+Enter", "Num+5", "Del", "!", "Ctrl", "Alt", "Shift", "Meta", "Meta+Ctrl", "F12", "Num+F1", "Volume Up", "PgUp", "Ä", "", "Foo", "A, B", "Num+A", "Esc");
}
static QStringList entry()
{
    QStringList words;
    switch (roll(9)) {
    case 0: case 1: words = {QStringLiteral("Key"), key()}; break;
    case 2: words = {QStringLiteral("AxisKey"), key(), key(), roll(3) ? QString::number(roll(4) * 60) : number()}; break;
    case 3: words = {QStringLiteral("MouseButton"), roll(2) ? QStringLiteral("272") : number()}; break;
    case 4: words = {QStringLiteral("MouseButton"), number(), roll(3) ? QString::number(uint(roll(32)) << 25) : number()}; break;
    case 5: words = {QStringLiteral("TabletToolButton"), number()}; break;
    case 6: words = {QStringLiteral("Scroll")}; break;
    case 7: words = {QStringLiteral("Disabled")}; break;
    default: words = {one("key", "", "Other", "Key ", "MouseButton", "AxisKey", "Key")}; break;
    }
    if (roll(12) == 0) {
        words.removeLast();
    }
    if (roll(12) == 0) {
        words << number();
    }
    return words;
}
static QString tablet() { return one("Pad", "Pen", "Zeichenbrett ß", "?"); }
// Without a name, there can't be a line or a group in the file.
static QString name()
{
    const QString result = number();
    return result.isEmpty() ? QStringLiteral("0") : result;
}

static void fill(KConfigGroup group)
{
    if (roll(3)) {
        KConfigGroup mouse = group.group(QStringLiteral("Mouse"));
        for (int i = roll(5); i > 0; --i) {
            mouse.writeEntry(one("LeftButton", "RightButton", "ExtraButton7", "XButton1", "BackButton", "NoButton", "AllButtons", "MouseButtonMask", "Qt::LeftButton", "leftbutton", "Foo", "1"), entry());
        }
    }
    for (const char *kind : {"Tablet", "TabletTool", "TabletDial", "TabletRing", "Other"}) {
        for (int i = roll(5); i > 0; --i) {
            KConfigGroup of = group.group(QLatin1StringView(kind)).group(tablet());
            if ((kind == QLatin1StringView("TabletRing")) == (roll(20) != 0)) {
                of = of.group(name());
            }
            of.writeEntry(name(), entry());
        }
    }
}

// What stays down, for each of the mistakes that the original makes on its own
template<typename Filter>
static std::array<long, 5> alone()
{
    KWin::Tablet pad(QStringLiteral("Pad"));
    KWin::InputDeviceTabletTool pen, eraser;
    eraser.number = 1;
    KConfig nothing(QString(), KConfig::SimpleConfig), config(QString(), KConfig::SimpleConfig);
    KConfigGroup none = nothing.group(QStringLiteral("ButtonRebinds")), all = config.group(QStringLiteral("ButtonRebinds"));
    all.group(QStringLiteral("Mouse")).writeEntry("ExtraButton7", QStringList{QStringLiteral("Key"), QStringLiteral("Ctrl+N")});
    all.group(QStringLiteral("Mouse")).writeEntry("ExtraButton8", QStringList{QStringLiteral("MouseButton"), QStringLiteral("272"), QStringLiteral("33554432")});
    all.group(QStringLiteral("Tablet")).group(pad.called).writeEntry("1", QStringList{QStringLiteral("TabletToolButton"), QStringLiteral("331")});
    const auto n = [] {
        for (const uint32_t symbol : KWin::Xkb::keysymsFromQtKey(Qt::Key_N)) {
            if (const auto code = KWin::input()->keyboard()->keycodeFromKeysym(symbol)) {
                return code->keyCode;
            }
        }
        return 0u;
    };
    for (seed = 0; !n(); ++seed) { }

    Down now;
    down = &now;
    std::array<long, 5> wrong{};
    const auto mouse = [](Filter &filter, Qt::MouseButton button, bool pressed) {
        KWin::PointerButtonEvent event{button, KWin::PointerButtonState(pressed), 1us};
        return filter.pointerButton(&event);
    };
    const auto tablet = [&](Filter &filter, bool pressed) {
        KWin::TabletPadButtonEvent event{&pad, 1, pressed, 1us};
        return filter.tabletPadButtonEvent(&event);
    };
    const auto pens = [&](Filter &filter, KWin::InputDeviceTabletTool &tool) {
        KWin::TabletToolButtonEvent event{&pad, 9, true, &tool, 1us};
        filter.tabletToolButtonEvent(&event);
    };
    const auto everything = [&](Filter &filter) {
        now.clear();
        filter.loadConfig(all);
        pens(filter, pen);
        mouse(filter, Qt::ExtraButton7, true), mouse(filter, Qt::ExtraButton8, true), tablet(filter, true);
    };
    Filter filter;
    everything(filter);
    filter.loadConfig(none);
    wrong[0] = held(now);
    {
        Filter other;
        everything(other);
    }
    wrong[1] = held(now);

    now.clear();
    filter.loadConfig(all);
    mouse(filter, Qt::ExtraButton7, true);
    const uint32_t before = n();
    for (++seed; !n() || n() == before; ++seed) { }
    mouse(filter, Qt::ExtraButton7, false);
    wrong[2] = held(now);

    filter.loadConfig(none);
    const bool taken = mouse(filter, Qt::ExtraButton7, true);
    filter.loadConfig(all);
    wrong[3] = !taken && mouse(filter, Qt::ExtraButton7, false);

    now.clear();
    pens(filter, pen);
    tablet(filter, true);
    pens(filter, eraser);
    tablet(filter, false);
    wrong[4] = held(now);
    down = nullptr;
    return wrong;
}

int main()
{
    constexpr int rounds = 40000, length = 60;
    long sent[7] = {}, taken = 0, ignored = 0;
    std::vector<std::unique_ptr<KWin::Tablet>> tablets;
    for (const QString &name : {QStringLiteral("Pad"), QStringLiteral("Pen"), QStringLiteral("Zeichenbrett ß"), QStringLiteral("?")}) {
        tablets.push_back(std::make_unique<KWin::Tablet>(name));
    }
    KWin::InputDeviceTabletTool pen;
    for (int round = 0; round < rounds; ++round) {
        seed = dice();
        Old::ButtonRebindsFilter old;
        New::ButtonRebindsFilter ours;
        // Buttons that are down, by the kind of event, the number and the tablet
        std::set<std::array<int, 3>> pressed;
        KWin::InputDeviceTabletTool *tool = roll(4) ? &pen : nullptr;
        old.m_tabletTool = ours.m_tabletTool = tool;
        bool changes = true;
        for (int i = 0; i < length; ++i) {
            changes |= roll(50) == 0;
            const bool reads = changes && pressed.empty();
            std::unique_ptr<KConfig> config;
            KConfigGroup group;
            if (reads) {
                config = std::make_unique<KConfig>(QString(), KConfig::SimpleConfig);
                group = config->group(QStringLiteral("ButtonRebinds"));
                fill(group);
            }
            changes &= !reads;
            int kind = roll(8), button = roll(5), which = roll(4);
            const int mode = roll(3);
            static const Qt::MouseButton buttons[] = {Qt::LeftButton, Qt::RightButton, Qt::ExtraButton7, Qt::XButton1, Qt::NoButton, Qt::AllButtons};
            int mouse = roll(6);
            // Before the settings change, everything goes up. A button that is down can only go up.
            if (changes) {
                const auto [first, number, tablet] = *pressed.begin();
                kind = first, which = tablet;
                (kind == 0 ? mouse : button) = number;
            }
            const std::array<int, 3> what{kind, kind == 0 ? mouse : button, kind == 0 ? 0 : which};
            const bool presses = !pressed.contains(what);
            if (kind < 3) {
                presses ? void(pressed.insert(what)) : void(pressed.erase(what));
            }
            KWin::InputDevice *device = tablets[which].get();
            const QPointF place(roll(0.0, 1000.0), roll(0.0, 1000.0));
            const double delta = roll(3) ? (roll(9) - 4) * 60 : roll(-300.0, 300.0), position = roll(8) == 0 ? -1 : roll(3) ? roll(72) * 5 : roll(0.0, 360.0);
            const std::chrono::microseconds time(roll(1000000));
            const auto happen = [&](auto &filter, bool (*busy)()) {
                notes.clear();
                // What it sends comes back to it as another event, which it has to leave alone.
                again = busy;
                if (reads) {
                    filter.loadConfig(group);
                }
                const auto event = [&](int kind) {
                    switch (kind) {
                    case 0: { KWin::PointerButtonEvent event{buttons[mouse], KWin::PointerButtonState(presses), time}; return filter.pointerButton(&event); }
                    case 1: { KWin::TabletPadButtonEvent event{device, uint(button), presses, time}; return filter.tabletPadButtonEvent(&event); }
                    case 2: { KWin::TabletToolButtonEvent event{device, uint(button), presses, tool, time}; return filter.tabletToolButtonEvent(&event); }
                    case 3: { KWin::TabletPadDialEvent event{device, delta, button, time}; return filter.tabletPadDialEvent(&event); }
                    case 4: case 5: { KWin::TabletPadRingEvent event{device, position, button, quint32(mode), time}; return filter.tabletPadRingEvent(&event); }
                    default: {
                        KWin::TabletToolProximityEvent near{place};
                        KWin::TabletToolAxisEvent axis{place};
                        KWin::TabletToolTipEvent tip{place};
                        return button == 0 ? filter.tabletToolProximityEvent(&near) : button == 1 ? filter.tabletToolAxisEvent(&axis) : filter.tabletToolTipEvent(&tip);
                    }
                    }
                };
                if constexpr (requires { filter.m_spy; }) {
                    if (KWin::PointerButtonEvent event{buttons[mouse], KWin::PointerButtonState(presses), time}; kind == 0) {
                        filter.m_spy.pointerButton(&event);
                    } else if (KWin::TabletPadButtonEvent event{device, uint(button), presses, time}; kind == 1) {
                        filter.m_spy.tabletPadButtonEvent(&event);
                    } else if (KWin::TabletToolButtonEvent event{device, uint(button), presses, tool, time}; kind == 2) {
                        filter.m_spy.tabletToolButtonEvent(&event);
                    }
                }
                const bool result = event(kind);
                if constexpr (requires { filter.m_spy; }) {
                    // Nothing was missed, so nothing happens.
                    if (std::exchange(KWin::later, false)) {
                        filter.letGoOfMissed();
                    }
                }
                notes.push_back(result);
                notes.push_back(filter.m_initialRingPosition);
                notes.push_back(filter.m_tabletCursorPos.x());
                return notes;
            };
            const auto a = happen(old, Old::RebindScope::isRebinding), b = happen(ours, New::RebindScope::isRebinding);
            taken += a[a.size() - 3] != 0;
            ignored += a[a.size() - 3] == 0;
            if (!reads) {
                sent[int(a[0]) < 7 && a.size() > 3 ? int(a[0]) : 0]++;
            }
            if (a != b) {
                if (++differences <= 5) {
                    printf("differs: round %d, step %d, event %d, button %d:", round, i, kind, button);
                    for (size_t j = 0; j < std::max(a.size(), b.size()); ++j) {
                        printf(" %g|%g", j < a.size() ? a[j] : -99, j < b.size() ? b[j] : -99);
                    }
                    printf("\n");
                }
                break;
            }
        }
    }

    again = [] { return false; };
    const auto theirs = alone<Old::ButtonRebindsFilter>(), our = alone<New::ButtonRebindsFilter>();
    printf("held for good after other settings %ld, ours %ld; after the end %ld, ours %ld; with another layout %ld, ours %ld; for a program %ld, ours %ld; on another pen %ld, ours %ld\n",
           theirs[0], our[0], theirs[1], our[1], theirs[2], our[2], theirs[3], our[3], theirs[4], our[4]);
    // The original has to fail here. Otherwise, nothing was checked.
    differences += our != std::array<long, 5>{} || std::ranges::contains(theirs, 0);
    KConfig config(QString(), KConfig::SimpleConfig);
    KConfigGroup group = config.group(QStringLiteral("ButtonRebinds"));
    group.group(QStringLiteral("Mouse")).writeEntry("ExtraButton7", QStringList{QStringLiteral("MouseButton"), QStringLiteral("272")});
    group.group(QStringLiteral("Mouse")).writeEntry("ExtraButton8", QStringList{QStringLiteral("Key"), QStringLiteral("Ctrl+N")});
    seed = 3;
    Old::ButtonRebindsFilter old;
    New::ButtonRebindsFilter ours;
    old.loadConfig(group);
    ours.loadConfig(group);
    printTimesHeader();
    for (const auto &[name, button] : {std::pair("another button", Qt::LeftButton), std::pair("a button for a button", Qt::ExtraButton7), std::pair("a button for a key", Qt::ExtraButton8)}) {
        KWin::PointerButtonEvent event{button, KWin::PointerButtonState::Released, 1us};
        const auto time = [&](auto &filter) {
            return nanoseconds([&] {
                notes.clear();
                event.state = event.state == KWin::PointerButtonState::Pressed ? KWin::PointerButtonState::Released : KWin::PointerButtonState::Pressed;
                keep(filter.pointerButton(&event));
            });
        };
        printTimes(name, time(old), time(ours));
    }
    printf("%d settings: %ld events taken and %ld left, first a key %ld, button %ld, place %ld, frame %ld, pen %ld, wheel %ld: %d differ\n", rounds, taken, ignored, sent[1], sent[2], sent[3], sent[4], sent[5], sent[6], differences);
    return differences != 0 || !taken || !sent[1] || !sent[2] || !sent[3] || !sent[5] || !sent[6];
}
