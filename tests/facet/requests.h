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
    std::vector<Global> globals;
    bool quiet = false;
};

// The one that is being asked something right now.
extern Side *current;

std::unique_ptr<Side> original();
std::unique_ptr<Side> ours();
