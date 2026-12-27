/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 Kristen McWilliam <kristen@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "inputmethod.h"

#include "config-kwin.h"

#include "effect/effecthandler.h"
#include "facet/method.h"
#include "input.h"
#include "inputpanelv1window.h"
#include "keyboard_input.h"
#include "utils/common.h"
#include "virtualkeyboard_dbus.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#if KWIN_BUILD_SCREENLOCKER
#include "locker/locker.h"
#endif

#include "internalinputmethodcontext.h"
#include "pointer_input.h"
#include "tablet_input.h"
#include "touch_input.h"
#include "wayland/display.h"
#include "wayland/inputmethod_v1.h"
#include "wayland/keyboard.h"
#include "wayland/seat.h"
#include "wayland/surface.h"
#include "wayland/textinput_v3.h"
#include "xkb.h"

#include <KLocalizedString>
#include <KShell>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QKeyEvent>
#include <QMenu>

#include <fcntl.h>
#include <linux/input-event-codes.h>
#include <private/qxkbcommon_p.h>
#include <unistd.h>
#include <xkbcommon/xkbcommon-keysyms.h>

namespace KWin
{

InputMethod::InputMethod()
{
    m_internalContext = new InternalInputMethodContext(this);

    auto group = kwinApp()->config()->group(QStringLiteral("Wayland"));
    if (group.hasKey("VirtualKeyboardMode")) {
        m_virtualKeyboardVisibility = static_cast<VirtualKeyboardVisibility>(
            group.readEntry<int>("VirtualKeyboardMode", static_cast<int>(VirtualKeyboardVisibility::NonMouseInput)));
    } else {
        m_virtualKeyboardVisibility = group.readEntry("VirtualKeyboardEnabled", true)
            ? VirtualKeyboardVisibility::NonMouseInput
            : VirtualKeyboardVisibility::Never;
    }
    // this is actually too late. Other processes are started before init,
    // so might miss the availability of text input
    // but without Workspace we don't have the window listed at all
    if (workspace()) {
        init();
    } else {
        connect(kwinApp(), &Application::workspaceCreated, this, &InputMethod::init);
    }
}

InputMethod::~InputMethod()
{
    stopInputMethod();
}

void InputMethod::init()
{
    // Stop restarting the input method if it starts crashing very frequently
    m_inputMethodCrashTimer.setInterval(Facet::facet_method_quiet());
    m_inputMethodCrashTimer.setSingleShot(true);
    connect(&m_inputMethodCrashTimer, &QTimer::timeout, this, [this] {
        m_inputMethodCrashes = 0;
    });
#if KWIN_BUILD_SCREENLOCKER
    connect(ScreenLocker::Locker::self(), &ScreenLocker::Locker::aboutToLock, this, &InputMethod::hide);
#endif

    new VirtualKeyboardDBus(this);
    qCDebug(KWIN_VIRTUALKEYBOARD) << "Registering the DBus interface";

    new TextInputManagerV2Interface(waylandServer()->display(), this);
    new TextInputManagerV3Interface(waylandServer()->display(), this);

    connect(waylandServer()->seat(), &SeatInterface::focusedKeyboardSurfaceAboutToChange, this, &InputMethod::commitPendingText);
    connect(waylandServer()->seat(), &SeatInterface::focusedTextInputSurfaceChanged, this, &InputMethod::handleFocusedSurfaceChanged);

    TextInputV2Interface *textInputV2 = waylandServer()->seat()->textInputV2();
    connect(textInputV2, &TextInputV2Interface::requestShowInputPanel, this, &InputMethod::show);
    connect(textInputV2, &TextInputV2Interface::requestHideInputPanel, this, &InputMethod::hide);
    connect(textInputV2, &TextInputV2Interface::surroundingTextChanged, this, &InputMethod::surroundingTextChanged);
    connect(textInputV2, &TextInputV2Interface::contentTypeChanged, this, &InputMethod::contentTypeChanged);
    connect(textInputV2, &TextInputV2Interface::stateUpdated, this, &InputMethod::textInputInterfaceV2StateUpdated);
    connect(textInputV2, &TextInputV2Interface::enabledChanged, this, &InputMethod::textInputInterfaceV2EnabledChanged);
    connect(textInputV2, &TextInputV2Interface::cursorRectangleChanged, this, &InputMethod::cursorRectangleChanged);

    TextInputV3Interface *textInputV3 = waylandServer()->seat()->textInputV3();
    connect(textInputV3, &TextInputV3Interface::surroundingTextChanged, this, &InputMethod::surroundingTextChanged);
    connect(textInputV3, &TextInputV3Interface::contentTypeChanged, this, &InputMethod::contentTypeChanged);
    connect(textInputV3, &TextInputV3Interface::stateCommitted, this, &InputMethod::stateCommitted);
    connect(textInputV3, &TextInputV3Interface::enabledChanged, this, &InputMethod::textInputInterfaceV3EnabledChanged);
    connect(textInputV3, &TextInputV3Interface::enableRequested, this, &InputMethod::textInputInterfaceV3EnableRequested);
    connect(textInputV3, &TextInputV3Interface::cursorRectangleChanged, this, &InputMethod::cursorRectangleChanged);
    connect(textInputV3, &TextInputV3Interface::requestShowInputPanel, this, &InputMethod::show);
    connect(textInputV3, &TextInputV3Interface::requestHideInputPanel, this, &InputMethod::hide);

    connect(m_internalContext, &InternalInputMethodContext::surroundingTextChanged, this, &InputMethod::surroundingTextChanged);
    connect(m_internalContext, &InternalInputMethodContext::contentTypeChanged, this, &InputMethod::contentTypeChanged);
    connect(m_internalContext, &InternalInputMethodContext::enabledChanged, this, &InputMethod::refreshActive);
    connect(m_internalContext, &InternalInputMethodContext::showInputPanelRequested, this, &InputMethod::show);
    connect(m_internalContext, &InternalInputMethodContext::hideInputPanelRequested, this, &InputMethod::hide);

    connect(input()->keyboard()->xkb(), &Xkb::modifierStateChanged, this, [this]() {
        m_hasPendingModifiers = true;
    });
}

void InputMethod::show()
{
    m_showRequested = true;

    if (!isActive()) {
        refreshActive();
        if (!isActive()) {
            qCWarning(KWIN_VIRTUALKEYBOARD) << "Input method is trying to show itself but without a context. Aborting.";
            return;
        }
    }

    // If the panel has something to display, show it (e.g. if we hid it from kwin rather than the IM hiding itself)
    // Otherwise, ensure the input context is current and the IM will see to having itself shown if there's something to show.
    // If there's no context available, then nothing will be shown
    if (m_panel && !m_panel->wasUnmapped()) {
        m_panel->show();
        updateInputPanelState();
    } else {
        // making the input context current will trigger the IM
        // to show the panel (if there is something to show)
        adoptInputMethodContext();
    }
}

void InputMethod::hide()
{
    m_showRequested = false;
    m_forceShowRequested = false;
    if (m_panel) {
        m_panel->hide();
        updateInputPanelState();
    }
}

bool InputMethod::shouldShowOnActive() const
{
    const auto last = input()->lastInputHandler();
    return Facet::facet_method_automatic(int(m_virtualKeyboardVisibility), input()->touch() == last, input()->tablet() == last);
}

// The text fields of the program with the focus, and our own. Rust says who has to hear what, and in which order.
struct TextClients
{
    InternalInputMethodContext *internal;
    TextInputV2Interface *t2 = waylandServer()->seat()->textInputV2();
    TextInputV3Interface *t3 = waylandServer()->seat()->textInputV3();

