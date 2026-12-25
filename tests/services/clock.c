// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Loaded into a program under test: the time of day is what the file $CLOCK says, a 64-bit number of nanoseconds.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static const volatile long long *now;

__attribute__((constructor)) static void start(void)
{
    const char *path = getenv("CLOCK");
    int file = path ? open(path, O_RDONLY | O_CLOEXEC) : -1;
    void *map = file < 0 ? MAP_FAILED : mmap(NULL, sizeof *now, PROT_READ, MAP_SHARED, file, 0);
    now = map == MAP_FAILED ? NULL : map;
}

int clock_gettime(clockid_t clock, struct timespec *t)
{
    if (!now || (clock != CLOCK_REALTIME && clock != CLOCK_REALTIME_COARSE)) {
        return syscall(SYS_clock_gettime, clock, t);
    }
    t->tv_sec = *now / 1000000000;
    t->tv_nsec = *now % 1000000000;
    return 0;
}

int gettimeofday(struct timeval *restrict t, void *restrict zone)
{
    struct timespec s;
    (void)zone;
    clock_gettime(CLOCK_REALTIME, &s);
    t->tv_sec = s.tv_sec;
    t->tv_usec = s.tv_nsec / 1000;
    return 0;
}

time_t time(time_t *t)
{
    struct timespec s;
    clock_gettime(CLOCK_REALTIME, &s);
    if (t) {
        *t = s.tv_sec;
    }
    return s.tv_sec;
}
