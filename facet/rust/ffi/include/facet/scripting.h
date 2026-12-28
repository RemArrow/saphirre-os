/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What is decided for scripts, as rust/ffi/src/scripting.rs offers it. Both files must say the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/text.h"

#include <cstdint>

namespace KWin::Facet
{

// What happens to an installed script when the settings are read.
enum class ScriptPlan : uint8_t {
    Nothing,
    Unload,
    JavaScript,
    Qml,
};

// What a script asks for in its list of windows, and how a window fits. It's everywhere if nobody asks for a place.
struct WindowFilter
{
    uint32_t kinds; // as in WindowFilterModel::WindowType
    bool hasKinds;
    bool hasText;
    bool minimized;
};
struct FilteredWindow
{
    int kind; // as in KWin::WindowType
    bool client;
    bool onActivity;
    bool onDesktop;
    bool onScreen;
    bool hasText;
    bool minimized;
};

// An animation of a scripted effect, and what is missing for one that can end.
struct ScriptedAnimation
{
    // Bits for what the script says
    enum : uint32_t {
        Attribute = 1,
        Curve = 2,
        Delay = 4,
        Duration = 8,
        FullScreen = 16,
        KeepAlive = 32,
        Shader = 64,
    };
    uint32_t said = 0;
    int attribute = -1;
    int curve = 0;
    int delay = 0;
    uint32_t duration = 0;
    uint32_t shader = 0;
    bool fullScreen = false;
    bool keepAlive = true;
};
enum class ScriptedLack : uint8_t {
    Nothing,
    Attribute,
    Duration,
};

// A script wants to hear when the pointer or a finger comes to an edge of the screen.
struct EdgeWish
{
    bool callable; // there is something to call
    bool touch;
    bool known; // the script has this edge already
    bool effect;
};
enum class EdgeAnswer : uint8_t {
    Refused,
    NotCallable, // refused, and the script hears why
    Another, // one more thing to call for an edge that it has already
    First, // the edge has to be reserved for the script first
};

// What a ScreenEdgeHandler has reserved.
enum class EdgeHold : uint8_t {
    Nothing,
    Pointer,
    Touch,
};

// How much has been read of the menus of a script.
struct MenuReading
{
    uint32_t entries = 0;
    bool isOver = false; // something was too deep or too much, and the rest isn't read
};

extern "C" {
// said is no if the settings say nothing about the script. kind is its own word for what it's written in.
ScriptPlan facet_script_plan(Utf16 setting, bool said, bool byDefault, Utf16 kind, bool loaded);
bool facet_script_accepts(const WindowFilter &filter, const FilteredWindow &window);
// Where the picture of a window goes in an item. visible is the frame with its shadow.
RectF facet_script_thumbnail(const RectF &frame, const RectF &visible, const RectF &item);
// Takes over what only the object for all animations says, if there is one. Afterwards said has Shader if either has one.
ScriptedLack facet_script_complete(ScriptedAnimation &animation, const ScriptedAnimation *all);
EdgeAnswer facet_script_edge(const EdgeWish &wish);
// Edge and mode are numbers that a script has written there, and need not stand for anything.
EdgeHold facet_script_hold(bool enabled, int edge, int mode);
// Whether one more entry is read, below so many menus. A menu can contain itself.
bool facet_script_reads_menu(MenuReading &reading, uint32_t depth);
}

}
