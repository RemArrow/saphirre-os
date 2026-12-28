// Input devices that only write down what they say, and a keyboard, for tests/facet/rebinds.cpp and tests/facet/gamepad.cpp.
#pragma once
#include <QtGui>
#include <functional>
#include <map>
#include <optional>

#include "facet/keys.h"

using namespace std::chrono_literals;

// What the compositor is told, and what it says itself
static std::vector<double> notes;
static std::function<bool()> again; // the filter sees what it has sent
static uint seed;

// What is down, as everybody else sees it: keys, buttons, and those of pens
using Down = std::map<std::pair<int, uint32_t>, int>;
static Down *down;
static bool onlyChanges = false; // nobody hears of a key that was already up or down
static bool counted = false; // several can hold the same one, and it's up when all have let go
static uint32_t firstKey = 1;
static long held(const Down &of) { return std::ranges::count_if(of, [](const auto &one) { return one.second > 0; }); }

namespace KWin
{
enum class KeyboardKeyState { Released, Pressed, Repeated };
enum class PointerButtonState { Released, Pressed };
enum class PointerAxis { Vertical, Horizontal };
enum class PointerAxisSource { Unknown, Wheel };
struct InputDeviceTabletTool : QObject
{
    int number = 0;
};
struct InputDevice
{
    virtual ~InputDevice() = default;
    virtual QString name() const = 0;
    virtual void setEnabled(bool) { }
#define QUESTION(name) virtual bool name() const { return false; }
    QUESTION(isEnabled) QUESTION(isKeyboard) QUESTION(isPointer) QUESTION(isTouchpad) QUESTION(isTouch)
    QUESTION(isTabletTool) QUESTION(isTabletPad) QUESTION(isTabletModeSwitch) QUESTION(isLidSwitch)

    static void note(std::initializer_list<double> what, std::chrono::microseconds time = 0us)
    {
        notes.insert(notes.end(), what);
        const bool taken = again();
        notes.insert(notes.end(), {double(time.count()), double(taken)});
    }
    static bool changes(int kind, uint32_t code, bool pressed)
    {
        if (!down) {
            return true;
        }
        int &times = (*down)[{kind, code}];
        const int before = std::exchange(times, pressed ? (counted ? times + 1 : 1) : counted ? std::max(times - 1, 0) : 0);
        return !onlyChanges || (before > 0) != (times > 0);
    }
    void keyChanged(uint32_t code, KeyboardKeyState state, std::chrono::microseconds time, InputDevice *)
    {
        if (changes(1, code, state != KeyboardKeyState::Released)) {
            note({1, double(code), double(state)}, time);
        }
    }
    void pointerButtonChanged(quint32 button, PointerButtonState state, std::chrono::microseconds time, InputDevice *)
    {
        if (changes(2, button, state == PointerButtonState::Pressed)) {
            note({2, double(button), double(state)}, time);
        }
    }
    void pointerMotionAbsolute(const QPointF &to, std::chrono::microseconds time, InputDevice *) { note({3, to.x(), to.y()}, time); }
    void pointerMotion(const QPointF &by, const QPointF &raw, std::chrono::microseconds, InputDevice *) { note({7, by.x(), by.y(), raw.x(), raw.y()}); }
    void pointerFrame(InputDevice *) { note({4}); }
    void tabletToolButtonEvent(quint32 button, bool pressed, InputDeviceTabletTool *tool, std::chrono::microseconds time, InputDevice *)
    {
        changes(5 + (tool ? tool->number : 0), button, pressed);
        note({5, double(button), double(pressed), double(tool != nullptr)}, time);
    }
    void pointerAxisChanged(PointerAxis axis, double delta, double v120, PointerAxisSource source, bool inverted, bool, std::chrono::microseconds time, InputDevice *)
    {
        note({6, double(axis), delta, v120, double(source), double(inverted)}, time);
    }
};
struct Xkb
{
    struct KeyCode { uint32_t keyCode, level; };
    static QList<uint32_t> keysymsFromQtKey(QKeyCombination key)
    {
        uint32_t symbols[Facet::mostSymbols] = {};
        const size_t count = Facet::facet_key_symbols(key.key(), key.keyboardModifiers() & Qt::KeypadModifier, key.keyboardModifiers() & Qt::ShiftModifier, symbols);
        return QList<uint32_t>(symbols, symbols + count);
    }
    // A keyboard that has most of them
    std::optional<KeyCode> keycodeFromKeysym(uint32_t symbol)
    {
        const size_t dice = qHash(symbol, seed);
        return dice % 4 ? std::optional(KeyCode{uint32_t(firstKey + dice / 4 % 200), uint32_t(dice / 1000 % 3)}) : std::nullopt;
    }
    Xkb *xkb() { return this; }
};
}
