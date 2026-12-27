/*
    SPDX-FileCopyrightText: 2020 Bhushan Shah <bshah@kde.org>
    SPDX-FileCopyrightText: 2018 Roman Glig <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "display.h"
#include "seat.h"
#include "surface_p.h"
#include "textinput_v3_p.h"

namespace KWin
{
static const quint32 s_version = 2;

TextInputManagerV3InterfacePrivate::TextInputManagerV3InterfacePrivate(TextInputManagerV3Interface *_q, Display *display)
    : QtWaylandServer::zwp_text_input_manager_v3(*display, s_version)
    , q(_q)
{
}

void TextInputManagerV3InterfacePrivate::zwp_text_input_manager_v3_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void TextInputManagerV3InterfacePrivate::zwp_text_input_manager_v3_get_text_input(Resource *resource, uint32_t id, wl_resource *seat)
{
    SeatInterface *s = SeatInterface::get(seat);
    if (!s) {
        wl_resource_post_error(resource->handle, 0, "Invalid seat");
        return;
    }
    TextInputV3InterfacePrivate *textInputPrivate = TextInputV3InterfacePrivate::get(s->textInputV3());
    auto *textInputResource = textInputPrivate->add(resource->client(), id, resource->version());
    // Send enter to this new text input object if the surface is already focused.
    if (textInputPrivate->surface && textInputPrivate->surface->client()->client() == resource->client()) {
        textInputPrivate->send_enter(textInputResource->handle, textInputPrivate->surface->resource());
    }
}

TextInputManagerV3Interface::TextInputManagerV3Interface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new TextInputManagerV3InterfacePrivate(this, display))
{
}

TextInputManagerV3Interface::~TextInputManagerV3Interface() = default;

TextInputV3InterfacePrivate::TextInputV3InterfacePrivate(SeatInterface *seat, TextInputV3Interface *_q)
    : seat(seat)
    , q(_q)
{
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_bind_resource(Resource *resource)
{
    inputs.try_emplace(resource);
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_destroy_resource(Resource *resource)
{
    inputs.erase(resource);
    updateEnabled();
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void TextInputV3InterfacePrivate::sendEnter(SurfaceInterface *newSurface)
{
    // It should be always synchronized with SeatInterface::focusedTextInputSurface.
    Q_ASSERT(!surface && newSurface);
    surface = newSurface;

    if (surfaceCommitConnection) {
        QObject::disconnect(surfaceCommitConnection);
    }
    surfaceCommitConnection = QObject::connect(newSurface, &SurfaceInterface::committed, q, [this]() {
        if (!surface) {
            return;
        }
        const auto clientResources = textInputsForClient(surface->client());
        for (auto resource : clientResources) {
            Facet::Field &field = fieldOf(resource);
            if (Facet::facet_field_shown(field)) {
                Q_EMIT q->cursorRectangleChanged(Facet::facet_field_look(field).cursor);
            }
        }
    });

    const auto clientResources = textInputsForClient(newSurface->client());
    for (auto resource : clientResources) {
        send_enter(resource->handle, newSurface->resource());
    }
    updateEnabled();
}

void TextInputV3InterfacePrivate::sendLeave(SurfaceInterface *leavingSurface)
{
    // It should be always synchronized with SeatInterface::focusedTextInputSurface.
    Q_ASSERT(leavingSurface && surface == leavingSurface);
    const auto clientResources = textInputsForClient(leavingSurface->client());
    for (auto resource : clientResources) {
        Facet::facet_field_leave(fieldOf(resource));
    }
    surface.clear();
    if (surfaceCommitConnection) {
        QObject::disconnect(surfaceCommitConnection);
        surfaceCommitConnection = {};
    }
    for (auto resource : clientResources) {
        send_leave(resource->handle, leavingSurface->resource());
    }
    updateEnabled();
}

void TextInputV3InterfacePrivate::forEachEnabled(auto &&send, int version) const
{
    if (!surface) {
        return;
    }
    const auto clientResources = textInputsForClient(surface->client());
    for (auto resource : clientResources) {
        if (Facet::facet_field_look(fieldOf(resource)).enabled && resource->version() >= version) {
            send(resource);
        }
    }
}

std::optional<Facet::FieldLook> TextInputV3InterfacePrivate::look() const
{
    std::optional<Facet::FieldLook> found;
    forEachEnabled([&](Resource *resource) {
        if (!found) {
            found = Facet::facet_field_look(fieldOf(resource));
        }
    });
    return found;
}

void TextInputV3InterfacePrivate::sendPreEdit(const QString &text, const quint32 cursorBegin, const quint32 cursorEnd)
{
    forEachEnabled([&](Resource *resource) {
        Facet::facet_field_set_preedit(fieldOf(resource), text, cursorBegin, cursorEnd);
        // Special handling for empty preedit, send null instead of empty string.
        // text in preedit_string is defined as allow-null, however qt wayland can't generate a
        // null ptr call from either null QString() or empty QString().
        if (text.isEmpty()) {
            zwp_text_input_v3_send_preedit_string(resource->handle, nullptr, cursorBegin, cursorEnd);
        } else {
            send_preedit_string(resource->handle, text, cursorBegin, cursorEnd);
        }
    });
}

void TextInputV3InterfacePrivate::commitString(const QString &text)
{
    forEachEnabled([&](Resource *resource) {
        send_commit_string(resource->handle, text);
    });
}

void TextInputV3InterfacePrivate::deleteSurroundingText(quint32 before, quint32 after)
{
    forEachEnabled([&](Resource *resource) {
        send_delete_surrounding_text(resource->handle, before, after);
    });
}

void TextInputV3InterfacePrivate::done()
{
    forEachEnabled([&](Resource *resource) {
        Facet::Field &field = fieldOf(resource);
        Facet::facet_field_done(field);
        // zwp_text_input_v3.done takes the serial argument which is equal to number of commit requests issued
        send_done(resource->handle, Facet::facet_field_look(field).serial);
    });
}

QList<TextInputV3InterfacePrivate::Resource *> TextInputV3InterfacePrivate::textInputsForClient(ClientConnection *client) const
{
    return resourceMap().values(client->client());
}

void TextInputV3InterfacePrivate::updateEnabled()
{
    const bool newEnabled = look().has_value();
    if (isEnabled != newEnabled) {
        isEnabled = newEnabled;
        Q_EMIT q->enabledChanged();
    }
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_enable(Resource *resource)
{
    Facet::facet_field_enable(fieldOf(resource));
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_disable(Resource *resource)
{
    Facet::facet_field_disable(fieldOf(resource));
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_set_surrounding_text(Resource *resource, const QString &text, int32_t cursor, int32_t anchor)
{
    Facet::facet_field_set_surrounding(fieldOf(resource), text, cursor, anchor);
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_set_content_type(Resource *resource, uint32_t hint, uint32_t purpose)
{
    Facet::facet_field_set_content(fieldOf(resource), hint, purpose);
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_set_cursor_rectangle(Resource *resource, int32_t x, int32_t y, int32_t width, int32_t height)
{
    if (surface) {
        Facet::facet_field_set_cursor(fieldOf(resource), x, y, width, height, 1.0 / surface->clientToCompositorScale());
    }
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_commit(Resource *resource)
{
    Facet::Field &field = fieldOf(resource);
    const bool again = Facet::facet_field_commit(field);
    for (auto change = Facet::facet_field_next(field, resource->version()); change != Facet::FieldChange::None; change = Facet::facet_field_next(field, resource->version())) {
        switch (change) {
        case Facet::FieldChange::Content: Q_EMIT q->contentTypeChanged(); break;
        case Facet::FieldChange::Cursor: Q_EMIT q->cursorRectangleChanged(Facet::facet_field_look(field).cursor); break;
        case Facet::FieldChange::Surrounding: Q_EMIT q->surroundingTextChanged(); break;
        case Facet::FieldChange::Actions: Q_EMIT q->availableActionsChanged(); break;
        case Facet::FieldChange::None: break;
        }
    }
    Q_EMIT q->stateCommitted(Facet::facet_field_look(field).serial);

    // Gtk text input implementation expect done to be sent after every commit to synchronize the serial value between commit() and done().
    // So we need to send the current preedit text with done().
    // If current preedit is empty, there is no need to send it.
    const auto now = Facet::facet_field_look(field);
    if (Facet::facet_field_shows_preedit(field)) {
        send_preedit_string(resource->handle, now.preedit.string(), now.preeditBegin, now.preeditEnd);
    }
    send_done(resource->handle, now.serial);

    if (again) {
        Q_EMIT q->enableRequested();
    }
    updateEnabled();
}

TextInputV3Interface::TextInputV3Interface(SeatInterface *seat)
    : QObject(seat)
    , d(new TextInputV3InterfacePrivate(seat, this))
{
}

TextInputV3Interface::~TextInputV3Interface() = default;

TextInputContentHints TextInputV3Interface::contentHints() const
{
    const auto look = d->look();
    return look ? TextInputContentHints::fromInt(look->hints) : TextInputContentHint::None;
}

TextInputContentPurpose TextInputV3Interface::contentPurpose() const
{
    const auto look = d->look();
    return look ? TextInputContentPurpose(look->purpose) : TextInputContentPurpose::Normal;
}

QString TextInputV3Interface::surroundingText() const
{
    const auto look = d->look();
    return look ? look->text.string() : QString();
}

qint32 TextInputV3Interface::surroundingTextCursorPosition() const
{
    const auto look = d->look();
    return look ? look->cursorAt : 0;
}

qint32 TextInputV3Interface::surroundingTextSelectionAnchor() const
{
    const auto look = d->look();
    return look ? look->anchorAt : 0;
}

void TextInputV3Interface::deleteSurroundingText(quint32 beforeLength, quint32 afterLength)
{
    d->deleteSurroundingText(beforeLength, afterLength);
}

void TextInputV3Interface::sendPreEditString(const QString &text, quint32 cursorBegin, quint32 cursorEnd)
{
    d->sendPreEdit(text, cursorBegin, cursorEnd);
}

void TextInputV3Interface::sendPreEditHint(quint32 start, quint32 end, PreeditHint hint)
{
    d->sendPreeditHint(start, end, hint);
}

void TextInputV3Interface::commitString(const QString &text)
{
    d->commitString(text);
}

void TextInputV3Interface::done()
{
    d->done();
}

void TextInputV3Interface::setLanguage(const QString &languageTag)
{
    d->sendLanguage(languageTag);
}

void TextInputV3Interface::performAction(Action action)
{
    d->sendAction(action);
}

QSet<TextInputV3Interface::Action> TextInputV3Interface::availableActions() const
{
    QSet<Action> actions;
    if (const auto look = d->look()) {
        for (size_t i = 0; i < look->actionCount; ++i) {
            actions.insert(Action(look->actions[i]));
        }
    }
    return actions;
}

QPointer<SurfaceInterface> TextInputV3Interface::surface() const
{
    if (!d->surface) {
        return nullptr;
    }

    if (!d->resourceMap().contains(d->surface->client()->client())) {
        return nullptr;
    }

    return d->surface;
}

RectF TextInputV3Interface::cursorRectangle() const
{
    const auto look = d->look();
    return look ? look->cursor : RectF();
}

bool TextInputV3Interface::isEnabled() const
{
    return d->isEnabled;
}

bool TextInputV3Interface::clientSupportsTextInput(ClientConnection *client) const
{
    return client && d->resourceMap().contains(*client);
}

bool TextInputV3Interface::implicitShowPanelRequired() const
{
    if (!d->surface) {
        return false;
    }
    bool required = true;
    d->forEachEnabled([&](TextInputV3InterfacePrivate::Resource *) {
        required = false;
    }, 2);
    return required;
}

void TextInputV3InterfacePrivate::sendPreeditHint(uint32_t start, uint32_t end, TextInputV3Interface::PreeditHint hint)
{
    forEachEnabled([&](Resource *resource) {
        send_preedit_hint(resource->handle, start, end, static_cast<uint32_t>(hint));
    }, 2);
}

void TextInputV3InterfacePrivate::sendLanguage(const QString &language)
{
    forEachEnabled([&](Resource *resource) {
        send_language(resource->handle, language);
    }, 2);
}

void TextInputV3InterfacePrivate::sendAction(TextInputV3Interface::Action action)
{
    forEachEnabled([&](Resource *resource) {
        send_action(resource->handle, static_cast<uint32_t>(action), ++inputs.at(resource).actions);
    }, 2);
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_set_available_actions(Resource *resource, wl_array *available_actions)
{
    Facet::facet_field_set_actions(fieldOf(resource), available_actions->data, available_actions->size);
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_show_input_panel(Resource *resource)
{
    Q_EMIT q->requestShowInputPanel();
}

void TextInputV3InterfacePrivate::zwp_text_input_v3_hide_input_panel(Resource *resource)
{
    Q_EMIT q->requestHideInputPanel();
}
}

#include "moc_textinput_v3.cpp"
