// Looks for new windows among those of a saved session with KWin's original SessionManager::takeSessionInfo() and with ours. Both are cut
// out of sm.cpp. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "effect/globals.h"
#include "facet/session.h"

#include <optional>

using namespace KWin;

struct SessionInfo
{
    QByteArray sessionId;
    QString windowRole, wmCommand, resourceName, resourceClass;
    WindowType windowType;
    int number;
    bool operator==(const SessionInfo &) const = default;
};
struct X11Window
{
    SessionInfo own;
    bool special;
    QByteArray sessionId() const { return own.sessionId; }
    QString windowRole() const { return own.windowRole; }
    QString wmCommand() { return own.wmCommand; }
    QString resourceName() const { return own.resourceName; }
    QString resourceClass() const { return own.resourceClass; }
    WindowType windowType() const { return own.windowType; }
    bool isSpecialWindow() const { return special; }
};

namespace Original
{
struct SessionManager
{
    QList<SessionInfo> session;
    std::optional<SessionInfo> takeSessionInfo(X11Window *c);
};
#include "sessions-old.inc"
}
namespace KWin
{
struct SessionManager
{
    QList<SessionInfo> session;
    std::optional<SessionInfo> takeSessionInfo(X11Window *c);
};
#include "sessions-new.inc"
}

static SessionInfo some()
{
    const auto text = [](int most) {
        const int which = roll(most);
        return which ? QString::number(which) : QString();
    };
    // Few names, so that many are the same. The number is what else is saved.
    return {text(3).toLatin1(), text(3), text(3), text(3), text(2), WindowType(roll(4) - 2), roll(2)};
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 100000;
    int found = 0, windows = 0;
    for (int round = 0; round < rounds; ++round) {
        Original::SessionManager before;
        for (int i = roll(12); i > 0; --i) {
            before.session.append(some());
        }
        KWin::SessionManager after{before.session};
        for (int i = 0; i < 8; ++i) {
            X11Window window{some(), bool(roll(2))};
            const auto first = before.takeSessionInfo(&window), second = after.takeSessionInfo(&window);
            ++windows;
            found += first.has_value();
            if ((first != second || before.session != after.session) && ++differences < 8) {
                printf("differ: round %d, window %d\n", round, i);
            }
        }
    }
    printf("%d windows (%d were there before), %d differ\n", windows, found, differences);

    printTimesHeader();
    Original::SessionManager before;
    for (int i = 0; i < 20; ++i) {
        before.session.append(some());
    }
    KWin::SessionManager after{before.session};
    X11Window window{some(), false};
    window.own.sessionId = "nowhere";
    printTimes("20 windows", nanoseconds([&] {
        keep(before.takeSessionInfo(&window));
    }), nanoseconds([&] {
        keep(after.takeSessionInfo(&window));
    }));
    return differences != 0;
}
