// Ends animations while the effect that is told about it starts and cancels others, or a window disappears. KWin's original
// loses track of them and reads freed memory, so there is nothing to compare with: every animation that is over has to end
// exactly once, and all others have to stay. The same can happen when an animation gives back the whole screen, and the effect
// itself can be gone after either. See tests/facet/compare.sh.
#include <QtCore>
#include <algorithm>
#include <functional>
#include <malloc.h>
#include <memory>
#include <unordered_map>
#include <vector>

#include "compare.h"

struct EffectWindowDeletedRef
{
    bool isNull() const
    {
        return true;
    }
};
struct RectF
{
};
struct EffectWindow
{
    void windowExpandedGeometryChanged()
    {
    }
    void addLayerRepaint(RectF)
    {
    }
};
struct Effects
{
    void addRepaint(RectF)
    {
    }
    void addRepaintFull()
    {
    }
    void postPaintScreen()
    {
    }
} world, *effects = &world;
struct AniData
{
    quint64 id;
    bool over = false;
    bool isActive() const
    {
        return !over;
    }
    int startTime = 0;
    bool waitAtSource = false;
    bool shader = false;
    int attribute = 1, meta = 0;
    EffectWindowDeletedRef deletedRef;
    std::shared_ptr<void> fullScreenEffectLock;
    struct
    {
        bool done() const
        {
            return false;
        }
    } timeLine;
};
struct AnimationEffect : QObject
{
    enum { CrossFadePrevious = 10,
    };
    bool m_animationsTouched = false, m_needSceneRepaint = false;
    quint64 m_justEndedAnimation = 0;
    std::unordered_map<EffectWindow *, std::pair<std::vector<AniData>, RectF>> m_animations;
    AnimationEffect *d = this;
    std::function<void(quint64)> callback;
    std::weak_ptr<void> lock;
    std::shared_ptr<void> wholeScreen() // which tells when the last one lets go of it
    {
        auto now = lock.lock();
        if (!now) {
            now = std::shared_ptr<void>(this, [tells = callback](void *) { tells(0); });
            lock = now;
        }
        return now;
    }
    int clock()
    {
        return 1;
    }
    void animationEnded(EffectWindow *, int, int)
    {
        const auto called = callback; // Qt keeps what it calls, too, when the effect is gone in the middle.
        called(m_justEndedAnimation);
    }
    void unredirect(EffectWindow *)
    {
    }
    void updateLayerRepaints()
    {
    }
    void _windowExpandedGeometryChanged()
    {
    }
    void disconnect(auto...)
    {
    }
    void _windowDeleted(EffectWindow *);
    void postPaintScreen();
    bool cancel(quint64);
};
#include "endings-new.inc"
int main()
{
    mallopt(M_PERTURB, 0x5a); // Freed memory is no animation.
    long ended = 0, unloaded = 0, freed = 0;
    for (int round = 0; round < 300000; ++round) {
        EffectWindow windows[4];
        auto *const made = new AnimationEffect;
        AnimationEffect &effect = *made;
        const QPointer<AnimationEffect> there(made);
        bool goes = false; // Nothing is unloaded twice, even if its last animation tells about its end only then.
        const int most = roll(3) ? INT_MAX : roll(4); // how often it hears something until it's unloaded
        quint64 id = 0;
        std::vector<quint64> over, told, cancelled;
        int heard = 0;
        effect.callback = [&](quint64 ending) {
            if (goes || !there) {
                return; // The rest of the animations goes with the effect.
            }
            if (ending) {
                told.push_back(ending);
            } else {
                ++freed;
            }
            if (++heard > most) {
                goes = true;
                delete made;
                return;
            }
            EffectWindow *window = &windows[roll(4)];
            switch (roll(5)) {
            case 0:
                if (const quint64 other = 1 + roll(id); effect.cancel(other) && there && other != ending) {
                    cancelled.push_back(other);
                }
                break;
            case 1:
                if (const auto it = effect.m_animations.find(window); it != effect.m_animations.end()) {
                    for (const AniData &anim : it->second.first) {
                        if (anim.id != ending) {
                            cancelled.push_back(anim.id);
                        }
                    }
                    effect._windowDeleted(window);
                }
                break;
            case 2:
                effect.m_animations[window].first.push_back({++id, false});
                effect.m_animationsTouched = true;
                break;
            }
        };
        for (EffectWindow &window : windows) {
            for (int i = roll(4); i > 0; --i) {
                effect.m_animations[&window].first.push_back({++id, bool(roll(2))});
                if (roll(3) == 0) {
                    effect.m_animations[&window].first.back().fullScreenEffectLock = effect.wholeScreen();
                }
                if (effect.m_animations[&window].first.back().over) {
                    over.push_back(id);
                }
            }
        }
        effect.postPaintScreen();
        ended += told.size();
        if (!there) {
            ++unloaded;
            differences += std::ranges::any_of(told, [&](quint64 anim) { return std::ranges::count(told, anim) != 1; });
            continue;
        }
        bool right = true;
        for (const quint64 anim : over) {
            const auto times = std::ranges::count(told, anim);
            right &= times == 1 || (times == 0 && std::ranges::contains(cancelled, anim));
        }
        size_t left = 0;
        for (const auto &[window, pair] : effect.m_animations) {
            right &= !pair.first.empty() && std::ranges::none_of(pair.first, &AniData::over);
            left += pair.first.size();
        }
        right &= left == id - told.size() - std::ranges::count_if(cancelled, [&](quint64 anim) {
            return !std::ranges::contains(told, anim);
        });
        differences += !right;
        goes = true;
        delete made;
    }
    printf("%ld animations ended, the whole screen was free again %ld times, %ld effects were gone in the middle: %d differ\n", ended, freed, unloaded, differences);
    return differences != 0;
}
