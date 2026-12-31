/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "effect/effect.h"
#include "effect/timeline.h"
#include "facet/aside.h"

namespace KWin
{

class KscreenEffect : public Effect
{
    Q_OBJECT

public:
    KscreenEffect();

    void prePaintScreen(ScreenPrePaintData &data) override;
    void postPaintScreen() override;
    void prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data) override;
    bool paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data) override;

    void reconfigure(ReconfigureFlags flags) override;
    bool isActive() const override;

    int requestedEffectChainPosition() const override
    {
        return 99;
    }

private:
    struct ScreenState
    {
        TimeLine m_timeLine;
        Facet::ScreenLight m_state = Facet::ScreenLight::On;
    };

    void setState(ScreenState &state, Facet::ScreenLight newState);
    void dpmsChanged(std::chrono::milliseconds animationTime);
    bool isScreenActive(LogicalOutput *screen) const;

    QHash<LogicalOutput *, ScreenState> m_states;
    LogicalOutput *m_currentScreen = nullptr;
};

} // namespace KWin
