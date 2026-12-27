// Changes animations while they run: a new target, back again, at a fixed time, or straight to the end. Once with KWin's
// original functions and once with ours, which are cut out of animationeffect.cpp. Everything that happens to an animation
// is written down. Those that don't exist or are just ending have to stay as they are. See tests/facet/compare.sh.
#include <QtCore>
#include <algorithm>
#include <array>
#include <chrono>
#include <map>
#include <optional>
#include <vector>

#include "compare.h"

static std::vector<std::array<double, 4>> notes;
static void note(double what, double a = 0, double b = 0, double c = 0) { notes.push_back({what, a, b, c}); }

struct FPx2
{
    float at[2];
    float operator[](int i) const { return at[i]; }
    void set(float x, float y)
    {
        at[0] = x;
        at[1] = y;
    }
};
struct EffectWindow
{
    int number;
};
struct TimeLine
{
    enum Direction { Forward, Backward };
    std::chrono::milliseconds length, passed;
    std::chrono::milliseconds duration() const { return length; }
    void setDirection(Direction direction) { note(1, direction); }
    void setDuration(std::chrono::milliseconds to) { note(2, (length = to).count()); }
    void setElapsed(std::chrono::milliseconds to) { note(3, (passed = to).count()); }
    void reset() { note(4, (passed = {}).count()); }
};
enum Attribute { Opacity, CrossFadePrevious };
struct AniData
{
    quint64 id;
    Attribute attribute;
    uint meta;
    FPx2 from, to;
    TimeLine timeLine;
    qint64 frozenTime = -1;
    int terminationFlags = 3;
};
struct RectF
{
};
using AniMap = std::map<EffectWindow *, std::pair<std::vector<AniData>, RectF>>;
struct CrossFadeEffect
{
    static void redirect(EffectWindow *window) { note(5, window->number); }
    static void unredirect(EffectWindow *window) { note(6, window->number); }
};
#define ANIMATIONEFFECT                                                                                                 \
    struct AnimationEffect : CrossFadeEffect                                                                            \
    {                                                                                                                   \
        enum Direction { Forward, Backward };                                                                           \
        enum { TerminateAtSource = 1, TerminateAtTarget = 2 };                                                          \
        using TerminationFlags = int;                                                                                   \
        AnimationEffectPrivate state, *d = &state;                                                                      \
        static float interpolated(const AniData &anim, int i) { return anim.from[i] + (anim.to[i] - anim.from[i]) / 3; } \
        /* Gives one that has no values a target. */                                                                    \
        static void validate(Attribute attribute, uint &meta, FPx2 *from, FPx2 *to, const EffectWindow *window)         \
        {                                                                                                               \
            note(7, attribute, from ? 1 : 0, window->number);                                                           \
            to->set((*to)[0] + ++meta, (*to)[1]);                                                                       \
        }                                                                                                               \
        void triggerRepaint() { note(8); }                                                                              \
        bool retarget(quint64, FPx2, std::optional<std::chrono::milliseconds>);                                         \
        bool freezeInTime(quint64, qint64);                                                                             \
        bool redirect(quint64, Direction, TerminationFlags);                                                            \
        bool complete(quint64);                                                                                         \
    };
struct Animations
{
    AniMap m_animations;
    quint64 m_justEndedAnimation = 0;
};
namespace Before
{
using AnimationEffectPrivate = Animations;
ANIMATIONEFFECT
#include "retarget-old.inc"
}
namespace After
{
struct AnimationEffectPrivate : Animations
{
#include "retarget-class.inc"
};
ANIMATIONEFFECT
#include "retarget-new.inc"
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 1000000;
    std::array<EffectWindow, 4> windows{{{0}, {1}, {2}, {3}}};
    long changed = 0, ending = 0, written = 0;
    for (int round = 0; round < rounds; ++round) {
        Before::AnimationEffect before;
        After::AnimationEffect after;
        quint64 id = 0;
        for (EffectWindow &window : windows) {
            for (int i = roll(4); i > 0; --i) {
                const AniData anim{++id, Attribute(roll(2)), uint(roll(9)), {{float(roll(50)), 1}}, {{float(roll(50)), 7}}, {std::chrono::milliseconds(roll(300)), {}}};
                before.state.m_animations[&window].first.push_back(anim);
                after.state.m_animations[&window].first.push_back(anim);
            }
        }
        // None has the number 0.
        const quint64 wanted = roll(id + 2);
        before.state.m_justEndedAnimation = after.state.m_justEndedAnimation = roll(4) ? 0 : roll(2) ? wanted : roll(id + 2);
        ending += wanted && wanted == before.state.m_justEndedAnimation;
        const int what = roll(4), number = roll(500) - 100, way = roll(2), flags = roll(4);
        const FPx2 target{{float(number), 2}};
        const auto time = roll(2) ? std::optional(std::chrono::milliseconds(number)) : std::nullopt;
        const auto change = [&](auto &effect) {
            notes.clear();
            const bool done = what == 0 ? effect.retarget(wanted, target, time)
                : what == 1             ? effect.freezeInTime(wanted, number)
                : what == 2             ? effect.redirect(wanted, typename std::remove_reference_t<decltype(effect)>::Direction(way), flags)
                                        : effect.complete(wanted);
            for (const auto &[window, pair] : effect.state.m_animations) {
                for (const AniData &anim : pair.first) {
                    note(100 + anim.id, anim.from[0], anim.to[0], anim.meta);
                    note(anim.frozenTime, anim.terminationFlags, anim.timeLine.length.count(), anim.timeLine.passed.count());
                }
            }
            return std::pair(done, notes);
        };
        const auto one = change(before), two = change(after);
        changed += one.first;
        written += one.second.size();
        differences += one != two;
    }
    printf("%d attempts, %ld animations changed, %ld just ending, %ld notes: %d differ\n", rounds, changed, ending, written, differences);
    return differences != 0 || !changed;
}