    Facet::TextFields fields() const
    {
        return {t2 && t2->isEnabled(), t3 && t3->isEnabled(), internal->isEnabled()};
    }

    Facet::TextFocus focus(SurfaceInterface *surface) const
    {
        const auto client = surface ? surface->client() : nullptr;
        return Facet::facet_fields_focus(fields(), t2->clientSupportsTextInput(client), t3->clientSupportsTextInput(client));
    }

    // Tells the keyboard's program about the text field.
    void update(Facet::TextUpdate what, quint32 &serial) const
    {
        auto context = waylandServer()->inputMethod()->context();
        if (!context) {
            return;
        }
        for (const auto message : Facet::facet_fields_update(fields(), what).order) {
            using enum Facet::TextMessage;
            switch (message) {
            case End: return;
            case Surrounding2: context->sendSurroundingText(t2->surroundingText(), t2->surroundingTextCursorPosition(), t2->surroundingTextSelectionAnchor()); break;
            case Surrounding3: context->sendSurroundingText(t3->surroundingText(), t3->surroundingTextCursorPosition(), t3->surroundingTextSelectionAnchor()); break;
            case SurroundingInternal: context->sendSurroundingText(internal->surroundingText(), internal->cursorPosition(), internal->anchorPosition()); break;
            case NoSurrounding: context->sendSurroundingText(QString(), 0, 0); break;
            case Language2: context->sendPreferredLanguage(t2->preferredLanguage()); break;
            case Content2: context->sendContentType(t2->contentHints(), t2->contentPurpose()); break;
            case Content3: context->sendContentType(t3->contentHints(), t3->contentPurpose()); break;
            case Latin: context->sendContentType(TextInputContentHint::Latin, TextInputContentPurpose::Normal); break;
            case Commit: context->sendCommitState(serial++); break;
            }
        }
    }

