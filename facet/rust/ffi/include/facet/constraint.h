/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What is wrong with a program's wish to hold the pointer, as rust/ffi/src/constraint.rs says it. Both files must say
    the same.
*/
#pragma once

#include <cstdint>

namespace KWin::Facet
{

enum class ConstraintRefusal : uint32_t {
    None,
    Taken,
    Lifetime,
};

extern "C" {
// `still`: held in one place, not only kept inside of a region. `lifetime` is the number that the program sent.
ConstraintRefusal facet_constraint_refusal(bool still, bool taken, uint32_t lifetime);
}

}
