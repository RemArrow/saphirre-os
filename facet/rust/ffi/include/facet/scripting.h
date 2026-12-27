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

extern "C" {
// said is no if the settings say nothing about the script. kind is its own word for what it's written in.
ScriptPlan facet_script_plan(Utf16 setting, bool said, bool byDefault, Utf16 kind, bool loaded);
bool facet_script_accepts(const WindowFilter &filter, const FilteredWindow &window);
// Where the picture of a window goes in an item. visible is the frame with its shadow.
RectF facet_script_thumbnail(const RectF &frame, const RectF &visible, const RectF &item);
// Takes over what only the object for all animations says, if there is one. Afterwards said has Shader if either has one.
ScriptedLack facet_script_complete(ScriptedAnimation &animation, const ScriptedAnimation *all);
}

}
