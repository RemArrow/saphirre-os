/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// SELI zmenit doc

/*

 This file contains things relevant to stacking order and layers.

 Design:

 Normal unconstrained stacking order, as requested by the user (by clicking
 on windows to raise them, etc.), is in Workspace::unconstrained_stacking_order.
 That list shouldn't be used at all, except for building
 Workspace::stacking_order. The building is done
 in Workspace::constrainedStackingOrder(). Only Workspace::stackingOrder() should
 be used to get the stacking order, because it also checks the stacking order
 is up to date.
 All clients are also stored in Workspace::clients (except for isDesktop() clients,
 as those are very special, and are stored in Workspace::desktops), in the order
 the clients were created.

 Every window has one layer assigned in which it is. There are 7 layers,
 from bottom : DesktopLayer, BelowLayer, NormalLayer, DockLayer, AboveLayer, NotificationLayer,
 ActiveLayer, CriticalNotificationLayer, and OnScreenDisplayLayer (see also NETWM sect.7.10.).
 The layer a window is in depends on the window type, and on other things like whether the window
 is active. We extend the layers provided in NETWM by the NotificationLayer, OnScreenDisplayLayer,
 and CriticalNotificationLayer.
 The NoficationLayer contains notification windows which are kept above all windows except the active
 fullscreen window. The CriticalNotificationLayer contains notification windows which are important
 enough to keep them even above fullscreen windows. The OnScreenDisplayLayer is used for eg. volume
 and brightness change feedback and is kept above all windows since it provides immediate response
 to a user action.

 NET::Splash clients belong to the Normal layer. NET::TopMenu clients
 belong to Dock layer. Clients that are both NET::Dock and NET::KeepBelow
 are in the Normal layer in order to keep the 'allow window to cover
 the panel' Kicker setting to work as intended (this may look like a slight
 spec violation, but a) I have no better idea, b) the spec allows adjusting
 the stacking order if the WM thinks it's a good idea . We put all
 NET::KeepAbove above all Docks too, even though the spec suggests putting
 them in the same layer.

 Most transients are in the same layer as their mainwindow,
 see Workspace::constrainedStackingOrder(), they may also be in higher layers, but
 they should never be below their mainwindow.

 Currently the things that affect client in which layer a client
 belongs: KeepAbove/Keep Below flags, window type, fullscreen
 state and whether the client is active, mainclient (transiency).

 Make sure updateStackingOrder() is called in order to make
 Workspace::stackingOrder() up to date and propagated to the world.
 Using Workspace::blockStackingUpdates() (or the StackingUpdatesBlocker
 helper class) it's possible to temporarily disable updates
 and the stacking order will be updated once after it's allowed again.

*/

#include "compositor.h"
#include "cursor.h"
#include "facet/restack.h"
#include "focuschain.h"
#include "internalwindow.h"
#include "rules.h"
#include "screenedge.h"
#include "tabbox/tabbox.h"
#include "utils/common.h"
#include "virtualdesktops.h"
#include "wayland_server.h"
#include "workspace.h"
#if KWIN_BUILD_X11
#include "group.h"
#include "netinfo.h"
#include "x11window.h"
#endif

#include <array>

#include <QDebug>
#include <QVarLengthArray>

