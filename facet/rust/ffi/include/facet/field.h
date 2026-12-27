/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What a program says about the field that somebody writes in, as rust/ffi/src/field.rs offers it. Both files must say
    the same.
*/
#pragma once

#include "core/rect.h"
#include "facet/text.h"

#include <cstdint>

namespace KWin::Facet
{

// One text input of text-input-v3.
struct Field;

// What counts right now. The texts and the actions stay where they are until the field changes.
struct FieldLook
{
    bool enabled;
    uint32_t serial;
    uint32_t hints; // TextInputContentHints
    uint32_t purpose; // TextInputContentPurpose
    int32_t cursorAt;
    int32_t anchorAt;
    RectF cursor;
    Utf16 text;
    Utf16 preedit;
    uint32_t preeditBegin;
    uint32_t preeditEnd;
    const uint32_t *actions;
    size_t actionCount;
};

enum class FieldChange : uint32_t {
    None,
    Content,
    Cursor,
    Surrounding,
    Actions,
};

extern "C" {
// Both from the numbers of text-input-v3 or of an older protocol.
uint32_t facet_field_hints(uint32_t bits, bool third);
uint32_t facet_field_purpose(uint32_t number, bool third);
// The number in the input method's protocol
uint32_t facet_field_purpose_for_method(uint32_t purpose);
// A place in the text in bytes of UTF-8, or the closest one that there is.
int32_t facet_field_within(Utf16 text, int32_t at);
// Where a program says that the cursor is, in the compositor's coordinates.
RectF facet_field_cursor(int32_t x, int32_t y, int32_t width, int32_t height, double scale);

Field *facet_field_new();
void facet_field_free(Field *field);
FieldLook facet_field_look(const Field &field);
void facet_field_enable(Field &field);
void facet_field_disable(Field &field);
// These do nothing unless it was enabled.
void facet_field_set_content(Field &field, uint32_t bits, uint32_t number);
void facet_field_set_surrounding(Field &field, Utf16 text, int32_t cursor, int32_t anchor);
void facet_field_set_cursor(Field &field, int32_t x, int32_t y, int32_t width, int32_t height, double scale);
void facet_field_set_actions(Field &field, const void *data, size_t size);
// Whether it was in use before and still is. Afterwards `next` says one by one what has changed.
bool facet_field_commit(Field &field);
FieldChange facet_field_next(Field &field, uint32_t version);
// The surface has a new picture: whether the cursor is somewhere else in it.
bool facet_field_shown(Field &field);
void facet_field_leave(Field &field);
// What the input method shows, from the next `done` on. The program has to hear it again with each of them.
void facet_field_set_preedit(Field &field, Utf16 text, uint32_t begin, uint32_t end);
void facet_field_done(Field &field);
bool facet_field_shows_preedit(const Field &field);
}

struct FreeField
{
    void operator()(Field *field) const { facet_field_free(field); }
};

}
