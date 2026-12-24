/*
    SPDX-FileCopyrightText: 2025 Martin Riethmayer <ripper@freakmail.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include "facet/keys.h"
#include "input.h"
#include "plugin.h"

namespace KWin
{

class SlowKeysFilter : public Plugin, public InputEventFilter
{
    Q_OBJECT

public:
    explicit SlowKeysFilter();
    ~SlowKeysFilter() override;

    bool keyboardKey(KeyboardKeyEvent *event) override;

private:
    void loadConfig(const KConfigGroup &group);

    KConfigWatcher::Ptr m_configWatcher;
    Facet::SlowKeys *const m_keys;
    Facet::SlowBells m_bells;
    int m_delay = 0;
};

}