namespace KWin
{

//*******************************
// Workspace
//*******************************

void Workspace::updateStackingOrder(bool propagate_new_windows)
{
    if (m_blockStackingUpdates > 0) {
        if (propagate_new_windows) {
            m_blockedPropagatingNewWindows = true;
        }
        return;
    }
    QList<Window *> new_stacking_order = constrainedStackingOrder();
    bool changed = (force_restacking || new_stacking_order != stacking_order);
    force_restacking = false;
    stacking_order = new_stacking_order;
    if (changed || propagate_new_windows) {
#if KWIN_BUILD_X11
        propagateWindows(propagate_new_windows);
#endif

        for (int i = 0; i < stacking_order.size(); ++i) {
            stacking_order[i]->setStackingOrder(i);
        }

        Q_EMIT stackingOrderChanged();
    }
}

#if KWIN_BUILD_X11

/**
 * Propagates the managed windows to the world.
 * Called ONLY from updateStackingOrder().
 */
void Workspace::propagateWindows(bool propagate_new_windows)
{
    if (!rootInfo()) {
        return;
    }
    // Stack all windows under the support window. The support window is
    // not used for anything (besides the NETWM property), and it's not shown,
    // but it was lowered after kwin startup. Stacking all windows below
    // it ensures that no window will be ever shown above override-redirect
    // windows (e.g. popups).
    QVarLengthArray<Facet::Mapped, 64> mapped;
    QList<xcb_window_t> clients;
    for (const Window *window : std::as_const(stacking_order)) {
        const auto x11Window = qobject_cast<const X11Window *>(window);
        if (x11Window && !x11Window->isDeleted() && !x11Window->isUnmanaged()) {
            mapped.append({x11Window->window(), x11Window->hiddenPreview()});
            clients.append(x11Window->window());
        }
    }
    QList<xcb_window_t> newWindowStack(mapped.size() + manual_overlays.size() + 2);
    Facet::facet_stack_server(mapped.data(), mapped.size(), manual_overlays.constData(), manual_overlays.size(),
                              rootInfo()->supportWindow(), *m_guardWindow, newWindowStack.data());

    // TODO isn't it too inefficient to restack always all windows?
    // TODO don't restack not visible windows?
    Xcb::restackWindows(newWindowStack);

    if (propagate_new_windows) {
        QList<xcb_window_t> all = manual_overlays;
        for (const Window *window : std::as_const(m_windows)) {
            if (const auto x11Window = qobject_cast<const X11Window *>(window); x11Window && !x11Window->isUnmanaged()) {
                all.append(x11Window->window());
            }
        }
        rootInfo()->setClientList(all.constData(), all.size());
    }
    clients += manual_overlays;
    rootInfo()->setClientListStacking(clients.constData(), clients.size());
}
#endif

static Facet::Layered layered(const Window *window)
{
    uintptr_t group = 0;
#if KWIN_BUILD_X11
    if (const auto x11Window = qobject_cast<const X11Window *>(window)) {
        group = reinterpret_cast<uintptr_t>(x11Window->group());
    }
#endif
    return {reinterpret_cast<uintptr_t>(window), uint32_t(window->layer()), group, reinterpret_cast<uintptr_t>(window->output())};
}

// Without a desktop, the current one of the window's own screen counts.
static Facet::Stacked stacked(const Window *window, VirtualDesktop *desktop, LogicalOutput *output, bool pointer = false)
{
    if (!window->isClient() || window->isDeleted()) { // has nothing left to ask
        return {.at = layered(window)};
    }
    return {
        .at = layered(window),
        .managed = true,
        .shown = window->isShown(),
        .desktop = desktop ? window->isOnDesktop(desktop) : window->isOnCurrentDesktop(),
        .activity = window->isOnCurrentActivity(),
        .screen = !output || window->output() == output,
        .touches = !output || window->isOnOutput(output),
        .wallpaper = window->isDesktop(),
        .normal = window->wantsTabFocus() && !window->isSpecialWindow(),
        .pointer = pointer && window->frameGeometry().contains(Cursors::self()->mouse()->pos()),
    };
}

Window *Workspace::topmost(const QList<Window *> &stack, Facet::StackSearch wanted, VirtualDesktop *desktop, LogicalOutput *output) const
{
    const auto found = std::find_if(stack.crbegin(), stack.crend(), [&](const Window *window) {
        return Facet::facet_stack_fits(stacked(window, desktop, output, wanted == Facet::StackSearch::Pointer), wanted);
    });
    return found == stack.crend() ? nullptr : *found;
}

/**
 * Returns topmost visible window. Windows on the dock, the desktop
 * or of any other special kind are excluded. Also if the window
 * doesn't accept focus it's excluded.
 */
// TODO misleading name for this method, too many slightly different ways to use it
Window *Workspace::topWindowOnDesktop(VirtualDesktop *desktop, LogicalOutput *output, bool unconstrained, bool only_normal) const
{
    // TODO    Q_ASSERT( block_stacking_updates == 0 );
    return topmost(unconstrained ? unconstrained_stacking_order : stacking_order, only_normal ? Facet::StackSearch::Normal : Facet::StackSearch::Any, desktop, output);
}

Window *Workspace::findDesktop(VirtualDesktop *desktop, LogicalOutput *output) const
{
    // TODO    Q_ASSERT( block_stacking_updates == 0 );
    return topmost(stacking_order, Facet::StackSearch::Wallpaper, desktop, output);
}

bool Workspace::areConstrained(const Window *below, const Window *above) const
{
    return Facet::facet_constraints_applies(m_constraints.get(), reinterpret_cast<uintptr_t>(below), reinterpret_cast<uintptr_t>(above));
}

void Workspace::raiseOrLowerWindow(Window *window)
{
    if (!window->isOnCurrentDesktop()) {
        return;
    }

    VirtualDesktop *desktop = VirtualDesktopManager::self()->currentDesktop(window->output());
    LogicalOutput *output = options->isSeparateScreenFocus() ? window->output() : nullptr;
    QVarLengthArray<Facet::Stacked, 64> windows;
    for (const Window *other : std::as_const(unconstrained_stacking_order)) {
        windows.append(stacked(other, desktop, output));
    }
    if (Facet::facet_stack_uncovered(m_constraints.get(), windows.data(), windows.size(), reinterpret_cast<uintptr_t>(window))) {
        lowerWindow(window);
    } else {
        raiseWindow(window);
    }
}

void Workspace::lowerWindow(Window *window, bool nogroup)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::lowerWindow: closed window" << window << "cannot be restacked";
        return;
    }

    window->cancelAutoRaise();

    StackingUpdatesBlocker blocker(this);

    if (nogroup || (!window->isTransient() && window->transients().isEmpty())) {
        unconstrained_stacking_order.removeAll(window);
        unconstrained_stacking_order.prepend(window);
    } else {
        const auto mainWindows = window->allMainWindows();
        QList<Window *> windows{mainWindows.isEmpty() ? window : ensureStackingOrder(mainWindows).front()};
        for (int i = 0; i < windows.size(); ++i) {
            windows << windows[i]->transients();
        }
        windows = ensureStackingOrder(windows);
        for (int i = windows.size() - 1; i >= 0; --i) {
            lowerWindow(windows[i], true);
        }
    }
}

