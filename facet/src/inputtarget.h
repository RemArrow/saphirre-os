/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/
#pragma once

#include "facet/target.h"
#include "window.h"
#include "workspace.h"

#include <algorithm>

namespace KWin
{

inline Facet::Sight sight(const Window *window)
{
    return {
        .deleted = window->isDeleted(),
        .here = window->isOnCurrentActivity() && window->isOnCurrentDesktop() && !window->isMinimized() && !window->isHidden() && !window->isHiddenByShowDesktop(),
        .ready = window->readyForPainting(),
        .lockScreen = window->isLockScreen(),
        .aboveLock = window->isInputMethod() || window->isLockScreenOverlay(),
        .client = window->isClient(),
    };
}

// The topmost window that counts for the search and for which the test is true.
template<typename Test>
Window *topmost(Facet::Search search, Test &&test)
{
    const QList<Window *> &stack = workspace()->stackingOrder();
    const auto found = std::find_if(stack.crbegin(), stack.crend(), [&](Window *window) {
        return Facet::facet_target_counts(sight(window), search) && test(window);
    });
    return found == stack.crend() ? nullptr : *found;
}

}
