/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What the search field finds, as rust/ffi/src/search.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"

namespace KWin::Facet
{
enum class SearchHow { Starts, Ends, Has };
enum class SearchAction { Activate, Close, Minimize, Maximize, FullScreen, Shade, KeepAbove, KeepBelow, GoToDesktop };

struct SearchWindow
{
    Utf16 title;
    Utf16 app;
    uint64_t desktops; // a bit for each one that it is on, of which there are at most 20
    uint32_t allows; // a bit for each action
};
struct SearchDesktop
{
    Utf16 name;
    uint32_t number;
};
struct RunnerSearch
{
    // In the language of whoever searches: activate, close, min, minimize, max, maximize, fullscreen, shade, keep above,
    // keep below, window, name, appname and desktop
    Utf16 words[14];
    const SearchWindow *windows;
    size_t windowsLen;
    const SearchDesktop *desktops;
    size_t desktopsLen;
    ptrdiff_t current; // the desktop where the user is, or -1
    // Whether a text has another one there, without a difference between small and capital letters. A text without data isn't
    // there, which is something else for Qt than an empty one.
    bool (*matches)(Utf16 text, SearchHow how, Utf16 part);
    uint32_t (*number)(Utf16 text);
};
struct SearchFound
{
    SearchAction action;
    bool isBest;
    size_t place; // of a window, or of a desktop if that is where to go
    double relevance;
};

extern "C" {
void facet_search(Utf16 term, const RunnerSearch &all, void *context, void (*found)(void *context, const SearchFound &found));
}
}
