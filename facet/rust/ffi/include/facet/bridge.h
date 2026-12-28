/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Between X and Wayland, as rust/ffi/src/bridge.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Things to do one after the other.
template<typename T>
struct Steps
{
    uint32_t count;
    T all[4];
    const T *begin() const
    {
        return all;
    }
    const T *end() const
    {
        return all + count;
    }
};

// X's names for types of data that are called something else in Wayland, and those of an atom, or null.
struct TypeNames
{
    uint32_t utf8;
    uint32_t text;
    uint32_t uris;
    uint32_t mozUrl;
    uint32_t netscapeUrl;
};

struct TypesOf
{
    const char *all[2];
    bool isOwn; // the atom's own name is the type
};

// Data of a Wayland program on its way to an X window. If it comes in parts, the window is told to expect a little more than
// what one part has, as the specification asks for.
static constexpr uint32_t OutgoingAnnounced = 64 * 1024;

enum class OutgoingStep : uint32_t {
    Send, // the oldest chunk
    Announce, // that parts come
    Notify, // that the property is there
    Pause, // reading
    Resume,
    StopReading,
    SendEnd, // an empty part
    End,
};

struct Outgoing;

// Data of an X window on its way to a Wayland program.
enum class IncomingNext : uint32_t {
    Nothing,
    Take, // the property, and delete it
    Look, // at the property
    Write, // what is left of it
    WriteLater, // when there is space
    Ask, // for the next part, by deleting the property
    End,
    Refused, // the end too
    TooLate, // the end too
};

struct Incoming
{
    size_t length = 0;
    size_t written = 0;
    bool answered = false;
    bool parts = false;
};

// Something from a Wayland program is dragged over an X window. The actions are bits, as DnDAction has them.
static constexpr uint32_t DragVersion = 5;
static constexpr size_t DragTypesInMessage = 3;

struct DragNames
{
    uint32_t enter;
    uint32_t position;
    uint32_t status;
    uint32_t leave;
    uint32_t drop;
    uint32_t finished;
    uint32_t copy;
    uint32_t move;
};

struct VisitStep
{
    enum class Kind : uint32_t {
        Send, // a message of the type `what` to the window. The numbers come after our own window.
        Here, // tell the window where the pointer is
        Kept, // tell it the position that it did not get before
        Action, // tell the source what will happen
        Received, // tell the source that the window has everything
        Refused, // tell the source that nobody takes it here
        Lost, // tell the source that the window is gone with what was dropped on it
        Finish, // nothing comes after this
    } kind;
    uint32_t what;
    uint32_t numbers[4];
};

struct Visit
{
    uint32_t version = 0;
    uint32_t supported = 0;
    uint32_t preferred = 0;
    uint32_t proposed = 0;
    int32_t kept[2] = {};
    bool keeps = false;
    bool unanswered = false;
    bool accepts = false;
    bool entered = false;
    bool dropWanted = false;
    bool dropped = false;
    bool finished = false;
};

// Something from an X program is dragged over a Wayland window, with a window of ours in its place.
struct Proxy
{
    uint32_t source = 0;
    uint32_t version = 0;
    uint32_t action = 0;
    uint32_t atom = 0;
    bool entered = false;
    bool dropped = false;
    bool finished = false;
};

struct ProxyHeard
{
    enum class News : uint32_t {
        Foreign, // no message of a drag
        Nothing,
        Entered,
        Moved, // the program waits for an answer
        Wants, // the same, and the source has to hear of a new action before
        Finished,
    } news;
    bool isTimed;
    uint32_t time;
};

enum class DragClose : uint32_t {
    Wait,
    End,
    TellAndEnd,
};

// Which keys and buttons X programs hear while a Wayland window has the keyboard.
struct Hearing;

// So many types are read from an X program. Each one costs a question to the X server.
static constexpr uint32_t SelectionMostTypes = 4096;

// Who has a selection of X's, and since when.
struct SelectionState
{
    uint32_t window = 0; // ours
    uint32_t owner = 0;
    uint32_t since = 0;
    uint32_t asked = 0;
    bool asking = false;
};

enum class SelectionNews : uint32_t {
    Nothing,
    Claimed, // by an X window
    Disowned,
};

struct SelectionSpecial
{
    uint32_t targets;
    uint32_t multiple;
    uint32_t timestamp;
    uint32_t saveTargets;
    uint32_t deleteAtom;
};

enum class SelectionReply : uint32_t {
    No,
    Yes,
    Targets,
    Timestamp,
    Data,
};

// What X programs may read now.
enum class SelectionOffer : uint32_t {
    Keep, // the same as before
    Nothing,
    Current,
};

