// What bridge.cpp and its two sides share: the made-up X server, and what can happen.
#pragma once
#include "deeds.h"

#include <QtCore>
#include <xcb/xcb.h>

struct XProperty
{
    xcb_atom_t type;
    int format;
    QByteArray value;
};
// A question for a selection that nobody has answered yet.
struct XQuestion
{
    xcb_window_t window;
    xcb_atom_t selection, target;
    xcb_timestamp_t time;
};
struct XServer
{
    xcb_window_t next = 0x500;
    std::map<std::pair<xcb_window_t, xcb_atom_t>, XProperty> properties;
    std::vector<XQuestion> questions;
    std::vector<std::pair<xcb_window_t, bool>> windows; // ours, and whether they are shown
};
inline XServer server;

// Windows of X programs, then their questions for a selection
constexpr xcb_window_t FIRST = 0x100;
constexpr int XWINDOWS = 3, WINDOWS = 5;

struct Action
{
    enum Kind {
        Activate, Select, Owned, Ask, Answer, Changed, Ready, Produce, Fetch, Consume, Time, StartDrag, Over, Move, Drop, EndDrag, Status, StartXDrag, DragTo, Message, Source, Offer, Forget, KINDS,
    } kind;
    std::array<int, 6> numbers;
    double x, y;
    QStringList types;
    QByteArray data;
};

struct Side
{
    virtual ~Side() = default;
    virtual void begin(double scale) = 0;
    virtual void act(const Action &action) = 0;
    virtual void end() = 0;
    // Only for the keys that X programs may hear, and for crashes of Xwayland
    virtual void mode(int mode, bool mouse) = 0;
    virtual void key(quint32 key, quint32 code, int state, int modifiers, const std::array<quint32, 4> &held, int focus) = 0;
    virtual void button(int button, int focus) = 0;
    virtual void crash(int policy, int most) = 0;
    virtual void files(const QList<int> &displays, int closing) = 0;
    virtual QStringList types(xcb_atom_t atom) = 0;
    virtual xcb_atom_t atom(const QString &type) = 0;
    // What the original gets wrong, one thing after the other. Answers which one went wrong, or nothing. Only ours can do this.
    virtual QString mistakes() = 0;
};
std::unique_ptr<Side> makeBefore();
std::unique_ptr<Side> makeAfter();
