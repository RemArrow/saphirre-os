/*
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include "effect/effect.h"
#include "effect/effecthandler.h"
#include "effect/timeline.h"
#include "facet/notice.h"
#include "scene/item.h"

namespace KWin
{

// A notification that moves. It keeps a closed window for as long as it does.
struct NotificationAnimation
{
    explicit NotificationAnimation(EffectWindow *window);
    ~NotificationAnimation();

    void advance(RenderView *view);
    RectF dirtyArea() const;

    EffectWindow *window;
    ItemEffect effect;
    EffectWindowDeletedRef deletedRef;
    Facet::Notice notice = Facet::facet_notice_new();
    AnimationClock slideClock;
    AnimationClock wayClock;
};

class SlidingNotificationsEffect : public Effect
{
    Q_OBJECT

public:
    explicit SlidingNotificationsEffect();

    bool isActive() const override;
    int requestedEffectChainPosition() const override;
    bool blocksDirectScanout() const override;

    void prePaintWindow(RenderView *view, EffectWindow *window, WindowPrePaintData &data) override;
    bool paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceGeometry, WindowPaintData &data) override;
    void postPaintScreen() override;

    static bool supported();

private:
    void onWindowAdded(EffectWindow *window);
    void onWindowClosed(EffectWindow *window);
    void onWindowFrameGeometryChanged(EffectWindow *window, const RectF &oldGeometry);
    NotificationAnimation &animate(EffectWindow *window);

    std::unordered_map<EffectWindow *, std::unique_ptr<NotificationAnimation>> m_animations;
};

}
