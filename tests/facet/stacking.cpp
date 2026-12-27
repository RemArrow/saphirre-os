// Stacks windows with KWin's original code and with ours. Both are cut out of workspace.cpp and layers.cpp and get
// simple windows. See tests/facet/compare.sh.
//
// The original never returns from areConstrained() if constraints go round in circles, so that is only asked without them.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/stack.h"

using namespace KWin;

struct Window
{
    Layer layer = NormalLayer;
};
static Layer computeLayer(const Window *window) { return window->layer; }
// Layers of whole groups are in restack.cpp.
static Facet::Layered layered(const Window *window) { return {uintptr_t(window), uint32_t(window->layer), 0, 0}; }

namespace Original
{
struct Workspace
{
    struct Constraint
    {
        Window *below;
        Window *above;
        QList<Constraint *> parents;
        QList<Constraint *> children;
        bool enqueued = false;
    };
    QList<Constraint *> m_constraints;
    QList<Window *> unconstrained_stacking_order, stacking_order;
    ~Workspace() { qDeleteAll(m_constraints); }
    void constrain(Window *below, Window *above);
    void unconstrain(Window *below, Window *above);
    void removeFromStack(Window *window);
    bool areConstrained(const Window *below, const Window *above) const;
    QList<Window *> constrainedStackingOrder();
    void updateStackingOrder() { stacking_order = constrainedStackingOrder(); }
};
#include "stacking-old.inc"
}
namespace KWin
{
struct Workspace
{
    Facet::Constraints *constraints = Facet::facet_constraints_new();
    struct
    {
        Facet::Constraints *it;
        Facet::Constraints *get() const { return it; }
    } m_constraints{constraints};
    QList<Window *> unconstrained_stacking_order, stacking_order;
    ~Workspace() { Facet::facet_constraints_free(constraints); }
    void constrain(Window *below, Window *above);
    void unconstrain(Window *below, Window *above);
    void removeFromStack(Window *window);
    bool areConstrained(const Window *below, const Window *above) const;
    QList<Window *> constrainedStackingOrder();
    void updateStackingOrder() { stacking_order = constrainedStackingOrder(); }
};
#include "stacking-new.inc"
}

int main()
{
    int orders = 0, lifted = 0, questions = 0;
    std::vector<Window> windows(60);
    const auto check = [&](const Original::Workspace &before, const KWin::Workspace &after) {
        ++orders;
        lifted += before.stacking_order != before.unconstrained_stacking_order;
        if (before.stacking_order != after.stacking_order && ++differences < 5) {
            printf("differ: order %d of %d windows\n", orders, int(before.stacking_order.size()));
        }
    };
    for (int round = 0; round < 12000; ++round) {
        Original::Workspace before;
        KWin::Workspace after;
        const int count = 2 + roll(14);
        const bool circles = roll(4) == 0;
        QList<Window *> all;
        for (int i = 0; i < count; ++i) {
            windows[i].layer = roll(3) ? NormalLayer : Layer(roll(NumLayers));
            all.append(&windows[i]);
        }
        std::shuffle(all.begin(), all.end(), dice);
        before.unconstrained_stacking_order = after.unconstrained_stacking_order = all;
        for (int step = 0; step < 24; ++step) {
            int a = roll(count), b = roll(count);
            if (!circles && a > b) {
                std::swap(a, b);
            }
            if (roll(6)) {
                before.constrain(&windows[a], &windows[b]);
                after.constrain(&windows[a], &windows[b]);
            } else {
                before.unconstrain(&windows[a], &windows[b]);
                after.unconstrain(&windows[a], &windows[b]);
            }
            if (roll(4) == 0) {
                std::shuffle(before.unconstrained_stacking_order.begin(), before.unconstrained_stacking_order.end(), dice);
                after.unconstrained_stacking_order = before.unconstrained_stacking_order;
            }
            if (roll(40) == 0) {
                before.removeFromStack(&windows[a]);
                after.removeFromStack(&windows[a]);
            }
            before.updateStackingOrder();
            after.updateStackingOrder();
            check(before, after);
            if (!circles) {
                ++questions;
                a = roll(count), b = roll(count);
                differences += before.areConstrained(&windows[a], &windows[b]) != after.areConstrained(&windows[a], &windows[b]);
            }
        }
    }
    printf("%d orders (%d not as asked for), %d questions, %d differ\n", orders, lifted, questions, differences);

    printTimesHeader();
    for (const int count : {10, 60}) {
        Original::Workspace before;
        KWin::Workspace after;
        for (int i = 0; i < count; ++i) {
            windows[i].layer = roll(5) ? NormalLayer : Layer(roll(NumLayers));
            before.unconstrained_stacking_order.append(&windows[i]);
        }
        after.unconstrained_stacking_order = before.unconstrained_stacking_order;
        for (int i = 0; i < count / 4; ++i) {
            const int a = roll(count), b = roll(count);
            before.constrain(&windows[std::min(a, b)], &windows[std::max(a, b)]);
            after.constrain(&windows[std::min(a, b)], &windows[std::max(a, b)]);
        }
        printTimes((std::to_string(count) + " windows").c_str(), nanoseconds([&] {
            keep(before.constrainedStackingOrder());
        }), nanoseconds([&] {
            keep(after.constrainedStackingOrder());
        }));
    }
    return differences != 0;
}
