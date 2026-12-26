// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// What only KDE's C++ library can do so far.
#pragma once
#include <KLocalizedQmlContext>
#include <QQmlApplicationEngine>

/// Themes have texts, and use KDE's functions to translate them.
inline void translate(QQmlApplicationEngine &engine)
{
    KLocalization::setupLocalizedContext(&engine);
}