// What matters about the windows that another one goes between, with those that belong to a program.
template<typename F>
static QVarLengthArray<Facet::Neighbor, 64> neighbors(const QList<Window *> &windows, F related)
{
    QVarLengthArray<Facet::Neighbor, 64> ret;
    for (const Window *window : windows) {
        int32_t session = -1;
#if KWIN_BUILD_X11
        if (const auto x11Window = qobject_cast<const X11Window *>(window)) {
            session = x11Window->sessionStackingOrder();
        }
#endif
        ret.append({reinterpret_cast<uintptr_t>(window), uint32_t(window->layer()), session,
                    window->isClient(), window->isDeleted(), window->isClient() && related(window)});
    }
    return ret;
}

static QVarLengthArray<Facet::Neighbor, 64> neighborsOf(const Window *window, const QList<Window *> &windows)
{
    return neighbors(windows, [window](const Window *other) {
        return !other->isDeleted() && Window::belongToSameApplication(other, window);
    });
}

void Workspace::lowerWindowWithinApplication(Window *window)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::lowerWindowWithinApplication: closed window" << window << "cannot be restacked";
        return;
    }

    window->cancelAutoRaise();

    StackingUpdatesBlocker blocker(this);

    unconstrained_stacking_order.removeAll(window);
    // first try to put it below the bottom-most window of the application
    const auto others = neighborsOf(window, unconstrained_stacking_order);
    unconstrained_stacking_order.insert(Facet::facet_stack_below_program(others.data(), others.size()), window);
    // ignore mainwindows
}

