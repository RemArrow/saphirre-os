// Types on made-up keyboards with KWin's original class and with ours: which modifiers are on, latched, locked and used up,
// the lights, the layouts, and what counts for a shortcut. Also every key of Qt's as symbols of X11, with everything that
// makes a difference. See tests/facet/compare.sh.
//
// A mistake of the original that ours doesn't have: the capitals of the letters 0xb5 and 0xff are not in Latin-1, and Qt gives
// their numbers in Unicode, which are no symbols of X11.
#define QT_NO_DEBUG // Qt would stop at keys that have no letter, but not in a released KWin.
#include <QtCore>
#include <bitset>
#include <set>
#include <span>
#include <QtGui/private/qxkbcommon_p.h>
#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon-compose.h>
#include <xkbcommon/xkbcommon-keysyms.h>
#include <xkbcommon/xkbcommon.h>

#include "compare.h"
#include "core/inputdevice.h"
#include "effect/globals.h"
#include "facet/keys.h"

// There is a keyboard, but nobody listens to it, and one setting.
struct KConfigGroup
{
    int numLock = 2;
    int readEntry(const char *, int) const { return numLock; }
};
struct Config
{
    KConfigGroup values;
    KConfigGroup group(const QString &) const { return values; }
};
using KSharedConfigPtr = Config *;
struct InputMethod
{
    static constexpr bool Force = true;
    void forwardModifiers(bool) { }
};
struct Application
{
    InputMethod *inputMethod() const { return nullptr; }
};
static Application theApplication;
static Application *kwinApp() { return &theApplication; }
Q_STATIC_LOGGING_CATEGORY(KWIN_XKB, "xkb")
static const int EVDEV_OFFSET = 8;

#ifndef XKB_LED_NAME_COMPOSE
#define XKB_LED_NAME_COMPOSE "Compose"
#endif
#ifndef XKB_LED_NAME_KANA
#define XKB_LED_NAME_KANA "Kana"
#endif

namespace KWin
{
struct SeatInterface : QObject
{
};
}

// The class without the parts that need the rest of KWin
#define PARTS \
    Xkb::Xkb(bool) \
        : m_followLocale1(false) \
    { \
    } \
    Xkb::~Xkb() = default; \
    void Xkb::createKeymapFile() { } \
    void Xkb::forwardModifiers() { } \
    void Xkb::ledsChanged(const LEDs &) { ++lights; } \
    void Xkb::modifierStateChanged() { ++changes; } \
    void Xkb::use(xkb_context *context, xkb_keymap *keymap, xkb_compose_table *table) \
    { \
        m_compose.table.reset(xkb_compose_table_ref(table)); \
        m_compose.state.reset(xkb_compose_state_new(table, XKB_COMPOSE_STATE_NO_FLAGS)); \
        updateKeymap(XkbKeymapPtr(xkb_keymap_ref(keymap))); \
    }

namespace Original
{
using namespace KWin;
#include "keyboard-old.inc"
PARTS
}
namespace KWin
{
#include "keyboard-new.inc"
PARTS
}

using KWin::KeyboardKeyState;

static int checks = 0;
static void check(const QString &what, bool good)
{
    ++checks;
    if (!good && ++differences < 15) {
        printf("differ: %s\n", qPrintable(what));
    }
}

template<typename X>
static auto everything(const X &xkb)
{
    const auto &state = xkb.modifierState();
    return std::tuple(int(xkb.depressedModifiers()), int(xkb.latchedModifiers()), int(xkb.lockedModifiers()), int(xkb.modifiers()), int(xkb.consumed()),
                      int(xkb.modifiersRelevantForGlobalShortcuts()), int(xkb.modifiersRelevantForGlobalShortcuts(KEY_W)), int(xkb.leds()), xkb.currentKeysym(), xkb.currentLayout(),
                      uint32_t(state.depressed), uint32_t(state.latched), uint32_t(state.locked), xkb.lights, xkb.changes);
}

