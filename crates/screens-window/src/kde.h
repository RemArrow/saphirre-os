// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// What only C++ can do so far.
#pragma once
#include <KLocalizedQmlContext>
#include <Plasma/Plasma>
#include <QQmlApplicationEngine>

/// KDE's translations, and the look of the panel
inline void prepare(QQmlApplicationEngine &engine)
{
    KLocalization::setupLocalizedContext(&engine);
    Plasma::setupPlasmaStyle(&engine);
}