void Workspace::raiseWindow(Window *window, bool nogroup)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::raiseWindow: closed window" << window << "cannot be restacked";
        return;
    }

    window->cancelAutoRaise();

    StackingUpdatesBlocker blocker(this);

    if (!nogroup && window->isTransient()) {
        QList<Window *> transients;
        Window *transient_parent = window;
        while ((transient_parent = transient_parent->transientFor())) {
            transients.prepend(transient_parent);
        }
        for (const auto &transient_parent : std::as_const(transients)) {
            raiseWindow(transient_parent, true);
        }
    }

    unconstrained_stacking_order.removeAll(window);
    unconstrained_stacking_order.append(window);
}

void Workspace::raiseWindowWithinApplication(Window *window)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::raiseWindowWithinApplication: closed window" << window << "cannot be restacked";
        return;
    }

    window->cancelAutoRaise();

    StackingUpdatesBlocker blocker(this);
    // ignore mainwindows

    // first try to put it above the top-most window of the application
    const auto others = neighborsOf(window, unconstrained_stacking_order);
    const auto above = Facet::facet_stack_above_program(others.data(), others.size(), reinterpret_cast<uintptr_t>(window));
    if (above >= 0) { // otherwise don't lower it just because it asked to be raised
        Window *other = unconstrained_stacking_order[above];
        unconstrained_stacking_order.removeAll(window);
        unconstrained_stacking_order.insert(unconstrained_stacking_order.indexOf(other) + 1, window);
    }
}

#if KWIN_BUILD_X11
void Workspace::raiseWindowRequest(Window *window, NET::RequestSource src, xcb_timestamp_t timestamp)
{
    if (src == NET::FromTool || allowFullClientRaising(window, timestamp)) {
        raiseWindow(window);
    } else {
        raiseWindowWithinApplication(window);
        window->demandAttention();
    }
}

void Workspace::lowerWindowRequest(X11Window *window, NET::RequestSource src, xcb_timestamp_t /*timestamp*/)
{
    // If the window has support for all this focus stealing prevention stuff,
    // do only lowering within the application, as that's the more logical
    // variant of lowering when application requests it.
    // No demanding of attention here of course.
    if (src == NET::FromTool || !window->hasUserTimeSupport()) {
        lowerWindow(window);
    } else {
        lowerWindowWithinApplication(window);
    }
}
#endif

void Workspace::stackBelow(Window *window, Window *reference)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::stackBelow: closed window" << window << "cannot be restacked";
        return;
    }

    Q_ASSERT(unconstrained_stacking_order.contains(reference));
    if (reference == window) {
        return;
    }

    unconstrained_stacking_order.removeAll(window);
    unconstrained_stacking_order.insert(unconstrained_stacking_order.indexOf(reference), window);

    m_focusChain->moveAfterWindow(window, reference);
    updateStackingOrder();
}

void Workspace::stackAbove(Window *window, Window *reference)
{
    if (window->isDeleted()) {
        qCWarning(KWIN_CORE) << "Workspace::stackAbove: closed window" << window << "cannot be restacked";
        return;
    }

    Q_ASSERT(unconstrained_stacking_order.contains(reference));
    if (reference == window) {
        return;
    }

    unconstrained_stacking_order.removeAll(window);
    unconstrained_stacking_order.insert(unconstrained_stacking_order.indexOf(reference) + 1, window);

    m_focusChain->moveBeforeWindow(window, reference);
    updateStackingOrder();
}

