// What both sides of the comparison for recordings share. See cast.cpp.
#pragma once
#include <QDeadlineTimer> // before compare.h, which has a function that is called like one of its types
#include "compare.h"
#include "deeds.h"

#include <QImage>
#include <QPointF>
#include <QSize>

#include <pipewire/pipewire.h>

struct Screen
{
    QRect place;
    uint32_t refresh;
    double scale;
};

// What the made-up world is like at the moment
struct World
{
    bool context, current, core, connects;
    int stubborn; // one in so many buffers doesn't work
    bool timelines, nvidia, software;
    uint refresh;
    quint32 format;
    std::vector<std::pair<quint32, std::vector<quint64>>> formats;
    QSize size;
    double scale;
    bool follows;
    bool pointer, pointerThere;
    QPointF pointerAt, tip, origin;
    QSizeF pointerSize;
    QImage image;
    std::vector<Screen> screens;
    bool armed;
};
inline World world;

// The made-up PipeWire
struct pw_stream
{
    const pw_stream_events *events = nullptr;
    void *data = nullptr;
    pw_stream_state state = PW_STREAM_STATE_UNCONNECTED;
    const char *error = nullptr;
    std::vector<struct Buffer *> buffers, free;
};
inline pw_stream *theStream = nullptr;

enum class Deal {
    Vblank,
    Frame,
    PointerMoved,
    PointerChanged,
    SourceClosed,
    CoreFailed,
    CardGone,
    OtherCardGone,
    Close,
};

struct Side
{
    virtual ~Side() = default;
    virtual void begin(int mode) = 0;
    virtual bool alive() = 0;
    virtual void act(Deal deal, qint64 time) = 0;
    virtual void end() = 0;
    // The highest rate and scale below a part of the desktop
    virtual std::pair<uint, double> best(const QRect &area) = 0;
};
std::unique_ptr<Side> makeBefore();
std::unique_ptr<Side> makeAfter();
