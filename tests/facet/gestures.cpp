// Moves fingers for KWin's original gesture recognizer and for ours, and compares every signal.
//
// Two mistakes of the original are not in ours, so they are avoided here: a swipe that is ended as a pinch is forgotten
// without a signal, and a pinch that ends before it moved is triggered if a swipe was cancelled before.
// See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"

#include "gestures.h"
// Both have the same names, so the original is declared here in a namespace of its own.
#define KWin Original
#include "original/gestures.h"
#undef KWin

using Log = std::vector<std::tuple<int, int, double, double>>;
enum Signal { Started, Progress, Moved, Triggered, Cancelled };

template<typename Swipe, typename Pinch, typename SwipeDirection, typename PinchDirection, typename Recognizer>
struct Side
{
    Log log;
    std::vector<std::unique_ptr<QObject>> gestures;
    std::unique_ptr<Recognizer> recognizer = std::make_unique<Recognizer>();

    template<typename Gesture>
    void listen(Gesture *gesture, int number)
    {
        QObject::connect(gesture, &Gesture::started, [=, this] { log.emplace_back(number, Started, 0, 0); });
        QObject::connect(gesture, &Gesture::triggered, [=, this] { log.emplace_back(number, Triggered, 0, 0); });
        QObject::connect(gesture, &Gesture::cancelled, [=, this] { log.emplace_back(number, Cancelled, 0, 0); });
        QObject::connect(gesture, &Gesture::progress, [=, this](double progress) { log.emplace_back(number, Progress, progress, 0); });
    }

    void add(bool swipe, int fingers, int direction)
    {
        const int number = gestures.size();
        if (swipe) {
            auto gesture = std::make_unique<Swipe>(fingers);
            gesture->setDirection(SwipeDirection(direction));
            listen(gesture.get(), number);
            QObject::connect(gesture.get(), &Swipe::deltaProgress, [=, this](const QPointF &delta) { log.emplace_back(number, Moved, delta.x(), delta.y()); });
            recognizer->registerSwipeGesture(gesture.get());
            gestures.push_back(std::move(gesture));
        } else {
            auto gesture = std::make_unique<Pinch>(fingers);
            gesture->setDirection(PinchDirection(direction));
            listen(gesture.get(), number);
            recognizer->registerPinchGesture(gesture.get());
            gestures.push_back(std::move(gesture));
        }
    }
};

int main()
{
    int steps = 0, signals_ = 0;
    std::map<int, int> kinds;
    for (int round = 0; round < 20000; ++round) {
        Side<Original::SwipeGesture, Original::PinchGesture, Original::SwipeDirection, Original::PinchDirection, Original::GestureRecognizer> before;
        Side<KWin::SwipeGesture, KWin::PinchGesture, KWin::SwipeDirection, KWin::PinchDirection, KWin::GestureRecognizer> after;
        const auto both = [&](auto &&action) {
            action(before);
            action(after);
        };
        for (int i = roll(12); i >= 0; --i) {
            const bool swipe = roll(3);
            const int fingers = 3 + roll(2), direction = swipe ? 1 + roll(4) : roll(2);
            both([&](auto &side) { side.add(swipe, fingers, direction); });
        }
        for (int touch = 0; touch < 6; ++touch) {
            const bool swipe = roll(2);
            const int fingers = 3 + roll(2);
            int started[2], at = 0;
            both([&](auto &side) { started[at++] = swipe ? side.recognizer->startSwipeGesture(fingers) : side.recognizer->startPinchGesture(fingers); });
            differences += started[0] != started[1];
            const double x = roll(-30.0, 30.0), y = roll(-30.0, 30.0);
            double scale = 1;
            for (int i = roll(20) + !swipe; i > 0; --i) {
                const QPointF delta(roll(4) ? x * roll(0.0, 1.5) : -3 * x, y * roll(-0.3, 1.5));
                scale *= roll(0.9, 1.1);
                both([&](auto &side) {
                    if (swipe) {
                        side.recognizer->updateSwipeGesture(delta);
                    } else {
                        side.recognizer->updatePinchGesture(scale, 0, delta);
                    }
                });
                ++steps;
            }
            if (roll(30) == 0) {
                // A gesture disappears while it is going on.
                const int number = roll(before.gestures.size());
                both([&](auto &side) { side.gestures[number].reset(); });
            }
            const bool cancel = roll(10) == 0;
            both([&](auto &side) {
                if (cancel) {
                    swipe ? side.recognizer->cancelSwipeGesture() : side.recognizer->cancelPinchGesture();
                } else if (swipe) {
                    side.recognizer->endSwipeGesture();
                } else {
                    side.recognizer->endPinchGesture();
                }
            });
        }
        if (before.log != after.log && ++differences < 5) {
            const auto [a, b] = std::ranges::mismatch(before.log, after.log);
            printf("differ in round %d, signal %d of %zu and %zu\n", round, int(a - before.log.begin()), before.log.size(), after.log.size());
            for (int i = -4; i < 4; ++i) {
                for (const auto &[log, it] : {std::pair(&before.log, a), std::pair(&after.log, b)}) {
                    const int index = it - log->begin() + i;
                    if (index >= 0 && index < int(log->size())) {
                        const auto [number, kind, p, q] = (*log)[index];
                        printf("   %d: gesture %d, %d (%g, %g)", index, number, kind, p, q);
                    }
                }
                puts("");
            }
        }
        signals_ += before.log.size();
        for (const auto &entry : before.log) {
            ++kinds[std::get<1>(entry)];
        }
    }
    printf("%d movements, %d signals (%d started, %d triggered, %d cancelled), %d rounds differ\n", steps, signals_, kinds[Started], kinds[Triggered], kinds[Cancelled], differences);
    return differences != 0;
}
