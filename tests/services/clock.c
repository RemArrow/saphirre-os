// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Loaded into a program under test: the time of day is what the file $CLOCK says, a 64-bit number of nanoseconds.
// With $SPEED, everything else goes so many times faster. Programs that wait without the C library only notice when
// something wakes them, such as a message.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/futex.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static const volatile long long *now;
static long long speed = 1, start_time;

static long kernel(long number, long a, long b, long c, long d, long e, long f)
{
    register long r10 __asm__("r10") = d;
    register long r8 __asm__("r8") = e;
    register long r9 __asm__("r9") = f;
    long result;
    __asm__ volatile("syscall" : "=a"(result) : "a"(number), "D"(a), "S"(b), "d"(c), "r"(r10), "r"(r8), "r"(r9) : "rcx", "r11", "memory");
    if (result < 0 && result > -4096) {
        errno = (int)-result;
        return -1;
    }
    return result;
}

static long long number(const struct timespec *t) { return t->tv_sec * 1000000000LL + t->tv_nsec; }

static struct timespec parts(long long n) { return (struct timespec){n / 1000000000, n % 1000000000}; }

static long long real(clockid_t clock)
{
    struct timespec t;
    kernel(SYS_clock_gettime, clock, (long)&t, 0, 0, 0, 0);
    return number(&t);
}

// When this moment of the fast clock is for the kernel.
static struct timespec moment(const struct timespec *fast)
{
    long long now = real(CLOCK_MONOTONIC);
    long long left = number(fast) - (now + (now - start_time) * (speed - 1));
    return parts(now + (left > 0 ? left / speed : 0));
}

// Locks and other waiting: Rust and Qt ask the kernel with this function.
long syscall(long number, ...)
{
    va_list list;
    va_start(list, number);
    long a[6];
    for (int i = 0; i < 6; i++) {
        a[i] = va_arg(list, long);
    }
    va_end(list);
    struct timespec t;
    int what = (int)a[1] & FUTEX_CMD_MASK;
    if (number == SYS_futex && speed > 1 && a[3] && !(a[1] & FUTEX_CLOCK_REALTIME) && (what == FUTEX_WAIT_BITSET || what == FUTEX_WAIT)) {
        const struct timespec *time = (const struct timespec *)a[3];
        t = what == FUTEX_WAIT ? parts((time->tv_sec * 1000000000LL + time->tv_nsec) / speed) : moment(time);
        a[3] = (long)&t;
    }
    return kernel(number, a[0], a[1], a[2], a[3], a[4], a[5]);
}

int pthread_cond_clockwait(pthread_cond_t *condition, pthread_mutex_t *lock, clockid_t clock, const struct timespec *until)
{
    static int (*next)(pthread_cond_t *, pthread_mutex_t *, clockid_t, const struct timespec *);
    if (!next) {
        *(void **)&next = dlsym(RTLD_NEXT, "pthread_cond_clockwait");
    }
    struct timespec t;
    if (speed > 1 && clock == CLOCK_MONOTONIC) {
        t = moment(until);
        until = &t;
    }
    return next(condition, lock, clock, until);
}

__attribute__((constructor)) static void start(void)
{
    const char *path = getenv("CLOCK");
    int file = path ? open(path, O_RDONLY | O_CLOEXEC) : -1;
    void *map = file < 0 ? MAP_FAILED : mmap(NULL, sizeof *now, PROT_READ, MAP_SHARED, file, 0);
    now = map == MAP_FAILED ? NULL : map;
    const char *fast = getenv("SPEED");
    speed = fast ? atoll(fast) : 1;
    start_time = real(CLOCK_MONOTONIC);
}

int clock_gettime(clockid_t clock, struct timespec *t)
{
    if (speed > 1 && (clock == CLOCK_MONOTONIC || clock == CLOCK_MONOTONIC_COARSE || clock == CLOCK_MONOTONIC_RAW || clock == CLOCK_BOOTTIME)) {
        long long n = real(clock) + (real(CLOCK_MONOTONIC) - start_time) * (speed - 1);
        *t = parts(n);
        return 0;
    }
    if (!now || (clock != CLOCK_REALTIME && clock != CLOCK_REALTIME_COARSE)) {
        return (int)kernel(SYS_clock_gettime, clock, (long)t, 0, 0, 0, 0);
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

int ppoll(struct pollfd *files, nfds_t count, const struct timespec *time, const sigset_t *signals)
{
    struct timespec t;
    if (time) {
        t = parts((number(time) + speed - 1) / speed);
    }
    return (int)kernel(SYS_ppoll, (long)files, (long)count, time ? (long)&t : 0, (long)signals, _NSIG / 8, 0);
}

int poll(struct pollfd *files, nfds_t count, int time)
{
    struct timespec t = {time / 1000, time % 1000 * 1000000L};
    return ppoll(files, count, time < 0 ? NULL : &t, NULL);
}

int __ppoll_chk(struct pollfd *files, nfds_t count, const struct timespec *time, const sigset_t *signals, size_t size)
{
    (void)size;
    return ppoll(files, count, time, signals);
}

int __poll_chk(struct pollfd *files, nfds_t count, int time, size_t size)
{
    (void)size;
    return poll(files, count, time);
}
