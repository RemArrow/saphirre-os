/*
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include "renderbackend.h"
#include "renderloop.h"
#include "utils/precisetimer.h"

#include "facet/timing.h"

#include <QBasicTimer>

#include <fstream>
#include <optional>

namespace KWin
{

class SurfaceItem;
class OutputFrame;

class KWIN_EXPORT RenderLoopPrivate
{
public:
    static RenderLoopPrivate *get(RenderLoop *loop);
    explicit RenderLoopPrivate(RenderLoop *q, BackendOutput *output);

    void dispatch();

    void notifyFrameDropped();
    void notifyFrameCompleted(std::chrono::nanoseconds timestamp, std::optional<RenderTimeSpan> renderTime, PresentationMode mode, OutputFrame *frame);
    void notifyVblank(std::chrono::nanoseconds timestamp);

    RenderLoop *const q;
    BackendOutput *const output;
    std::optional<std::fstream> m_debugOutput;
    Facet::Loop loop = Facet::facet_loop_new({});
    PreciseTimer compositeTimer;
    QBasicTimer delayedVrrTimer;
};

} // namespace KWin