    // Tells the text fields what the keyboard's program wants. Returns false if there are none.
    bool change(const Facet::TextChanges &changes, const QString &text = {}, const QString &commit = {}, int cursor = 0) const
    {
        for (const auto action : changes.order) {
            using enum Facet::TextAction;
            switch (action) {
            case End: return true;
            case Commit2: t2->commitString(text); break;
            case Cursor2: t2->setPreEditCursor(0); break;
            case Clear2: t2->preEdit({}, {}); break;
            case Clear3: t3->sendPreEditString(QString(), 0, 0); break;
            case Commit3: t3->commitString(text); break;
            case Done3: t3->done(); break;
            case ClearInternal: internal->handlePreeditText({}, 0, 0); break;
            case CommitInternal: internal->handleCommitString(text); break;
            case Keys: return false;
            case Preedit2: t2->preEdit(text, commit); break;
            case Preedit3: t3->sendPreEditString(text, changes.first, changes.last); break;
            case PreeditInternal: internal->handlePreeditText(text, cursor, cursor); break;
            case Delete2: t2->deleteSurroundingText(changes.first, changes.last); break;
            case Delete3: t3->deleteSurroundingText(changes.first, changes.last); break;
            case DeleteInternal: internal->handleDeleteSurroundingText(changes.first, changes.last); break;
            }
        }
        return true;
    }
};

void InputMethod::refreshActive()
{
    setActive(TextClients{m_internalContext}.focus(waylandServer()->seat()->focusedTextInputSurface()).active);
}

void InputMethod::forwardKeyToEffects(KWin::KeyboardKeyState state, int keyCode, int keySym)
{
    if (!input()->keyboard()) {
        return;
    }
    auto xkb = input()->keyboard()->xkb();

    QKeyEvent event(state == KWin::KeyboardKeyState::Released ? QEvent::KeyRelease : QEvent::KeyPress,
                    xkb->toQtKey(keySym, keyCode, Qt::KeyboardModifiers()),
                    xkb->modifiers(),
                    keyCode,
                    keySym,
                    0,
                    xkb->toString(keySym));
    waylandServer()->seat()->setFocusedKeyboardSurface(nullptr);
    effects->grabbedKeyboardEvent(&event);
}

void InputMethod::commitPendingText()
{
    if (!m_pendingText.isEmpty()) {
        commitString(m_serial++, m_pendingText);
        m_pendingText = QString();
        auto imContext = waylandServer()->inputMethod()->context();
        if (imContext) {
            imContext->sendReset();
        }
    }
}

RectF InputMethod::cursorRectangle() const
{
    const TextClients clients{m_internalContext};
    const auto textWindow = waylandServer()->findWindow(waylandServer()->seat()->focusedTextInputSurface());
    if (!isActive() || !textWindow) {
        return {};
    }
    const auto fields = clients.fields();
    return Facet::facet_fields_cursor(fields, fields.v2 ? clients.t2->cursorRectangle() : RectF(),
                                      fields.v3 ? clients.t3->cursorRectangle() : RectF(), textWindow->bufferGeometry());
}

void InputMethod::setActive(bool active)
{
    const bool wasActive = waylandServer()->inputMethod()->context();
    if (wasActive && !active) {
        m_forceShowRequested = false;
        waylandServer()->inputMethod()->sendDeactivate();
        hide();
    }

    if (active) {
        if (!wasActive) {
            waylandServer()->inputMethod()->sendActivate();
        }
        adoptInputMethodContext();
    } else {
        updateInputPanelState();
    }

    if (wasActive != isActive()) {
        Q_EMIT activeChanged(active);
    }
}

InputPanelV1Window *InputMethod::panel() const
{
    return m_panel;
}

void InputMethod::setPanel(InputPanelV1Window *panel)
{
    Q_ASSERT(panel->isInputMethod());
    if (m_panel) {
        qCDebug(KWIN_VIRTUALKEYBOARD) << "Replacing input panel" << m_panel << "with" << panel;
        m_panel->destroyWindow();
    }

    m_panel = panel;
    connect(m_panel, &InputPanelV1Window::modeChanged, this, &InputMethod::updateVisible);
    connect(m_panel, &Window::closed, this, [this]() {
        m_panel.clear();
        updateInputPanelState();
        updateVisible();
    });
    connect(m_panel, &Window::frameGeometryChanged, this, &InputMethod::updateInputPanelState);
    connect(m_panel, &Window::hiddenChanged, this, &InputMethod::updateInputPanelState);
    connect(m_panel, &Window::hiddenChanged, this, &InputMethod::updateVisible);
    connect(m_panel, &Window::readyForPaintingChanged, this, &InputMethod::updateVisible);
    updateVisible();
    updateInputPanelState();
    Q_EMIT panelChanged();

    if (m_showRequested) {
        if (shouldShowOnActive() || m_forceShowRequested) {
            m_panel->allow();
        }
        show();
    }
    m_forceShowRequested = false;
}

void InputMethod::setTrackedWindow(Window *trackedWindow)
{
    // Reset the old window virtual keyboard geom if necessary
    // Old and new windows could be the same if focus moves between subsurfaces
    if (m_trackedWindow == trackedWindow) {
        return;
    }
    if (m_trackedWindow) {
        m_trackedWindow->setVirtualKeyboardGeometry(Rect());
        disconnect(m_trackedWindow, &Window::frameGeometryChanged, this, &InputMethod::updateInputPanelState);
        disconnect(m_trackedWindow, &Window::frameGeometryChanged, this, &InputMethod::cursorRectangleChanged);
    }
    m_trackedWindow = trackedWindow;
    m_showRequested = false;
    if (m_trackedWindow) {
        connect(m_trackedWindow, &Window::frameGeometryChanged, this, &InputMethod::updateInputPanelState, Qt::QueuedConnection);
        connect(m_trackedWindow, &Window::frameGeometryChanged, this, &InputMethod::cursorRectangleChanged);
    }
    updateInputPanelState();
    Q_EMIT activeWindowChanged();
}

void InputMethod::handleFocusedSurfaceChanged()
{
    resetPendingPreedit();
    m_pendingText = QString();

    auto seat = waylandServer()->seat();
    SurfaceInterface *focusedSurface = seat->focusedTextInputSurface();

    setTrackedWindow(waylandServer()->findWindow(focusedSurface));

    const bool ret = TextClients{m_internalContext}.focus(focusedSurface).supports;
    if (ret != m_activeClientSupportsTextInput) {
        m_activeClientSupportsTextInput = ret;
        Q_EMIT activeClientSupportsTextInputChanged();
    }

    refreshActive();
}

void InputMethod::surroundingTextChanged()
{
    TextClients{m_internalContext}.update(Facet::TextUpdate::Surrounding, m_serial);
}

void InputMethod::contentTypeChanged()
{
    TextClients{m_internalContext}.update(Facet::TextUpdate::Content, m_serial);
}

void InputMethod::textInputInterfaceV2StateUpdated(quint32 serial, TextInputV2Interface::UpdateReason reason)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    auto inputContext = waylandServer()->inputMethod()->context();
    if (!inputContext) {
        return;
    }
    if (!t2 || !t2->isEnabled()) {
        return;
    }
    if (m_panel && shouldShowOnActive()) {
        m_panel->allow();
    }
    switch (Facet::facet_method_changed(uint32_t(reason))) {
    case Facet::FieldReaction::Nothing: break;
    case Facet::FieldReaction::Adopt: adoptInputMethodContext(); break;
    case Facet::FieldReaction::Reset: inputContext->sendReset(); break;
    }
}

