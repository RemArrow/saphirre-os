/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    When the kernel gets the next commit, and in which order, as rust/ffi/src/queue.rs offers it. Both files must say the
    same.
*/
#pragma once

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{

// All times are nanoseconds of the monotonic clock.
struct Pace
{
    int64_t lastFlip = 0;
    int64_t target = 0; // when the next commit should be on the screen
    int64_t interval = 1'000'000'000 / 60; // between two pictures at the highest rate
    // How long before the target the kernel gets the commit: a fixed part, and one that grows as soon as a commit was late.
    int64_t margin = 0;
    int64_t fixedMargin = 0;
    int64_t extraMargin = 1'000'000;
    // What the last commit was like.
    bool vrr = false;
    bool tearing = false;
    int64_t underway = 0; // when the commit was sent that isn't on the screen yet, or 0
    uint32_t lost = 0; // how many in a row never got there
};

// What helps after a commit that never got to the screen
enum class Loss : uint32_t {
    None, // it isn't lost
    Modeset,
    LookAgain, // for what is connected, as modesets didn't help
    GoOn, // nothing does
};

struct Waiting
{
    bool readable; // its buffers can be read
    bool ready; // they can be, and it isn't meant for a later picture
    uint64_t planes; // which ones it changes, one bit for each
};

extern "C" {
// Refresh is how often in 1000 seconds.
void facet_pace_set_mode(Pace &pace, uint32_t refresh, int64_t vblank, int64_t minimum);
// There is a new commit. Returns when its buffers have to be ready.
int64_t facet_pace_added(Pace &pace, int64_t now);
void facet_pace_flipped(Pace &pace, int64_t at, bool waiting, int64_t now);
// Nothing was ready in time.
void facet_pace_postpone(Pace &pace);
// The kernel has taken a commit. Below 0, vrr is not known.
void facet_pace_sent(Pace &pace, int64_t now, int vrr, bool tearing);
// The kernel will not say anymore that the last commit is on the screen. The second one also stops waiting for it.
bool facet_pace_is_lost(const Pace &pace, int64_t now);
Loss facet_pace_give_up(Pace &pace, int64_t now);

// Says for each commit whether it becomes one with those before it.
void facet_queue_join(const Waiting *waiting, size_t len, bool *joined);
// Writes a new order, in which commits that are ready are before others that aren't if the driver agrees, and returns how
// many at its beginning become one. Test asks the driver about commits as if they were one. If more is true, they are those
// of the last question and one more.
size_t facet_queue_reorder(const Waiting *waiting, size_t len, size_t *order, void *context, bool (*test)(void *context, const size_t *numbers, size_t count, bool more));
}

}
