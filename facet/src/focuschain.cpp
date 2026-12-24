/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2012 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "focuschain.h"
#include "facet/policy.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"

namespace KWin
{

FocusChain::FocusChain()
    : m_focus(Facet::facet_focus_new())
{
}

FocusChain::~FocusChain()
{
    Facet::facet_focus_free(m_focus);
}

void FocusChain::remove(Window *window)
{
    Facet::facet_focus_remove(m_focus, uintptr_t(window));
}

void FocusChain::addDesktop(VirtualDesktop *desktop)
{
    Facet::facet_focus_desktop(m_focus, uintptr_t(desktop), true);
}

void FocusChain::removeDesktop(VirtualDesktop *desktop)
{
    Facet::facet_focus_desktop(m_focus, uintptr_t(desktop), false);
}

static Facet::Candidate candidate(uintptr_t id, uintptr_t screen, bool activation, bool separate)
{
    auto window = reinterpret_cast<Window *>(id);
    auto output = reinterpret_cast<LogicalOutput *>(screen);
    return {window->isShown(), window->isOnCurrentActivity(), !activation && window->isOnCurrentDesktop(),
            separate && (activation ? window->output() == output : window->isOnOutput(output))};
}

Window *FocusChain::getForActivation(VirtualDesktop *desktop) const
{
    return getForActivation(desktop, workspace()->activeOutput());
}

Window *FocusChain::getForActivation(VirtualDesktop *desktop, LogicalOutput *output) const
{
    return reinterpret_cast<Window *>(Facet::facet_focus_select(m_focus, uintptr_t(desktop), 0, true, m_separateScreenFocus, uintptr_t(output), candidate));
}

void FocusChain::update(Window *window, FocusChain::Change change)
{
    const Facet::FocusWindow state{uintptr_t(window), window->wantsTabFocus(), window->isDeleted()};
    const auto desktops = window->desktops();
    const auto current = state.tabFocus && desktops.isEmpty() ? VirtualDesktopManager::self()->currentDesktop(window->output()) : nullptr;
    Facet::facet_focus_update(m_focus, state, change, uintptr_t(m_activeWindow), uintptr_t(current), desktops.constData(), desktops.size());
}

static void moveRelative(Facet::Focus *focus, Window *window, Window *reference, bool before)
{
    const auto desktops = window->desktops();
    const Facet::FocusWindow state{uintptr_t(window), window->wantsTabFocus(), window->isDeleted()};
    Facet::facet_focus_move(focus, state, uintptr_t(reference), before, desktops.constData(), desktops.size(), [](uintptr_t a, uintptr_t b) {
        return Window::belongToSameApplication(reinterpret_cast<Window *>(a), reinterpret_cast<Window *>(b));
    });
}

void FocusChain::moveAfterWindow(Window *window, Window *reference)
{
    moveRelative(m_focus, window, reference, false);
}

void FocusChain::moveBeforeWindow(Window *window, Window *reference)
{
    moveRelative(m_focus, window, reference, true);
}

Window *FocusChain::firstMostRecentlyUsed() const
{
    return reinterpret_cast<Window *>(Facet::facet_focus_first(m_focus));
}

Window *FocusChain::nextMostRecentlyUsed(Window *reference) const
{
    return reinterpret_cast<Window *>(Facet::facet_focus_next(m_focus, uintptr_t(reference)));
}

bool FocusChain::isUsableFocusCandidate(Window *window, Window *prev) const
{
    const auto output = prev ? prev->output() : workspace()->activeOutput();
    return Facet::facet_focus_usable(candidate(uintptr_t(window), uintptr_t(output), false, m_separateScreenFocus), window == prev, m_separateScreenFocus);
}

Window *FocusChain::nextForDesktop(Window *reference, VirtualDesktop *desktop) const
{
    const auto output = reference ? reference->output() : workspace()->activeOutput();
    return reinterpret_cast<Window *>(Facet::facet_focus_select(m_focus, uintptr_t(desktop), uintptr_t(reference), false, m_separateScreenFocus, uintptr_t(output), candidate));
}

bool FocusChain::contains(Window *window) const
{
    return Facet::facet_focus_contains(m_focus, uintptr_t(window), 0, true);
}

bool FocusChain::contains(Window *window, VirtualDesktop *desktop) const
{
    return Facet::facet_focus_contains(m_focus, uintptr_t(window), uintptr_t(desktop), false);
}

} // namespace

#include "moc_focuschain.cpp"
