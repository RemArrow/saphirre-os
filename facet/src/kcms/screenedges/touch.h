/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Lucas Murray <lmurray@undefinedfire.com>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include "edgespage.h"

namespace KWin
{

class KWinTouchScreenData;
class KWinTouchScreenEdgeConfigForm;

class KWinScreenEdgesConfig : public EdgesPage
{
    Q_OBJECT

public:
    explicit KWinScreenEdgesConfig(QObject *parent, const KPluginMetaData &data);
    ~KWinScreenEdgesConfig() override;

public Q_SLOTS:
    void save() override;
    void load() override;
    void defaults() override;

private:
    KWinTouchScreenEdgeConfigForm *m_form;
    KWinTouchScreenData *m_data;
};

} // namespace
