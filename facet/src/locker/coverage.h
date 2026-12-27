// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "locker.h"
#include "core/backendoutput.h"
#include "core/renderbackend.h"

namespace KWin
{
// Feedback belongs to the frame itself. An older frame may still be in
// flight when the desktop is hidden, and a submitted frame may be dropped.
class LockFeedback final : public PresentationFeedback
{
public:
    LockFeedback(uint64_t generation, BackendOutput *output)
        : m_generation(generation)
        , m_output(reinterpret_cast<uintptr_t>(output))
    {
    }

    void presented(OutputFrame *, std::chrono::nanoseconds, PresentationMode, PresentationFeedbackFlags) override
    {
        ScreenLocker::Locker::self()->presented(m_generation, m_output);
    }

private:
    const uint64_t m_generation;
    const uintptr_t m_output;
};
}
