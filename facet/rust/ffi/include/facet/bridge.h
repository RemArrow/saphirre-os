/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Between X and Wayland, as rust/ffi/src/bridge.rs offers it. Both files must say the same.
*/
#pragma once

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

// Data of a Wayland program on its way to an X window. It is read and sent in chunks of this size.
static constexpr size_t OutgoingChunk = 63 * 1024;
static constexpr uint32_t OutgoingAnnounced = 1024 + OutgoingChunk;

enum class OutgoingStep : uint32_t {
    Send, // the oldest chunk
    Announce, // that parts come
    Notify, // that the property is there
    StopReading,
    SendEnd, // an empty part
    End,
};

struct Outgoing
{
    bool parts = false;
    bool untaken = false;
};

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

struct VisitStep
{
    enum class Kind : uint32_t {
        Here, // tell the window where the pointer is
        Kept, // tell it the position that it did not get before
        Action, // tell the source what will happen
        Leave,
        Drop,
        Received, // tell the source that the window has everything
        Finish, // nothing comes after this
    } kind;
    uint32_t action;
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

struct ProxyAnswer
{
    bool accepted;
    uint32_t atom;
};

enum class DragClose : uint32_t {
    Wait,
    End,
    TellAndEnd,
};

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

// After reading `got` bytes, or -1. The newest chunk has `filled` bytes now.
Steps<OutgoingStep> facet_outgoing_read(Outgoing &it, ptrdiff_t got, size_t filled);
// The window took the last part. More may come out of the pipe, and a chunk may wait.
Steps<OutgoingStep> facet_outgoing_taken(Outgoing &it, bool reading, bool waiting);

IncomingNext facet_incoming_answer(Incoming &it, bool has, bool targets);
IncomingNext facet_incoming_changed(const Incoming &it);
IncomingNext facet_incoming_arrived(Incoming &it, size_t length, bool parts, bool first);
IncomingNext facet_incoming_wrote(Incoming &it, ptrdiff_t length);

// Whether the window can be visited.
bool facet_visit_meet(Visit &it, bool has, uint32_t version);
Steps<VisitStep> facet_visit_offer(Visit &it, uint32_t supported);
// Whether the position can be sent now.
bool facet_visit_moved(Visit &it, int32_t x, int32_t y);
Steps<VisitStep> facet_visit_answered(Visit &it, bool accepts, uint32_t wish);
Steps<VisitStep> facet_visit_done(Visit &it);
Steps<VisitStep> facet_visit_leave(Visit &it);
Steps<VisitStep> facet_visit_drop(Visit &it);
// Numbers of the messages for entering and for a position.
uint32_t facet_visit_greeting(uint32_t version, size_t types);
uint32_t facet_visit_packed(int16_t x, int16_t y);

// Whether it is new that the drag is here.
bool facet_proxy_enter(Proxy &it, uint32_t source, uint32_t second);
// Whether the source has to hear of a new action.
bool facet_proxy_moved(Proxy &it, uint32_t source, bool there, uint32_t wish, uint32_t atom, uint32_t copy);
void facet_proxy_finish(Proxy &it, uint32_t source, bool dropped);
ProxyAnswer facet_proxy_status(const Proxy &it, uint32_t chosen);
ProxyAnswer facet_proxy_end(const Proxy &it, uint32_t chosen);
// Whether a drag is over that was dropped or cancelled.
DragClose facet_drag_close(const Proxy *visit, bool cancelled, bool received);

SelectionNews facet_selection_owned(SelectionState &it, uint32_t owner, uint32_t since);
void facet_selection_ask(SelectionState &it);
bool facet_selection_is_answer(const SelectionState &it, uint32_t time);
bool facet_selection_is_no_type(const SelectionSpecial &special, uint32_t atom);
SelectionReply facet_selection_reply(uint32_t target, const SelectionSpecial &special, bool xActive, bool hasSource);
SelectionOffer facet_selection_offer(bool any, bool ours, bool xActive, bool isNew);

bool facet_xwayland_may_hear(uint32_t mode, uint32_t key, uint32_t modifiers);
// Counts a crash.
bool facet_xwayland_starts_again(bool restart, int &crashes, int most);
void facet_xwayland_lock_text(int64_t process, char (&to)[11]);
SocketDirectory facet_xwayland_directory(uint32_t mode, uint32_t owner, uint32_t us);
// How many bytes there are. They are written if there is space.
size_t facet_xwayland_authority(const int *displays, size_t count, const char *host, size_t length, const uint8_t (&secret)[16], char *to, size_t space);
}

}
