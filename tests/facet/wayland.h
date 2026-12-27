// The Wayland side of the compositor as wayland.cpp sees it: once as in KWin, once as ours.
#pragma once
#include <cstdint>
#include <memory>
#include <string>
#include <vector>

class QObject;

struct Buffer
{
    int width, height;
    bool alpha;
    uint32_t format; // of a video or something else from the graphics card, or 0
};

// What comes from the mouse, the keyboard, the fingers and whoever drags something.
struct Input
{
    enum Kind { Enter, Leave, Motion, Warp, Button, QtButton, Axis, Frame, Time, Focus, Key, Modifiers, Down, Move, Up, TouchFrame, Cancel, Drag, Target, DragMotion, Wish, CancelDrag } kind;
    uint32_t surface = 0;
    double x = 0, y = 0;
    int a = 0, b = 0, c = 0;
    bool on = false;
};

// One thing that somebody could notice.
struct Note
{
    const char *what;
    uint32_t id;
    double value;
    bool operator==(const Note &other) const { return id == other.id && (value == other.value || (value != value && other.value != other.value)); }
};

struct Side
{
    virtual ~Side() = default;
    // Forgets everything and starts again with a new client.
    virtual void start() = 0;
    // Requests as they come from the client: the object, the number of the request and its size, and what goes with it.
    virtual void send(const std::vector<uint32_t> &requests) = 0;
    virtual void newBuffer(uint32_t id, const Buffer &buffer) = 0;
    // The size of the program's pixels, for all of it or as this surface asked for it.
    virtual void setProgramScale(double scale) = 0;
    virtual void setSurfaceScale(uint32_t surface, double scale) = 0;
    // Its colors come from somewhere else.
    virtual void setColors(uint32_t surface, bool matrix, bool space) = 0;
    // The compositor's answers to a window, a popup or a picture in a picture, by their xdg_surface.
    virtual void configure(uint32_t window, double width, double height, uint32_t states) = 0;
    virtual void allow(uint32_t window, double width, double height, uint32_t capabilities) = 0;
    virtual void input(const Input &input) = 0;
    virtual void lookWindow(uint32_t window, double x, double y, double width, double height, std::vector<Note> &notes) = 0;
    // What the program that is dragged to gets to know about the thing, or 0.
    virtual uint32_t offer() = 0;
    virtual void lookSeat(std::vector<Note> &notes) = 0;
    virtual void look(uint32_t surface, double x, double y, std::vector<Note> &notes) = 0;
    virtual void heard(QObject *from, int signal, void **values) = 0;

    // What went to the client and which signals there were, in order.
    std::string told;
    bool quiet = false;
};

// The one that is being asked something right now.
extern Side *current;

std::unique_ptr<Side> original();
std::unique_ptr<Side> ours();
