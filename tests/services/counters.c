// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Counters of a graphics card that isn't there, for programs that read them (LD_PRELOAD). Nothing gets to the kernel.
// COUNTERS is a number that decides which counters there are and what they count, then how often they can be read, and
// where to write down what the program asks for: COUNTERS="4711 5 /tmp/log".
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/perf_event.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static uint64_t seed = 1;
static int times = 3, count, rounds;
static char place[256];
static struct { int file; uint64_t config, id, value; } all[2048];

static uint64_t mix(uint64_t n)
{
    n = (n ^ n >> 30) * 0xbf58476d1ce4e5b9u;
    n = (n ^ n >> 27) * 0x94d049bb133111ebu;
    return n ^ n >> 31;
}

__attribute__((constructor)) static void begin(void)
{
    const char *text = getenv("COUNTERS");
    unsigned long long number;
    if (text && sscanf(text, "%llu %d %255s", &number, &times, place) == 3)
        seed = number;
}

static void note(const char *form, ...)
{
    char text[512];
    va_list more;
    va_start(more, form);
    const int length = vsnprintf(text, sizeof text, form, more);
    va_end(more);
    const int file = open(place, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0666);
    if (write(file, text, length) != length)
        _exit(99);
    close(file);
}

// Which rights the program has at this moment
static void rights(const char *when)
{
    char line[256], permitted[64] = "", effective[64] = "";
    FILE *file = fopen("/proc/thread-self/status", "re");
    while (file && fgets(line, sizeof line, file)) {
        sscanf(line, "CapPrm: %63s", permitted);
        sscanf(line, "CapEff: %63s", effective);
    }
    if (file)
        fclose(file);
    note("rights %s %s %s\n", when, permitted, effective);
}

long syscall(long number, ...)
{
    static long (*real)(long, ...);
    long a[6];
    va_list more;
    va_start(more, number);
    for (int i = 0; i < 6; ++i)
        a[i] = va_arg(more, long);
    va_end(more);
    if (number != SYS_perf_event_open) {
        if (!real)
            real = (long (*)(long, ...))dlsym(RTLD_NEXT, "syscall");
        return real(number, a[0], a[1], a[2], a[3], a[4], a[5]);
    }
    const struct perf_event_attr *asked = (const void *)a[0];
    int group = -1;
    for (int i = 0; i < count; ++i)
        if (all[i].file == (int)a[3])
            group = i;
    if (!count)
        rights("open");
    note("open %u %llx %llx pid %d processor %d group %s flags %lx\n", asked->type, (unsigned long long)asked->config, (unsigned long long)asked->read_format, (int)a[1], (int)a[2], (int)a[3] == -1 ? "new" : group < 0 ? "wrong" : "first", a[4]);
    // Some cards don't have some of them. Engines of the newer driver end somewhere.
    const uint64_t chance = mix(seed ^ mix(asked->config));
    if (chance % 7 == 0 || (seed % 50 == 0) || count == 2048) {
        errno = ENOENT;
        return -1;
    }
    const int file = open("/dev/null", O_RDONLY | O_CLOEXEC);
    // Only those that belong together get numbers in the end, so an old number can come again.
    all[count].file = file, all[count].config = asked->config, all[count].id = 1000 + count, all[count].value = seed % 11 == 0 ? UINT64_MAX - 5000 : chance % 100000;
    ++count;
    return file;
}

int close(int file)
{
    for (int i = 0; i < count; ++i)
        if (all[i].file == file)
            all[i].file = -1;
    return syscall(SYS_close, file);
}

int ioctl(int file, unsigned long what, ...)
{
    va_list more;
    va_start(more, what);
    void *to = va_arg(more, void *);
    va_end(more);
    for (int i = 0; i < count; ++i)
        if (all[i].file == file && what == PERF_EVENT_IOC_ID) {
            *(uint64_t *)to = all[i].id;
            return 0;
        }
    return syscall(SYS_ioctl, file, what, to);
}

ssize_t read(int file, void *to, size_t room)
{
    int is_ours = 0, there = 0;
    for (int i = 0; i < count; ++i) {
        is_ours |= all[i].file == file;
        there += all[i].file != -1;
    }
    if (!is_ours)
        return syscall(SYS_read, file, to, room);
    if (!rounds)
        rights("read");
    if (rounds++ == times) {
        errno = EIO;
        return -1;
    }
    if (room < (2 + 2 * (size_t)there) * 8) {
        errno = ENOSPC;
        return -1;
    }
    uint64_t *out = to;
    // The time stands still now and then.
    static uint64_t now;
    now += mix(seed + rounds) % 9 ? 1000000000 + mix(seed * rounds) % 1000000 : 0;
    *out++ = there;
    *out++ = now;
    for (int i = 0; i < count; ++i) {
        if (all[i].file == -1)
            continue;
        const uint64_t step = mix(all[i].config + seed * 31 + rounds);
        // Mostly forwards
        all[i].value += step % 40 ? step % 1000000000 : -(step % 5000);
        *out++ = all[i].value;
        *out++ = all[i].id;
    }
    return (char *)out - (char *)to;
}

// Nobody waits a second here.
unsigned sleep(unsigned seconds)
{
    note("sleep %u\n", seconds);
    return 0;
}

int clock_nanosleep(clockid_t clock, int flags, const struct timespec *time, struct timespec *left)
{
    (void)clock, (void)flags, (void)left;
    note("sleep %ld\n", (long)time->tv_sec);
    return 0;
}

int nanosleep(const struct timespec *time, struct timespec *left)
{
    return clock_nanosleep(0, 0, time, left);
}