void InputMethod::textInputInterfaceV2EnabledChanged()
{
    refreshActive();
}

void InputMethod::textInputInterfaceV3EnabledChanged()
{
    auto t3 = waylandServer()->seat()->textInputV3();
    refreshActive();
    if (t3->isEnabled() && t3->implicitShowPanelRequired()) {
        show();
    } else {
        // reset value of preedit when textinput is disabled
        resetPendingPreedit();
        m_pendingText = QString();
    }
    auto context = waylandServer()->inputMethod()->context();
    if (context) {
        context->sendReset();
        adoptInputMethodContext();
    }
}

void InputMethod::stateCommitted(uint32_t serial)
{
    if (!isEnabled()) {
        return;
    }
    TextInputV3Interface *textInputV3 = waylandServer()->seat()->textInputV3();
    if (!textInputV3) {
        return;
    }

    if (auto inputContext = waylandServer()->inputMethod()->context()) {
        inputContext->sendCommitState(serial);
    }
}

void InputMethod::setMode(VirtualKeyboardVisibility newMode)
{
    if (m_virtualKeyboardVisibility == newMode) {
        return;
    }
    m_virtualKeyboardVisibility = newMode;
    Q_EMIT modeChanged(m_virtualKeyboardVisibility);

    // send OSD message
    QDBusMessage msg = QDBusMessage::createMethodCall(
        QStringLiteral("org.kde.plasmashell"),
        QStringLiteral("/org/kde/osdService"),
        QStringLiteral("org.kde.osdService"),
        QStringLiteral("VirtualKeyboardModeChanged"));
    msg.setArguments({static_cast<int>(mode())});
    QDBusConnection::sessionBus().asyncCall(msg);
    if (m_virtualKeyboardVisibility == VirtualKeyboardVisibility::Never) {
        hide();
    }
    // save value into config
    auto group = kwinApp()->config()->group(QStringLiteral("Wayland"));
    group.writeEntry("VirtualKeyboardMode", static_cast<int>(m_virtualKeyboardVisibility));
    kwinApp()->config()->sync();
}

