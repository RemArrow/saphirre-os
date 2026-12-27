// Included once per side, after the class InputMethod. What it would send to others, and what windows send to it, in the
// order in which setPanel connects them.
void InputMethod::activeChanged(bool active) { record("active", active); }
void InputMethod::panelChanged() { record("panel"); }
void InputMethod::visibleChanged() { record("visible", m_visible); }
void InputMethod::activeWindowChanged() { record("window"); }
void InputMethod::activeClientSupportsTextInputChanged() { record("supports", m_activeClientSupportsTextInput); }
void InputMethod::startInputMethod() { record("restart"); }
void InputMethod::stopInputMethod() { record("stop"); }
void InputMethod::forwardKeyToEffects(KeyboardKeyState state, int code, int symbol) { record("effect", int(state), code, symbol); }

void InputPanelV1Window::settle(Mode mode)
{
    if (m_mode != mode) {
        m_mode = mode;
        if (listener) {
            listener->updateVisible();
        }
    }
    maybeShow();
}
void InputPanelV1Window::destroyWindow()
{
    record("destroy");
    deleted = true;
    if (listener) {
        listener->closed();
    }
}
void InputPanelV1Window::setHidden(bool hide)
{
    if (hidden != hide) {
        record("hidden", hidden = hide);
        if (listener) {
            listener->updateInputPanelState();
            listener->updateVisible();
        }
    }
}
void InputPanelV1Window::resetPosition()
{
    record("place");
    if (frame != place) {
        frame = place;
        if (listener) {
            listener->updateInputPanelState();
        }
    }
}
void InputPanelV1Window::markAsMapped()
{
    if (!ready) {
        record("mapped");
        ready = true;
        if (listener) {
            listener->updateVisible();
        }
    }
}
