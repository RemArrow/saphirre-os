// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QString>
#include <cstdint>

enum class Change : std::uint8_t;
struct Order;
void prepare();
void setup(const Order &);
void changed(int, Change, unsigned, const QString &);
void watch(int, int);
void retry(int, std::uint64_t, int);