void InputMethod::keysymReceived(quint32 serial, quint32 time, quint32 sym, KeyboardKeyState state, quint32 modifiers)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    using enum Facet::SymbolTarget;
    switch (Facet::facet_method_symbol(int(state), t2 && t2->isEnabled(), effects && effects->hasKeyboardGrab())) {
    case Nowhere: break;
    case Press: t2->keysymPressed(sym, modifiers); break;
    case Release: t2->keysymReleased(sym, modifiers); break;
    case Effects: {
        std::optional<Xkb::KeyCode> keyCode = input()->keyboard()->xkb()->keycodeFromKeysym(sym);
        forwardKeyToEffects(state, keyCode.value_or(Xkb::KeyCode{}).keyCode, sym);
        break;
    }
    case Window:
        forwardKeySym(sym);
        // reset any modifiers to the actual state
        input()->keyboard()->xkb()->forwardModifiers();
        break;
    }
}

void InputMethod::sendText(const QString &text)
{
    commitString(m_serial++, text);
}

void InputMethod::commitString(quint32 serial, const QString &text)
{
    const TextClients clients{m_internalContext};
    if (clients.change(Facet::facet_fields_commit(clients.fields()), text)) {
        return;
    }
    // The application has no way of communicating with the input method.
    // So instead, try to convert what we get from the input method into
    // keycodes and send those as fake input to the client.
    for (const xkb_keysym_t keySym : Xkb::textToKeySyms(text)) {
        forwardKeySym(keySym);
    }
    // reset any modifiers to the actual state
    input()->keyboard()->xkb()->forwardModifiers();
}

void InputMethod::forwardKeySym(int keySym)
{
    std::optional<Xkb::KeyCode> keyCode = input()->keyboard()->xkb()->keycodeFromKeysym(keySym);
    if (!keyCode) {
        qCWarning(KWIN_VIRTUALKEYBOARD) << "Could not map keysym " << keySym << "to keycode. Trying custom keymap";
        auto temporaryKeymap = input()->keyboard()->xkb()->keymapContentsForKeysym(Xkb::scratchKeycode, keySym);
        if (temporaryKeymap.isEmpty()) {
            return;
        }
        waylandServer()->seat()->keyboard()->setKeymap(temporaryKeymap);
        waylandServer()->seat()->notifyKeyboardKey(Xkb::scratchKeycode, KeyboardKeyState::Pressed, waylandServer()->display()->nextSerial());
        waylandServer()->seat()->notifyKeyboardKey(Xkb::scratchKeycode, KeyboardKeyState::Released, waylandServer()->display()->nextSerial());
        waylandServer()->seat()->keyboard()->setKeymap(input()->keyboard()->xkb()->keymapContents());
    } else {
        waylandServer()->seat()->notifyKeyboardModifiers(keyCode->modifiers, 0, 0, input()->keyboard()->xkb()->currentLayout());
        waylandServer()->seat()->notifyKeyboardKey(keyCode->keyCode, KeyboardKeyState::Pressed, waylandServer()->display()->nextSerial());
        waylandServer()->seat()->notifyKeyboardKey(keyCode->keyCode, KeyboardKeyState::Released, waylandServer()->display()->nextSerial());
    }
}

