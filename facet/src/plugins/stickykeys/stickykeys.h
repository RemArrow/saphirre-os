/*
    SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include "plugin.h"

#include "facet/keys.h"
#include "input.h"
#include "input_event.h"

namespace KWin
{

class StickyKeysFilter : public Plugin, public InputEventFilter
{
    Q_OBJECT

public:
    explicit StickyKeysFilter();

    bool keyboardKey(KeyboardKeyEvent *event) override;
    bool pointerButton(PointerButtonEvent *event) override;

private:
    void loadConfig(const KConfigGroup &group);
    void apply(const Facet::StickyChanges &changes);

    KConfigWatcher::Ptr m_configWatcher;
    Facet::StickyKeys m_keys;
};

}
