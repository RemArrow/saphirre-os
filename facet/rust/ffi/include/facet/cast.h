/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Recordings for other programs, as rust/ffi/src/cast.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"

#include <QPointF>
#include <QSize>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// What both sides agreed on, and what the next frame gets.
struct Cast;

// How the pixels of a buffer can be arranged in the memory of the graphics card, or none at all if data is null.
struct CastModifiers
{
    const uint64_t *data = nullptr;
    size_t len = 0;
};

// Something to try: whether a buffer like this works.
struct CastTry
{
    QSize size;
    uint32_t format; // the kernel's number, as everywhere unless it says otherwise
    CastModifiers modifiers;
};

struct CastBuffer
{
    int planes;
    QSize size;
    uint64_t modifier;
    bool timeline; // it can say when it is ready
};

// What the other side chose.
struct CastChoice
{
    QSize size;
    uint32_t format; // PipeWire's number
    uint32_t rate[2]; // the most frames in a second, as a fraction
};

struct CastOffer
{
    uint32_t format; // PipeWire's number
    uint32_t other; // another one that is as good, or 0
    QSize usual;
    QSize min;
    QSize max;
    CastModifiers modifiers; // empty for frames in the memory of the computer
    bool sure; // the other side can take it as it is, because it works
};

// What the buffers have to be like.
struct CastNeed
{
    bool onCard; // or in the memory of the computer
    bool timeline; // with two more blocks, to say when a frame is ready and when it was read
    int blocks;
    int stride; // only for the memory of the computer
    int size;
};

// The mouse pointer next to the picture. All sizes are pixels of the picture.
struct CastMark
{
    QPoint at;
    QPoint tip; // the part of the pointer that points
    bool isNew; // it needs a new picture
    QSize whole;
    QSize size; // as far as there is room for it
};

struct CastScreen
{
    Rect place;
    uint32_t refresh; // how often in 1000 seconds
    double scale;
};

struct CastBest
{
    uint32_t refresh;
    double scale;
};

extern "C" {
Cast *facet_cast_new(const QSize &size);
void facet_cast_free(Cast *cast);

// Chooses a format out of those that the graphics card can draw into. The modifiers are those for the format that the source
// has, and those for ARGB. Returns what to try, and what works.
CastTry facet_cast_choose(Cast &cast, uint32_t source, CastModifiers own, CastModifiers argb);
void facet_cast_set_on_card(Cast &cast, bool works);
// Everything to offer, the best first. Sure if the buffer that was tried should come before the rest, and follows if the
// source takes the size that the other side wants. Returns how many there are. Valid until something else changes.
size_t facet_cast_offers(const Cast &cast, bool sure, bool follows, CastOffer (&offers)[3]);

// The other side has chosen: first the size and the rate, then the modifiers.
void facet_cast_agree(Cast &cast, const CastChoice &choice);
// Whether it's time for buffers. Otherwise there is something to try first, and to offer again.
bool facet_cast_receive(Cast &cast, CastModifiers modifiers, CastTry &attempt);
// The buffer that worked, or null.
void facet_cast_tried(Cast &cast, const CastBuffer *buffer);
CastNeed facet_cast_need(const Cast &cast);
// The kernel's number for one of PipeWire's formats, or 0.
uint32_t facet_cast_format(uint32_t pipewire);
// The most frames in 1000 seconds.
uint32_t facet_cast_rate(const Cast &cast);
// Whether the source has another size now.
bool facet_cast_resize(Cast &cast, const QSize &size);

// Buffers have any number that no other one has.
void facet_cast_add_buffer(Cast &cast, uintptr_t buffer);
void facet_cast_remove_buffer(Cast &cast, uintptr_t buffer);
// The buffer gets a new picture. Returns how many frames old the one in it is, or 0 if there is none.
int facet_cast_draw(Cast &cast, uintptr_t buffer);

// What is new are bits: 1 for the picture, 2 for the mouse pointer.
// Whether it's only new if the pointer is in the picture.
bool facet_cast_depends_on_pointer(const Cast &cast, uint32_t news);
void facet_cast_add(Cast &cast, uint32_t news);
void facet_cast_forget(Cast &cast);
// Whether the next frame has a picture. If not, only the pointer has moved. The mode is one of ScreencastV1Interface's.
bool facet_cast_has_picture(const Cast &cast, uint32_t mode);
void facet_cast_pointer_changed(Cast &cast);
// The pointer goes next to the picture, or not if it's somewhere else.
void facet_cast_show_pointer(Cast &cast, bool there);
// Its picture can have as many pixels each way as there is room.
CastMark facet_cast_mark(Cast &cast, QPointF at, QPointF tip, QSizeF size, double scale, int room);
// Writes which parts of the picture are new into a list with so much room, with their size instead of the edges and an empty
// one at the end if there is room for it. More than most, or than there is room for, become one around all of them.
void facet_cast_news(const Rect *parts, size_t len, const Rect &around, size_t most, void *into, size_t room);

// The highest rate and scale of the screens below a part of the desktop.
CastBest facet_cast_best(const Rect &area, const CastScreen *screens, size_t len);
}

}