void Workspace::restackWindowUnderActive(Window *window)
{
    if (!m_activeWindow || m_activeWindow == window || m_activeWindow->layer() != window->layer()) {
        raiseWindow(window);
        return;
    }

    Window *reference = m_activeWindow;
    if (!Window::belongToSameApplication(reference, window)) {
        // put in the stacking order below _all_ windows belonging to the active application
        const auto others = neighbors(unconstrained_stacking_order, [reference](const Window *other) {
            return Window::belongToSameApplication(reference, other);
        });
        const auto lowest = Facet::facet_stack_lowest_active(others.data(), others.size(), uint32_t(window->layer()));
        if (lowest >= 0) {
            reference = unconstrained_stacking_order[lowest];
        }
    }

    stackBelow(window, reference);
}

#if KWIN_BUILD_X11
void Workspace::restoreSessionStackingOrder(X11Window *window)
{
    if (window->sessionStackingOrder() < 0) {
        return;
    }
    StackingUpdatesBlocker blocker(this);
    unconstrained_stacking_order.removeAll(window);
    const auto others = neighbors(unconstrained_stacking_order, [](const Window *) {
        return false;
    });
    unconstrained_stacking_order.insert(Facet::facet_stack_restored(others.data(), others.size(), window->sessionStackingOrder()), window);
}
#endif

/**
 * Returns a stacking order based upon \a list that fulfills certain contained.
 */
QList<Window *> Workspace::constrainedStackingOrder()
{
    QVarLengthArray<Facet::Layered, 64> windows;
    for (Window *window : std::as_const(unconstrained_stacking_order)) {
        windows.append(layered(window));
    }
    static_assert(sizeof(Window *) == sizeof(uintptr_t));
    QList<Window *> stacking(windows.size());
    Facet::facet_constraints_arrange(m_constraints.get(), windows.data(), windows.size(), reinterpret_cast<uintptr_t *>(stacking.data()));
    return stacking;
}

void Workspace::blockStackingUpdates(bool block)
{
    if (block) {
        if (m_blockStackingUpdates == 0) {
            m_blockedPropagatingNewWindows = false;
        }
        ++m_blockStackingUpdates;
    } else // !block
        if (--m_blockStackingUpdates == 0) {
            updateStackingOrder(m_blockedPropagatingNewWindows);
        }
}

// Every kind of window starts with the Window, so its address is the same.
template<class T>
static QList<T *> sorted(const QList<Window *> &stack, QList<T *> list)
{
    list.resize(Facet::facet_stack_sort(reinterpret_cast<const uintptr_t *>(stack.constData()), stack.size(), reinterpret_cast<uintptr_t *>(list.data()), list.size()));
    return list;
}

#if KWIN_BUILD_X11
// Ensure list is in stacking order
QList<X11Window *> Workspace::ensureStackingOrder(const QList<X11Window *> &list) const
{
    return sorted(stacking_order, list);
}
#endif

QList<Window *> Workspace::ensureStackingOrder(const QList<Window *> &list) const
{
    return sorted(stacking_order, list);
}

QList<Window *> Workspace::unconstrainedStackingOrder() const
{
    return unconstrained_stacking_order;
}

#if KWIN_BUILD_X11
bool Workspace::updateXStackingOrder()
{
    // we use our stacking order for managed windows, but X's for override-redirect windows
    Xcb::Tree tree(kwinApp()->x11RootWindow());
    if (tree.isNull()) {
        return false;
    }
    xcb_window_t *windows = tree.children();

    const auto count = tree.data()->children_len;
    bool changed = false;
    for (unsigned int i = 0; i < count; ++i) {
        auto window = findUnmanaged(windows[i]);
        if (window) {
            unconstrained_stacking_order.removeAll(window);
            unconstrained_stacking_order.append(window);
            changed = true;
        }
    }
    return changed;
}
#endif

} // namespace
