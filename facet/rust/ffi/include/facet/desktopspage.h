/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The page for virtual desktops, as rust/ffi/src/desktopspage.rs offers it. Both files must say the same. What happens is
    in rust/pages/src/desktops.rs.
*/
#pragma once

#include "facet/text.h"

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

struct Desktops; // on the page, and those of the running window manager

// Stays valid until the desktops change.
struct NamedDesktop
{
    Utf16 id;
    Utf16 name;
};

struct DesktopsNews
{
    enum Kind : int32_t {
        ResetBegins,
        ResetEnds,
        Added,
        Removed,
        Changed,
        Rows,
        Count,
        Ready,
        UserModified,
        ServerModified,
        Failed,
        Call,
    };
    enum Part : int32_t {
        Name,
        Id,
        Row,
    };
    enum Calls : int32_t {
        Create, // one at this place, with the name of the one that is there
        Remove, // the one at this place in the window manager
        Rename, // the one with this number among the names
        SetRows,
    };
    Kind kind;
    int32_t what; // for changes a part, for calls which one, and for failures whether something was being saved
    ptrdiff_t place; // -1 for all
};

extern "C" {
Desktops *facet_desktopspage_new();
void facet_desktopspage_free(Desktops *desktops);
// What the page has to do after any of the functions further below, one after the other
bool facet_desktopspage_next(Desktops *desktops, DesktopsNews *to);

size_t facet_desktopspage_len(const Desktops *desktops);
NamedDesktop facet_desktopspage_get(const Desktops *desktops, size_t place);
NamedDesktop facet_desktopspage_named(const Desktops *desktops, size_t number);
Utf16 facet_desktopspage_server(const Desktops *desktops, size_t place);
bool facet_desktopspage_has_name(const Desktops *desktops, Utf16 name);
int facet_desktopspage_rows(const Desktops *desktops);
int facet_desktopspage_row(const Desktops *desktops, size_t place); // from 1 on
bool facet_desktopspage_user_modified(const Desktops *desktops);
bool facet_desktopspage_server_modified(const Desktops *desktops);
bool facet_desktopspage_is_default(const Desktops *desktops);

// What somebody does on the page
void facet_desktopspage_set_rows(Desktops *desktops, int rows);
void facet_desktopspage_create(Desktops *desktops, Utf16 id, Utf16 name);
void facet_desktopspage_remove(Desktops *desktops, Utf16 id);
void facet_desktopspage_rename(Desktops *desktops, Utf16 id, Utf16 name);
void facet_desktopspage_defaults(Desktops *desktops);
void facet_desktopspage_load(Desktops *desktops);
void facet_desktopspage_sync(Desktops *desktops);

// What the window manager says
void facet_desktopspage_answer(Desktops *desktops, const NamedDesktop *all, size_t len, int rows);
void facet_desktopspage_created(Desktops *desktops, Utf16 id, Utf16 known, Utf16 name, uint32_t place);
void facet_desktopspage_removed(Desktops *desktops, Utf16 id);
void facet_desktopspage_renamed(Desktops *desktops, Utf16 id, Utf16 name);
void facet_desktopspage_rows_changed(Desktops *desktops, int rows);
void facet_desktopspage_answered(Desktops *desktops, bool failed); // a call
void facet_desktopspage_failed(Desktops *desktops);
}

}
