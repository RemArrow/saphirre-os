// What both sides of the comparison for remote input share. See remote.cpp.
#pragma once
#include <QDeadlineTimer> // before compare.h, which has a function that is called like one of its types
#include "compare.h"
#include "deeds.h"

#include <QPoint>
#include <QRect>
#include <QSet>

#include <chrono>
#include <deque>
#include <functional>
#include <memory>

#include <libeis.h>

// The made-up libei. Everything stays until the end of a round.
struct eis_client
{
    int id;
    eis *context;
    QByteArray name;
    bool sender, connected = false;
    void *data = nullptr;
    eis_seat *seat = nullptr;
    bool over = false; // has said so
};
struct eis_seat
{
    int id;
    eis_client *client;
    void *data = nullptr;
    std::vector<eis_device *> devices;
};
struct eis_device
{
    int id;
    eis_seat *seat;
    QByteArray name;
    uint32_t can = 0;
    void *data = nullptr;
    bool removed = false, closed = false; // by us and by the client
};
struct eis_event
{
    eis_event_type type;
    eis_client *client = nullptr;
    eis_device *device = nullptr;
    double x = 0, y = 0;
    uint32_t code = 0;
    bool on = false, other = false;
    QByteArray text;
};
struct eis
{
    int id;
    int file = -1;
    std::vector<eis_client *> clients;
    std::deque<eis_event *> events;
    bool gone = false;
};

struct Screen
{
    QRect place;
    double scale;
    QString name;
};
struct World
{
    std::vector<Screen> screens;
    QString caller;
    QByteArray keymap;
    uint32_t depressed, latched, locked, layout;
    std::vector<uint32_t> others; // keys that are down on all keyboards together
    bool scratchWorks;
    int escape; // the key that ends a capture, or none
    std::deque<eis> contexts;
    std::deque<eis_client> clients;
    std::deque<eis_seat> seats;
    std::deque<eis_device> devices;
    std::deque<eis_event> events;
    int things; // counts regions, keymaps and touches
    std::function<void()> ending; // a capture is about to end, only for the original
};
inline World world;

// Times are never the same. What is not from right now is a different number than any of these.
inline bool isNow(std::chrono::microseconds time)
{
    const auto now = std::chrono::steady_clock::now().time_since_epoch();
    return time <= now && time > now - std::chrono::seconds(10);
}

enum class Input {
    Motion,
    Button,
    Frame,
    Axis,
    Key,
    TouchDown,
    TouchMotion,
    TouchUp,
    TouchCancel,
    TouchFrame,
    Gesture,
};
struct InputEvent
{
    Input what;
    QPointF position, delta;
    double distance;
    int clicks, code, state, modifiers, id;
    bool horizontal;
    std::chrono::microseconds time;
};

struct Side
{
    virtual ~Side() = default;
    virtual void begin() = 0;
    virtual void end() = 0;
    virtual void process(eis *context) = 0; // something came in through libei
    // Remote control
    virtual int connect(int capabilities) = 0;
    virtual void disconnect(int cookie) = 0;
    virtual void screens() = 0;
    virtual void timeOut(int device) = 0;
    // Capture
    virtual void addCapture(uint capabilities) = 0;
    virtual size_t captures() = 0;
    virtual void removeCapture(size_t which) = 0;
    virtual void connectCapture(size_t which) = 0;
    virtual void enable(size_t which, const std::vector<std::array<int, 5>> &lines) = 0;
    virtual void disable(size_t which) = 0;
    virtual void release(size_t which, QPointF to, bool apply) = 0;
    virtual void input(const InputEvent &event) = 0;
    // Both
    virtual void gone(const QString &service) = 0;
    virtual void keymap() = 0;
    virtual void modifiers() = 0;
};
std::unique_ptr<Side> makeBefore();
std::unique_ptr<Side> makeAfter();
