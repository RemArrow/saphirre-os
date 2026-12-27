// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <cstddef>
#include <cstdint>

namespace ScreenLocker
{
struct Policy;
struct Settings {
    double minutes;
    int graceSeconds;
    bool automatic, lock, password, resume, start;
};
enum class Event {
    Startup, Immediate, Delayed, Shortcut, Idle, Activity, Sleep, Wake, SolidSuspend,
    Connected, Disconnected, Unlock, Success, Failure, Window, Timer,
};
struct Plan {
    bool lock, unlock, terminate, kill, signal, emergency;
    bool launch, ours, immediate, noLock, software;
    int grace;
};

extern "C" {
Policy *facet_locker_new(uint32_t seed);
void facet_locker_free(Policy *);
void facet_locker_configure(Policy *, Settings);
Plan facet_locker_event(Policy *, Event, uint64_t now, bool installed);
Event facet_locker_exit(int code, bool normal);
bool facet_locker_active(const Policy *);
uint32_t facet_locker_time(const Policy *, uint64_t now);
uint64_t facet_locker_acquiring(const Policy *);
void facet_locker_outputs(Policy *, uint64_t now, const uintptr_t *on, size_t);
void facet_locker_presented(Policy *, uint64_t generation, uintptr_t output);
bool facet_locker_delay(const Policy *);
int facet_locker_timer(const Policy *, uint64_t now);
int facet_locker_idle(const Policy *);
void facet_locker_power(Policy *, bool inhibited);
uint32_t facet_locker_inhibit(Policy *, const char *client);
size_t facet_locker_count(const Policy *);
bool facet_locker_power_reply(Policy *, uint32_t cookie, uint32_t power);
int64_t facet_locker_take_power(Policy *, uint32_t cookie);
bool facet_locker_release(Policy *, uint32_t cookie);
size_t facet_locker_vanished(Policy *, const char *client, uint32_t *cookies, size_t capacity);
bool facet_locker_allowed(const char *component, const char *name);
int facet_locker_shortcut(int key, int modifiers, int shift, bool allowShift);
}
}
