/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include <QObject>
#include <QPoint>

#include <xcb/xcb.h>

namespace KWin
{

class SurfaceInterface;
class Window;

namespace Xwl
{

class Clipboard;
class Dnd;

/**
 * Interface class for all data sharing in the context of X selections
 * and Wayland's internal mechanism.
 *
 * Exists only once per Xwayland session.
 */
class DataBridge : public QObject
{
    Q_OBJECT

public:
    explicit DataBridge();

    bool dragMoveFilter(Window *target, const QPointF &position);

    Dnd *dnd() const
    {
        return m_dnd;
    }

    bool dispatchEvent(xcb_generic_event_t *event);

private:
    Clipboard *m_clipboard;
    Dnd *m_dnd;
    Clipboard *m_primary;
};

} // namespace Xwl
} // namespace KWin
