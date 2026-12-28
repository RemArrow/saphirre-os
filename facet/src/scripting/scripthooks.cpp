/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2010 Rohan Prabhu <rohan@rohanprabhu.com>
    SPDX-FileCopyrightText: 2011, 2012 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2018 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "scripthooks.h"
#include "effect/effecthandler.h"
#include "facet/scripting.h"
#include "screenedge.h"
#include "workspace.h"

#include <KGlobalAccel>
#include <QAction>
#include <QJSEngine>

namespace KWin
{

ScriptHooks::ScriptHooks(Kind kind, QObject *owner, QJSEngine *engine, const char *slot)
    : m_kind(kind)
    , m_owner(owner)
    , m_engine(engine)
    , m_slot(slot)
{
}

bool ScriptHooks::addShortcut(const QString &name, const QString &text, const QString &keys, const QJSValue &callback)
{
    if (!callback.isCallable()) {
        m_engine->throwError(QStringLiteral("Shortcut handler must be callable"));
        return false;
    }
    QAction *action = new QAction(m_owner);
    action->setObjectName(name);
    action->setText(text);
    KGlobalAccel::self()->setShortcut(action, {QKeySequence(keys)});
    QObject::connect(action, &QAction::triggered, m_owner, [engine = m_engine, action, callback]() {
        QJSValue(callback).call({engine->toScriptValue(action)});
    });
    return true;
}

bool ScriptHooks::add(Callbacks &callbacks, int edge, const QJSValue &callback, const std::function<void()> &reserve)
{
    switch (Facet::facet_script_edge({.callable = callback.isCallable(), .touch = false, .known = callbacks.contains(edge), .effect = m_kind == Kind::Effect})) {
    case Facet::EdgeAnswer::Refused:
        return false;
    case Facet::EdgeAnswer::NotCallable:
        m_engine->throwError(QStringLiteral("Screen edge handler must be callable"));
        return false;
    case Facet::EdgeAnswer::First:
        reserve();
        break;
    case Facet::EdgeAnswer::Another:
        break;
    }
    callbacks[edge].append(callback);
    return true;
}

bool ScriptHooks::addEdge(int edge, const QJSValue &callback)
{
    return add(m_edges, edge, callback, [&]() {
        workspace()->screenEdges()->reserve(ElectricBorder(edge), m_owner, m_slot);
    });
}

bool ScriptHooks::removeEdge(int edge)
{
    if (!m_edges.remove(edge)) {
        return false;
    }
    workspace()->screenEdges()->unreserve(ElectricBorder(edge), m_owner);
    return true;
}

bool ScriptHooks::addTouchEdge(int edge, const QJSValue &callback)
{
    switch (Facet::facet_script_edge({.callable = callback.isCallable(), .touch = true, .known = m_touchEdges.contains(edge), .effect = m_kind == Kind::Effect})) {
    case Facet::EdgeAnswer::NotCallable:
        m_engine->throwError(QStringLiteral("Touch screen edge handler must be callable"));
        return false;
    case Facet::EdgeAnswer::First:
        break;
    default:
        return false;
    }
    QAction *action = new QAction(m_owner);
    QObject::connect(action, &QAction::triggered, m_owner, [callback]() {
        QJSValue(callback).call();
    });
    workspace()->screenEdges()->reserveTouch(ElectricBorder(edge), action);
    m_touchEdges.insert(edge, action);
    return true;
}

bool ScriptHooks::removeTouchEdge(int edge)
{
    QAction *action = m_touchEdges.take(edge);
    delete action;
    return action;
}

// What is called can ask for more edges, give this one back or unload its script. So this needs a list of its own, and
// nothing of the script may be used after it.
static void callAll(const QJSValueList callbacks, const auto &arguments)
{
    for (const QJSValue &callback : callbacks) {
        QJSValue(callback).call(arguments());
    }
}

bool ScriptHooks::callEdge(int edge) const
{
    const bool known = m_edges.contains(edge);
    callAll(m_edges.value(edge), []() {
        return QJSValueList();
    });
    return known;
}

bool ScriptHooks::addRealtimeEdge(int edge, const QJSValue &callback)
{
    return add(m_realtimeEdges, edge, callback, [&]() {
        QAction *action = new QAction(m_owner);
        QObject::connect(action, &QAction::triggered, m_owner, [this, edge]() {
            callAll(m_realtimeEdges.value(edge), [=]() {
                return QJSValueList{edge};
            });
        });
        effects->registerRealtimeTouchBorder(ElectricBorder(edge), action, [this](ElectricBorder border, const QPointF &progress, LogicalOutput *screen) {
            callAll(m_realtimeEdges.value(border), [engine = m_engine, border, progress, screen]() {
                QJSValue delta = engine->newObject();
                delta.setProperty("width", progress.x());
                delta.setProperty("height", progress.y());
                return QJSValueList{border, delta, engine->newQObject(screen)};
            });
        });
    });
}

} // namespace KWin
