/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2010 Rohan Prabhu <rohan@rohanprabhu.com>
    SPDX-FileCopyrightText: 2011, 2012 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include <QHash>
#include <QJSValue>

#include <functional>

class QAction;
class QJSEngine;

namespace KWin
{

/**
 * What a script or a scripted effect wants to hear about: shortcuts and the edges of the screen.
 */
class ScriptHooks
{
public:
    enum class Kind {
        Script,
        Effect,
    };
    /**
     * @param owner Gets the actions as children, and hears about edges in @p slot.
     */
    ScriptHooks(Kind kind, QObject *owner, QJSEngine *engine, const char *slot);

    bool addShortcut(const QString &name, const QString &text, const QString &keys, const QJSValue &callback);
    bool addEdge(int edge, const QJSValue &callback);
    bool removeEdge(int edge);
    bool addTouchEdge(int edge, const QJSValue &callback);
    bool removeTouchEdge(int edge);
    /**
     * Follows the finger all the way.
     */
    bool addRealtimeEdge(int edge, const QJSValue &callback);
    /**
     * Calls everything that the script has for the edge, and says whether that was anything.
     */
    bool callEdge(int edge) const;

private:
    using Callbacks = QHash<int, QJSValueList>;
    /**
     * Adds the callback if it may be added, and has the edge reserved if it's the first one for it.
     */
    bool add(Callbacks &callbacks, int edge, const QJSValue &callback, const std::function<void()> &reserve);

    Kind m_kind;
    QObject *m_owner;
    QJSEngine *m_engine;
    const char *m_slot;
    Callbacks m_edges;
    Callbacks m_realtimeEdges;
    QHash<int, QAction *> m_touchEdges;
};

} // namespace KWin
