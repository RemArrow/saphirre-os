// A window for the tiles in tiles.inc. It writes down what they want of it.
#pragma once
#include <QList>

#include "core/rect.h"

using KWin::RectF;

struct Window
{
    int number = 0;
    RectF frame;
    bool resizable = true, popup = false, here = true, deleted = false;
    const void *wants = nullptr; // a tile
    QList<RectF> moves;
    int asked = 0, forgotten = 0;
    RectF moveResizeGeometry() const { return frame; }
    void moveResize(const RectF &to) { moves << to; }
    bool isDeleted() const { return deleted; }
    bool isResizable() const { return resizable; }
    bool isAppletPopup() const { return popup; }
    bool isOnDesktop(int) const { return here; }
    void requestTile(const void *tile) { wants = tile, ++asked; }
    const void *requestedTile() const { return wants; }
    void forgetTile(const void *) { ++forgotten; }
};