int main(int count, char **arguments)
{
    const int rounds = count > 1 ? atoi(arguments[1]) : 400;
    xkb_context *context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    xkb_compose_table *table = xkb_compose_table_new_from_locale(context, "en_US.UTF-8", XKB_COMPOSE_COMPILE_NO_FLAGS);
    if (!table) {
        printf("no compose table\n");
        return 1;
    }
    std::vector<xkb_keymap *> keymaps;
    for (const auto &[layout, variant, options] : {
             std::tuple("us", "", ""), {"us,de", ",nodeadkeys", "grp:alt_shift_toggle"}, {"fr,gr,ru", "bepo,,", "grp:caps_toggle,compose:ralt"},
             {"jp", "", "ctrl:nocaps"}, {"us", "altgr-intl", "lv3:ralt_switch,grp_led:scroll"}, {"il,ara,us", ",,colemak", "shift:both_capslock,grp:win_space_toggle"}}) {
        const xkb_rule_names names{"evdev", "pc105", layout, variant, options};
        if (xkb_keymap *keymap = xkb_keymap_new_from_names(context, &names, XKB_KEYMAP_COMPILE_NO_FLAGS)) {
            keymaps.push_back(keymap);
        } else {
            check(QStringLiteral("no layout %1").arg(layout), false);
        }
    }

    Config config;
    const std::array usual{KEY_LEFTSHIFT, KEY_RIGHTSHIFT, KEY_LEFTCTRL, KEY_RIGHTCTRL, KEY_LEFTALT, KEY_RIGHTALT, KEY_LEFTMETA, KEY_CAPSLOCK, KEY_NUMLOCK, KEY_SCROLLLOCK, KEY_KP7, KEY_KPPLUS, KEY_W, KEY_A, KEY_1, KEY_APOSTROPHE, KEY_ZENKAKUHANKAKU, KEY_SPACE};
    // KWin has only one of them. It keeps the locks when the layouts change.
    Original::Xkb before;
    KWin::Xkb after;
    for (int round = 0; round < rounds; ++round) {
        config.values.numLock = roll(3);
        before.setNumLockConfig(&config);
        after.setNumLockConfig(&config);
        if (roll(4) == 0) {
            qputenv("KWIN_FORCE_NUM_LOCK_EVALUATION", "1");
        }
        xkb_keymap *first = keymaps[roll(keymaps.size())];
        before.use(context, first, table);
        after.use(context, first, table);
        qunsetenv("KWIN_FORCE_NUM_LOCK_EVALUATION");
        std::set<uint32_t> held;
        for (int step = 0; step < 400; ++step) {
            QString what;
            const auto both = [&](const QString &name, auto &&act) {
                what = name;
                act(before);
                act(after);
            };
            const int which = roll(40);
            if (which == 0) {
                both("another keyboard", [keymap = keymaps[roll(keymaps.size())], context, table](auto &xkb) {
                    xkb.use(context, keymap, table);
                });
                held.clear();
            } else if (which < 4) {
                both("a layout", [layout = roll(4)](auto &xkb) {
                    layout == 3 ? xkb.switchToNextLayout() : void(xkb.switchToLayout(layout));
                });
            } else if (which < 10) {
                const int modifier = roll(9) == 8 ? 0 : 1 << roll(8);
                const bool on = roll(2), latch = roll(2);
                both(QStringLiteral("modifier %1").arg(modifier), [&](auto &xkb) {
                    using Modifier = typename std::remove_reference_t<decltype(xkb)>::Modifier;
                    latch ? xkb.setModifierLatched(Modifier(modifier), on) : xkb.setModifierLocked(Modifier(modifier), on);
                });
            } else if (which == 10) {
                const uint32_t depressed = dice() & 0xff, latched = dice() & 0xff, locked = dice() & 0xff, group = roll(4);
                both("a mask", [&](auto &xkb) {
                    xkb.updateModifiers(depressed, latched, locked, group);
                });
            } else {
                const uint32_t key = !held.empty() && roll(2) ? *std::next(held.begin(), roll(held.size())) : roll(3) ? usual[roll(usual.size())] : 1 + roll(247);
                const bool press = !held.contains(key);
                press ? void(held.insert(key)) : void(held.erase(key));
                both(QStringLiteral("key %1").arg(key), [&](auto &xkb) {
                    xkb.updateKey(key, press ? KeyboardKeyState::Pressed : KeyboardKeyState::Released);
                });
            }
            check(QStringLiteral("keyboard %1, step %2, %3").arg(round).arg(step).arg(what), everything(before) == everything(after));
        }
    }

    const auto symbols = [](uint32_t key) {
        for (const Qt::KeyboardModifiers modifiers : {Qt::KeyboardModifiers(), Qt::KeyboardModifiers(Qt::ShiftModifier), Qt::KeyboardModifiers(Qt::KeypadModifier), Qt::KeypadModifier | Qt::ShiftModifier, Qt::ControlModifier | Qt::AltModifier}) {
            const QKeyCombination combination(modifiers, Qt::Key(key));
            auto old = Original::Xkb::keysymsFromQtKey(combination);
            if (old == QList<xkb_keysym_t>{0x39c} || old == QList<xkb_keysym_t>{0x178}) {
                old = {xkb_utf32_to_keysym(old[0])};
            }
            check(QStringLiteral("symbols of key %1 with %2").arg(key, 0, 16).arg(uint(modifiers), 0, 16), old == KWin::Xkb::keysymsFromQtKey(combination));
        }
    };
    for (uint32_t key = 0; key < 0x30000; ++key) {
        symbols(key);
    }
    for (uint32_t key = 0x01000000 - 16; key < 0x01030000; ++key) {
        symbols(key);
    }
    for (uint32_t key = 0x010ffff0; key < 0x01110000; ++key) {
        symbols(key);
    }
    printf("%d checks, %d differ\n", checks, differences);

    before.use(context, keymaps[1], table);
    after.use(context, keymaps[1], table);
    const auto type = [](auto &xkb) {
        return nanoseconds([&xkb] {
            xkb.updateKey(KEY_LEFTSHIFT, KeyboardKeyState::Pressed);
            xkb.updateKey(KEY_W, KeyboardKeyState::Pressed);
            keep(xkb.modifiersRelevantForGlobalShortcuts(KEY_W));
            xkb.updateKey(KEY_W, KeyboardKeyState::Released);
            xkb.updateKey(KEY_LEFTSHIFT, KeyboardKeyState::Released);
        });
    };
    printTimesHeader();
    printTimes("type a large W", type(before), type(after));
    const QKeyCombination key(Qt::ControlModifier, Qt::Key_LaunchF);
    printTimes("the symbols of a key", nanoseconds([&] {
        keep(Original::Xkb::keysymsFromQtKey(key));
    }), nanoseconds([&] {
        keep(KWin::Xkb::keysymsFromQtKey(key));
    }));
    return differences != 0;
}