void InputMethod::deleteSurroundingText(int32_t index, uint32_t length)
{
    const TextClients clients{m_internalContext};
    clients.change(Facet::facet_fields_delete(clients.fields(), index, length));
}

void InputMethod::setCursorPosition(qint32 index, qint32 anchor)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    if (t2 && t2->isEnabled()) {
        t2->setCursorPosition(index, anchor);
    }
}

void InputMethod::setLanguage(uint32_t serial, const QString &language)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    if (t2 && t2->isEnabled()) {
        t2->setLanguage(language);
    }
    auto t3 = waylandServer()->seat()->textInputV3();
    if (t3 && t3->isEnabled()) {
        t3->setLanguage(language);
    }
}

void InputMethod::setTextDirection(uint32_t serial, Qt::LayoutDirection direction)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    if (t2 && t2->isEnabled()) {
        t2->setTextDirection(direction);
    }
}

void InputMethod::setPreeditCursor(qint32 index)
{
    auto t2 = waylandServer()->seat()->textInputV2();
    if (t2 && t2->isEnabled()) {
        t2->setPreEditCursor(index);
    }
    auto t3 = waylandServer()->seat()->textInputV3();
    if (t3 && t3->isEnabled()) {
        preedit.cursor = index;
    }
}

void InputMethod::setPreeditStyling(quint32 index, quint32 length, quint32 style)
{
    const TextClients clients{m_internalContext};
    const auto fields = clients.fields();
    if (fields.v2) {
        clients.t2->preEditStyling(index, length, style);
    }
    const auto result = Facet::facet_fields_style(fields, index, length, style);
    if (result.hint) {
        clients.t3->sendPreEditHint(index, result.end, TextInputV3Interface::PreeditHint(result.hint));
    }
    // Text input 3.1 did not support styling, so we buffer a highlight range to use as a selection
    if (result.highlight) {
        preedit.highlightRanges.emplace_back(index, result.end);
    }
}

void InputMethod::setPreeditString(uint32_t serial, const QString &text, const QString &commit)
{
    const TextClients clients{m_internalContext};
    const auto fields = clients.fields();
    if (fields.v3) {
        m_pendingText = commit;
    }
    const auto changes = Facet::facet_fields_preedit(fields, preedit.cursor, text.isEmpty(), preedit.highlightRanges.data(), preedit.highlightRanges.size());
    clients.change(changes, text, commit, preedit.cursor);
    resetPendingPreedit();
}

void InputMethod::key(quint32 /*serial*/, quint32 time, quint32 keyCode, KeyboardKeyState state)
{
    if (!input()->keyboard()) {
        return;
    }
    if (effects && effects->hasKeyboardGrab()) {
        Xkb *xkb = input()->keyboard()->xkb();
        const xkb_keysym_t keySym = xkb->toKeysym(keyCode);
        forwardKeyToEffects(state, keyCode, keySym);
        return;
    }

    waylandServer()->seat()->notifyKeyboardKey(keyCode,
                                               state,
                                               waylandServer()->display()->nextSerial());
}

void InputMethod::modifiers(quint32 serial, quint32 mods_depressed, quint32 mods_latched, quint32 mods_locked, quint32 group)
{
    auto xkb = input()->keyboard()->xkb();
    xkb->updateModifiers(mods_depressed, mods_latched, mods_locked, group);
    // explicitly forward as previous updates may have been filtered
    xkb->forwardModifiers();
}

void InputMethod::forwardModifiers(ForwardModifiersForce force)
{
    const bool sendModifiers = m_hasPendingModifiers || force == Force;
    m_hasPendingModifiers = false;
    if (!sendModifiers) {
        return;
    }
    auto xkb = input()->keyboard()->xkb();
    if (m_keyboardGrab) {
        m_keyboardGrab->sendModifiers(waylandServer()->display()->nextSerial(),
                                      xkb->modifierState().depressed,
                                      xkb->modifierState().latched,
                                      xkb->modifierState().locked,
                                      xkb->currentLayout());
    }
}

