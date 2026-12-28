// The compositor as the random programs of requests.cpp see it: once as in KWin, once as ours.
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

// Something that a program can ask for something.
struct Object
{
    uint32_t id;
    const char *kind;
    int version;
};

struct Global
{
    uint32_t name;
    std::string kind;
    int version;
};

// What happens in the rest of the compositor meanwhile.
enum Act {
    Focus, // of the keyboard: a program and its surface, or 0
    Point, // the same with the pointer
    Click, // the number of the button, and whether it's pressed
    DragTo, // a program and its surface, or 0
    DragMotion,
    DragEnd,
    DragCancel,
    DragKeys, // Qt's modifiers in steps, and the one action that the source insists on or -1
    XwaylandCopies, // something of a program that has no Wayland; whether it's the clipboard, and which types
    XwaylandLeaves,
    Write, // what the input method has for the field, see World::write
    Assist, // what the input method hears, see World::assist
    Scale, // of a program's pixels: which program, and how big they are
    Present, // what this surface shows: a program and its surface, when, how often there is a new picture, and in which way
    Formats, // that the graphics cards know now
    Scanout, // that a screen shows directly: a program, its surface, and which formats or -1
    Cards, // a bit for each card that takes everything, or -1 for no card at all
    ScreenComes,
    ScreenGoes, // which one
    ScreenChanges, // which one, what of it, and three numbers for that
    Refuse, // the next configuration, for one of three reasons
    Hold, // the pointer on this surface: a program and its surface, and whether to hold it or let go
    Late, // the next commit of this surface waits
    Now, // it has waited long enough
    Configure, // one of the panels: which, and how big
    Close,
    Key, // a key, what happens to it, and how many are down already with Focus
    Modify, // the four numbers for shift and the like
    Repeat, // how often and after how long, or another layout if there is a third number
    Move, // the pointer to a place, and whether nobody moved the mouse for it
    Scroll, // whether it's to the side, how far, in which units, with what, and whether it's turned around
    Frame, // everything about the pointer, or about the fingers, is said
    Slip, // how far the mouse moved, with and without acceleration
    Gesture, // which one, what happens, fingers, distance and scale
    Finger, // what happens, which one, a place, a program and its surface
    Have, // which kind of input there is now, or no longer
    Pen, // which one, what happens, a place, a program and its surface
    Pad, // the same for the buttons beside a tablet
    Plug, // a tablet and its buttons, in or out
    Window, // what a window or popup is told: which one, what, and numbers for it
    Inhibit, // whether this surface's shortcuts may stay off
    Shrink, // the file with shared pictures
    Picture, // that a surface shows is read
    Task, // a window in the panel's list: what happens, which one, and numbers for it
    Desk, // the same for virtual desktops and what else the panel knows
    Decorate, // a surface: a program, the surface, and two numbers
    Show, // a screen: which one, what happens to it, and numbers for it
    Prefer, // what a surface is told about its screen: a program, the surface, what about it and a number
};

struct Side
{
    static constexpr int programs = 3;
    virtual ~Side() = default;
    // Ends this program and starts a new one in its place.
    virtual void start(int program) = 0;
    // Requests as they come from the program: the object, the number of the request and its size, and what goes with it.
    virtual void send(int program, const std::vector<uint32_t> &requests, int files) = 0;
    // Empty once the program is gone.
    virtual std::vector<Object> objects(int program) = 0;
    virtual void newBuffer(int program, uint32_t id, const Buffer &buffer) = 0;
    virtual void act(Act what, const double (&numbers)[6]) = 0;
    // What the rest of the compositor could look at now.
    virtual std::string look() = 0;
    virtual uint32_t serial() = 0;
    virtual void heard(QObject *from, int signal, void **values) = 0;

    // What went to the programs and which signals there were, in order.
    std::string told;
    uint32_t uuids = 0; // how many were made: they count up here
    std::vector<Global> globals;
    bool quiet = false;
};

// The one that is being asked something right now.
extern Side *current;

std::unique_ptr<Side> original();
std::unique_ptr<Side> ours();
