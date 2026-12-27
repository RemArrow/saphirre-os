/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The on-screen keyboard, tablet mode and idle time, as rust/ffi/src/method.rs offers them. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/text.h"
#include <cstddef>
#include <cstdint>
#include <utility>

namespace KWin::Facet
{

// Which ways to a text field are open: version 2 or 3 of the protocol, or the one for our own windows.
struct TextFields
{
    bool v2;
    bool v3;
    bool internal;
};

struct TextFocus
{
    bool supports; // the program could have text fields for the keyboard
    bool active; // one of them has the focus
};

// What has changed for the keyboard's program.
enum class TextUpdate : uint8_t {
    Adopt, // it gets to know everything about the text field
    Surrounding,
    Content,
};

// What it is told, and from which of the fields.
enum class TextMessage : uint8_t {
    End,
    Surrounding2, Surrounding3, SurroundingInternal, NoSurrounding,
    Language2, Content2, Content3,
    Latin, // plain letters
    Commit, // with the next serial number
};

struct TextMessages
{
    TextMessage order[4];
};

// What a text field is told.
enum class TextAction : uint8_t {
    End,
    Commit2, Cursor2, Clear2,
    Clear3, Commit3, Done3,
    ClearInternal, CommitInternal,
    Keys, // there is no field, so whoever has the focus gets the text as key presses
    Preedit2, Preedit3, PreeditInternal,
    Delete2, Delete3, DeleteInternal,
};

struct TextChanges
{
    TextAction order[4];
    uint32_t first; // the selection, or how much to delete before the cursor
    uint32_t last; // its end, or how much to delete after the cursor
};

struct TextStyle
{
    uint32_t hint; // for version 3, or 0
    uint32_t end;
    bool highlight; // may count as a selection later
};

using TextRange = std::pair<uint32_t, uint32_t>;
static_assert(sizeof(TextRange) == 8 && alignof(TextRange) == 4 && offsetof(TextRange, second) == 4);

// Where a key goes that the keyboard's program sends as a symbol.
enum class SymbolTarget : uint8_t {
    Nowhere,
    Press, Release, // version 2 has messages for this
    Effects,
    Window, // a press and a release for the one with the focus
};

// The window of the keyboard's program. The numbers from 0 are InputPanelV1Window's.
enum class KeyboardPanel : int32_t {
    Missing = -1,
    New,
    Keyboard,
    Suggestions,
};

struct KeyboardRoom
{
    bool visible; // what others are told
    bool taken; // windows make room for it
    bool docked; // it has a place at the edge of the screen, even while it's hidden
};

enum class FieldReaction : uint8_t {
    Nothing,
    Adopt,
    Reset,
};

struct TabletDevice
{
    bool touch;
    bool pointer;
    bool real; // not one that a program or a test pretends to have
    bool ignored; // by udev's rules
};

struct TabletGuess
{
    bool available;
    bool tablet;
};

enum class IdleEvent : uint8_t {
    Timeout,
    Activity,
    Inhibit,
    Release,
};

enum class IdleTimer : uint8_t {
    Keep,
    Restart,
    Stop,
};

struct IdleStep
{
    IdleTimer timer;
    bool notify; // it's idle now, or not any more
};

// What a window does to the time that passes without input.
enum class IdleWish : uint8_t {
    Ignore, // it has no say
    Nothing,
    Awake,
};

extern "C" {
TextFocus facet_fields_focus(TextFields fields, bool supports2, bool supports3);
TextMessages facet_fields_update(TextFields fields, TextUpdate what);
RectF facet_fields_cursor(TextFields fields, const RectF &v2, const RectF &v3, const RectF &window);
TextStyle facet_fields_style(TextFields fields, uint32_t index, uint32_t length, uint32_t style);
TextChanges facet_fields_commit(TextFields fields);
TextChanges facet_fields_delete(TextFields fields, int32_t index, uint32_t length);
// Puts the ranges in order.
TextChanges facet_fields_preedit(TextFields fields, int32_t cursor, bool empty, TextRange *ranges, size_t count);

SymbolTarget facet_method_symbol(int32_t state, bool v2, bool effects);
int32_t facet_method_repeat(int32_t rate, bool focused, bool byUs);
// Whether the keyboard comes up by itself, by the setting and what was used last.
bool facet_method_automatic(int32_t setting, bool touch, bool pen);
// What follows when a field of version 2 says that it has changed.
FieldReaction facet_method_changed(uint32_t reason);
bool facet_method_wanted(KeyboardPanel panel, bool allowed, bool requested);
KeyboardRoom facet_method_room(KeyboardPanel panel, bool shown, bool ready);
// The part of a window below the keyboard, counted from the window's corner.
RectF facet_method_covered(const RectF &window, const RectF &panel, const RectF &buffer);
// After so many milliseconds without a crash they are forgotten.
int32_t facet_method_quiet();
// Counts a crash and says whether to start the keyboard's program again.
bool facet_method_restart(uint32_t &crashes);

// Whether it takes another guess when a device comes or goes.
bool facet_tablet_matters(bool hasSwitch, bool touch, bool pointer);
TabletGuess facet_tablet_guess(const TabletDevice *devices, size_t count);
// The setting as a number of TabletModeManager::ConfiguredMode.
int32_t facet_tablet_read(Utf16 setting);
bool facet_tablet_effective(int32_t mode, bool tablet);

IdleStep facet_idle_step(IdleEvent event, bool ignores, bool &inhibited, bool &idle);
IdleWish facet_idle_wish(bool internal, bool unmanaged, bool seen, bool awake);
}

}
