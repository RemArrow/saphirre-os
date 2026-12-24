// What the comparisons have in common.
#pragma once
#include <chrono>
#include <cstdio>
#include <random>

inline std::mt19937 dice(20261224);
inline int roll(int sides) { return dice() % sides; }
inline double roll(double from, double to) { return std::uniform_real_distribution(from, to)(dice); }

inline int differences = 0;

// The best of several attempts, because everything else on the computer only makes it slower.
template<typename F>
double nanoseconds(F &&work)
{
    double best = 1e18;
    for (int attempt = 0; attempt < 15; ++attempt) {
        int rounds = 0;
        const auto start = std::chrono::steady_clock::now();
        std::chrono::duration<double, std::nano> spent;
        do {
            for (int i = 0; i < 50; ++i) {
                work();
            }
            rounds += 50;
            spent = std::chrono::steady_clock::now() - start;
        } while (spent.count() < 4e6);
        best = std::min(best, spent.count() / rounds);
    }
    return best;
}

// Makes the compiler believe that someone looks at this.
template<typename T>
void keep(const T &value)
{
    asm volatile("" : : "g"(&value) : "memory");
}

inline void printTimesHeader() { printf("%-32s %12s %12s\n", "", "original", "ours"); }
inline void printTimes(const char *name, double before, double after)
{
    printf("%-32s %9.0f ns %9.0f ns  %+4.0f %%\n", name, before, after, (after / before - 1) * 100);
}