void InputMethod::adoptInputMethodContext()
{
    auto inputContext = waylandServer()->inputMethod()->context();

    TextClients{m_internalContext}.update(Facet::TextUpdate::Adopt, m_serial);

    connect(inputContext, &InputMethodContextV1Interface::textDirection, this, &InputMethod::setTextDirection, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::language, this, &InputMethod::setLanguage, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::keysym, this, &InputMethod::keysymReceived, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::key, this, &InputMethod::key, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::modifiers, this, &InputMethod::modifiers, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::commitString, this, &InputMethod::commitString, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::deleteSurroundingText, this, &InputMethod::deleteSurroundingText, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::cursorPosition, this, &InputMethod::setCursorPosition, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::preeditStyling, this, &InputMethod::setPreeditStyling, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::preeditString, this, &InputMethod::setPreeditString, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::preeditCursor, this, &InputMethod::setPreeditCursor, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::keyboardGrabRequested, this, &InputMethod::installKeyboardGrab, Qt::UniqueConnection);
    connect(inputContext, &InputMethodContextV1Interface::modifiersMap, this, &InputMethod::updateModifiersMap, Qt::UniqueConnection);
}

static Facet::KeyboardRoom room(const InputPanelV1Window *panel)
{
    return panel ? Facet::facet_method_room(Facet::KeyboardPanel(panel->mode()), panel->isShown(), panel->readyForPainting()) : Facet::KeyboardRoom{};
}

void InputMethod::updateInputPanelState()
{
    if (m_panel && shouldShowOnActive()) {
        m_panel->allow();
    }

    RectF overlap = RectF(0, 0, 0, 0);
    if (m_trackedWindow) {
        const auto keyboard = room(m_panel);
        m_trackedWindow->setVirtualKeyboardGeometry(keyboard.taken ? m_panel->frameGeometry() : RectF());
        if (keyboard.docked) {
            overlap = Facet::facet_method_covered(m_trackedWindow->frameGeometry(), m_panel->frameGeometry(), m_trackedWindow->bufferGeometry());
        }
    }

    auto t = waylandServer()->seat()->textInputV2();
    if (!t) {
        return;
    }
    t->setInputPanelState(m_panel && m_panel->isShown(), overlap.toRect());
}

void InputMethod::setInputMethodCommand(const QString &command)
{
    if (m_inputMethodCommand == command) {
        return;
    }

    m_inputMethodCommand = command;

    startInputMethod();
    Q_EMIT availableChanged();
}

void InputMethod::stopInputMethod()
{
    if (!m_inputMethodProcess) {
        return;
    }
    disconnect(m_inputMethodProcess, nullptr, this, nullptr);

    m_inputMethodProcess->terminate();
    if (!m_inputMethodProcess->waitForFinished()) {
        m_inputMethodProcess->kill();
        m_inputMethodProcess->waitForFinished();
    }
    m_inputMethodProcess->deleteLater();
    m_inputMethodProcess = nullptr;

    waylandServer()->destroyInputMethodConnection();
}

