// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// What only C++ can do so far.
#pragma once
#include <KLocalizedQmlContext>
#include <KWindowEffects>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QWindow>

/// Themes know these things by their names, and use KDE's functions to translate their texts.
inline void prepare(QQmlApplicationEngine &engine, const QString &facts)
{
    KLocalization::setupLocalizedContext(&engine);
    const auto all = QJsonDocument::fromJson(facts.toUtf8()).object().toVariantMap();
    for (const auto &[name, value] : all.asKeyValueRange()) {
        engine.rootContext()->setContextProperty(name, value);
    }
}

inline void blur(QObject *window)
{
    if (auto w = qobject_cast<QWindow *>(window)) {
        KWindowEffects::enableBlurBehind(w, true);
    }
}
