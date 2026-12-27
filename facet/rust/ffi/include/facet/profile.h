/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What the raw tags of a screen's profile say, as rust/ffi/src/profile.rs offers it. Both files must say the same.
*/
#pragma once

#include <array>
#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// Matrices are written as QMatrix4x4 keeps them: 16 floats, column by column.

struct ProfileTable
{
    std::array<float, 16> matrix;
    std::array<uint8_t, 3> size; // how many colours it has in each direction
    bool hasMatrix;
    bool hasSize;
};

struct ProfileCalibration
{
    double darkest; // in nits, or 0 if nobody knows
    double brightest;
    std::array<float, 16> matrix;
    bool hasMatrix;
    size_t curveLen;
};

constexpr size_t profileSteps = 4096;

extern "C" {
// Each of these returns whether the tag is whole and of a known kind.
bool facet_profile_adaptation(const uint8_t *tag, size_t len, float *matrix);
bool facet_profile_table(const uint8_t *tag, size_t len, ProfileTable &table);
bool facet_profile_calibration(const uint8_t *tag, size_t len, ProfileCalibration &calibration);
// Writes the curve for red, green or blue, once it's clear how long it is.
void facet_profile_calibration_curve(const uint8_t *tag, size_t len, uint32_t channel, float *curve);

// Turns a brightness curve around, or returns false if nothing ever comes out of it.
bool facet_profile_invert(const std::array<uint16_t, 65536> &curve, std::array<uint16_t, profileSteps> &inverted);
}

}