void InputMethod::startInputMethod()
{
    stopInputMethod();
    if (m_inputMethodCommand.isEmpty() || kwinApp()->isTerminating()) {
        return;
    }

    QStringList arguments = KShell::splitArgs(m_inputMethodCommand);
    if (arguments.isEmpty()) {
        qWarning("Failed to launch the input method server: %s is an invalid command", qPrintable(m_inputMethodCommand));
        return;
    }

    const QString program = arguments.takeFirst();
    const int socket = waylandServer()->createInputMethodConnection();
    if (socket < 0) {
        qWarning("Failed to create the input method connection");
        return;
    }

    QProcessEnvironment environment = kwinApp()->processStartupEnvironment();
    environment.insert(QStringLiteral("WAYLAND_SOCKET"), QString::number(socket));
    environment.insert(QStringLiteral("QT_QPA_PLATFORM"), QStringLiteral("wayland"));
    // When we use Maliit as virtual keyboard, we want KWin to handle the animation
    // since that works a lot better. So we need to tell Maliit to not do client side
    // animation.
    environment.insert(QStringLiteral("MALIIT_ENABLE_ANIMATIONS"), QStringLiteral("0"));

    if (qEnvironmentVariableIntValue("KWIN_IM_WAYLAND_DEBUG") == 1) {
        environment.insert("WAYLAND_DEBUG", QByteArrayLiteral("1"));
    }

    m_inputMethodProcess = new QProcess(this);
    m_inputMethodProcess->setProcessChannelMode(QProcess::ForwardedErrorChannel);
    m_inputMethodProcess->setProcessEnvironment(environment);
    m_inputMethodProcess->setProgram(program);
    m_inputMethodProcess->setArguments(arguments);
    // The socketpair end is created with CLOEXEC, so the input method process can't inherit
    // it directly. Clear the flag in the child process right before exec so the input method
    // process can use the socket; the parent closes its copy after start().
    m_inputMethodProcess->setChildProcessModifier([this, socket]() {
        const int originalFlags = fcntl(socket, F_GETFD);
        if (originalFlags < 0) {
            m_inputMethodProcess->failChildProcessModifier("failed to get file descriptor flags", errno);
            return;
        }
        if (fcntl(socket, F_SETFD, originalFlags & ~FD_CLOEXEC) < 0) {
            m_inputMethodProcess->failChildProcessModifier("failed to unset O_CLOEXEC", errno);
        }
    });
    m_inputMethodProcess->start();
    close(socket);
    connect(m_inputMethodProcess, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this, [this](int exitCode, QProcess::ExitStatus exitStatus) {
        if (exitStatus == QProcess::CrashExit) {
            const bool again = Facet::facet_method_restart(m_inputMethodCrashes);
            m_inputMethodCrashTimer.start();
            qWarning() << "Input Method crashed" << m_inputMethodProcess->program() << m_inputMethodProcess->arguments() << exitCode << exitStatus;
            if (again) {
                startInputMethod();
            } else {
                qWarning() << "Input Method keeps crashing, please fix" << m_inputMethodProcess->program() << m_inputMethodProcess->arguments();
                stopInputMethod();
            }
        }
    });
}
bool InputMethod::isActive() const
{
    return waylandServer()->inputMethod()->context();
}

InputMethodGrabV1 *InputMethod::keyboardGrab()
{
    return isActive() ? m_keyboardGrab : nullptr;
}

void InputMethod::installKeyboardGrab(InputMethodGrabV1 *keyboardGrab)
{
    auto xkb = input()->keyboard()->xkb();
    m_keyboardGrab = keyboardGrab;
    // Send repeat info based on the current focused client's keyboard version.
    if (const auto keyboard = waylandServer()->seat()->keyboard()) {
        const auto focused = keyboard->focusedSurface();
        const bool byUs = focused && keyboard->clientUseCompositorRepetition(focused->client());
        const auto effectiveRate = Facet::facet_method_repeat(keyboard->keyRepeatRate(), focused, byUs);
        keyboardGrab->sendRepeatInfo(effectiveRate, keyboard->keyRepeatDelay());
    }
    keyboardGrab->sendKeymap(xkb->keymapContents());
    forwardModifiers(Force);
}

void InputMethod::updateModifiersMap(const QByteArray &modifiers)
{
    TextInputV2Interface *t2 = waylandServer()->seat()->textInputV2();

    if (t2 && t2->isEnabled()) {
        t2->setModifiersMap(modifiers);
    }
}

bool InputMethod::isVisible() const
{
    return m_visible;
}

void InputMethod::updateVisible()
{
    const bool visible = room(m_panel).visible;
    if (m_visible == visible) {
        return;
    }

    m_visible = visible;
    Q_EMIT visibleChanged();
}

bool InputMethod::isAvailable() const
{
    return !m_inputMethodCommand.isEmpty();
}

Window *InputMethod::activeWindow() const
{
    return m_trackedWindow;
}

void InputMethod::resetPendingPreedit()
{
    preedit.cursor = 0;
    preedit.highlightRanges.clear();
}

bool InputMethod::activeClientSupportsTextInput() const
{
    return m_activeClientSupportsTextInput;
}

void InputMethod::forceActivate()
{
    setActive(true);
    m_forceShowRequested = true;
    if (m_panel) {
        m_panel->allow();
    } else {
        qCDebug(KWIN_VIRTUALKEYBOARD) << "No input panel available.";
    }
    show();
}

void InputMethod::textInputInterfaceV3EnableRequested()
{
    refreshActive();
    auto t3 = waylandServer()->seat()->textInputV3();
    if (t3->implicitShowPanelRequired()) {
        show();
    }
}

}

#include "moc_inputmethod.cpp"