// What is wrong with the directory of the X servers' sockets.
enum class SocketDirectory : uint32_t {
    Fine,
    NoDirectory,
    Foreign,
    NotSticky,
};

extern "C" {

TypesOf facet_types_of(const TypeNames &names, uint32_t atom);
// Whether there is an atom for the type. Otherwise it is the one with the name of the type.
bool facet_type_atom(const TypeNames &names, Utf16 type, uint32_t &atom);

Outgoing *facet_outgoing_new();
void facet_outgoing_free(Outgoing *it);
// Where the next bytes belong. There is always space.
char *facet_outgoing_space(Outgoing &it, size_t &size);
// After reading `got` bytes into it, or -1.
Steps<OutgoingStep> facet_outgoing_read(Outgoing &it, ptrdiff_t got);
// The window took the last part.
Steps<OutgoingStep> facet_outgoing_taken(Outgoing &it);
// What to send. It stays until more is read.
const char *facet_outgoing_oldest(Outgoing &it, uint32_t &size);

IncomingNext facet_incoming_answer(Incoming &it, bool has, bool targets);
IncomingNext facet_incoming_changed(const Incoming &it);
IncomingNext facet_incoming_arrived(Incoming &it, size_t length, bool parts, bool first);
IncomingNext facet_incoming_wrote(Incoming &it, ptrdiff_t length);

// Whether the window can be visited.
bool facet_visit_meet(Visit &it, bool has, uint32_t version);
Steps<VisitStep> facet_visit_offer(Visit &it, uint32_t supported);
// The types' atoms, those without one too.
Steps<VisitStep> facet_visit_enter(Visit &it, const DragNames &names, const uint32_t *types, size_t count);
Steps<VisitStep> facet_visit_moved(Visit &it, const DragNames &names, int16_t x, int16_t y);
Steps<VisitStep> facet_visit_answered(Visit &it, const DragNames &names, bool accepts, uint32_t wish);
Steps<VisitStep> facet_visit_done(Visit &it);
// The window does not exist any more.
Steps<VisitStep> facet_visit_gone(Visit &it);
Steps<VisitStep> facet_visit_leave(Visit &it, const DragNames &names);
Steps<VisitStep> facet_visit_drop(Visit &it, const DragNames &names);

// A message for our window. There may be no window below it any more.
ProxyHeard facet_proxy_hear(Proxy &it, const DragNames &names, uint32_t type, const uint32_t (&numbers)[5], bool there);
// The numbers of an answer after our window, if the window below has chosen that action.
void facet_proxy_status(const Proxy &it, uint32_t chosen, uint32_t (&to)[4]);
void facet_proxy_end(const Proxy &it, uint32_t chosen, uint32_t (&to)[4]);
// Whether a drag is over that was dropped or cancelled. The program may be gone.
DragClose facet_drag_close(const Proxy *visit, bool cancelled, bool received, bool gone);

SelectionNews facet_selection_owned(SelectionState &it, uint32_t owner, uint32_t since);
// A Wayland program has it now, or none. Whether another window has to own it in X, from when on.
bool facet_selection_give(SelectionState &it, bool any, uint32_t &owner, uint32_t &time);
void facet_selection_ask(SelectionState &it);
bool facet_selection_is_answer(const SelectionState &it, uint32_t time);
bool facet_selection_is_no_type(const SelectionSpecial &special, uint32_t atom);
SelectionReply facet_selection_reply(uint32_t target, const SelectionSpecial &special, bool xActive, bool hasSource);
SelectionOffer facet_selection_offer(bool any, bool ours, bool xActive, bool isNew);

Hearing *facet_hearing_new();
void facet_hearing_free(Hearing *it);
void facet_hearing_choose(Hearing &it, uint32_t mode, bool mouse);
// Whether X programs have to hear a key, a change of the modifiers or a button from us. An X window may hear a key anyway.
bool facet_hearing_key(Hearing &it, bool down, uint32_t code, uint32_t key, uint32_t modifiers, bool anyway);
bool facet_hearing_modifiers(Hearing &it, const uint32_t (&now)[4]);
bool facet_hearing_button(const Hearing &it, uint32_t button);
// An X window gets the keyboard. Says the keys that have to go up before.
void facet_hearing_stop(Hearing &it, void (*up)(uint32_t code));

// Counts a crash.
bool facet_xwayland_starts_again(bool restart, int &crashes, int most);
void facet_xwayland_lock_text(int64_t process, char (&to)[11]);
SocketDirectory facet_xwayland_directory(uint32_t mode, uint32_t owner, uint32_t us);
// How many bytes there are. They are written if there is space.
size_t facet_xwayland_authority(const int *displays, size_t count, const char *host, size_t length, const uint8_t (&secret)[16], char *to, size_t space);
}

}
