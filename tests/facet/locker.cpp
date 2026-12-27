// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// KDE 6.8.4, on a virtual clock. Both get KDE's greeter. Each launch maps a
// window, and sleep and logind termination complete before the next event.
// Rust tests cover additions and deliberate fixes: waiting for presentation,
// hung and missing children, races with relocking and the second greeter.
// No signal to a program without a window, and none to process group zero
// in emergency mode. No stdout unlock.
// Ours tries once more after the emergency text at wake-up, and gives later
// tries more time; the first is taken out below, the second never shows here.
#include <QtCore>
#include <QKeyEvent>
#include <QKeySequence>
#include <unistd.h>
#include "compare.h"
#include "facet/locker.h"
#include "allowed.inc"

using namespace ScreenLocker;
static uint64_t now;
static Settings settings;
static const auto s_qtQuickBackend = QStringLiteral("QT_QUICK_BACKEND");
static bool shiftAllowed;
struct KKeyServer {
    static bool isShiftAsModifierAllowed(int) { return shiftAllowed; }
};
static int originalKey(QKeyEvent *event)
{
#include "key.inc"
    return seq[0].toCombined();
}

struct KScreenSaverSettings {
    static KScreenSaverSettings *self() { static KScreenSaverSettings s; return &s; }
    void load() {}
    static bool lock() { return settings.lock; }
    static int lockGrace() { return settings.graceSeconds; }
    static bool autolock() { return settings.automatic; }
    static double timeout() { return settings.minutes; }
    static bool requirePassword() { return settings.password; }
    static bool lockOnResume() { return settings.resume; }
};
struct KIdleTime {
    static KIdleTime *instance() { static KIdleTime timer; return &timer; }
    int duration = 0;
    int addIdleTimeout(std::chrono::milliseconds t) { duration = t.count(); return 1; }
    void removeIdleTimeout(int) { duration = 0; }
};
struct PowerInhibitor {
    PowerInhibitor(QString, QString) {}
    void release() { delete this; }
};
struct InhibitRequest {
    QString dbusid;
    uint cookie;
    PowerInhibitor *powerInhibitor;
};
struct EmergencyWindow {};
enum class EstablishLock { Immediate, Delayed };
struct Original {
    enum State { Locked, Unlocked } m_lockState = Unlocked;
    State lockState() const { return m_lockState; }
    Plan p{};
    bool s_graceTimeKill = false, s_logindExit = false, s_lockProcessRequestedExit = false;
    bool m_requirePassword = true, m_inGraceTime = false, m_forceSoftwareRendering = false;
    bool running = false, connected = true;
    int m_idleId = 0, m_lockGrace = 0, m_greeterCrashedCounter = 0, m_inhibitCounter = 0, m_waylandFd = -1;
    uint m_next_cookie = 0;
    QList<InhibitRequest> m_requests;
    QString client;
    QProcessEnvironment m_greeterEnv;
    std::unique_ptr<EmergencyWindow> m_emergencyLockWindow;
    struct Power {
        bool on = false;
        bool isInhibited() const { return on; }
    } power, *m_powerManagementInhibition = &power;
    Original *m_logind = this, *m_globalAccel = this, *m_lockProcess = this, *m_serviceWatcher = this;
    struct Clock {
        uint64_t time = 0;
        void restart() { time = now; }
        bool isValid() const { return time != 0; }
        void invalidate() { time = 0; }
        uint elapsed() const { return now - time; }
        void start(int ms) { time = now + ms; }
        void stop() { time = 0; }
    } m_lockedTimer, timer, *m_graceTimer = &timer;
    ~Original() { for (auto r : m_requests) r.powerInhibitor->release(); }
    Original &message() { return *this; }
    QString service() const { return client; }
    void addWatchedService(QString) {}
    void removeWatchedService(QString) {}
    void prepare() {}
    void release() {}
    void setLocked(bool) {}
    void locked() { p.lock = true; }
    void unlocked() { p.unlock = true; }
    void lockStateChanged() {}
    void aboutToLock() {}
    void aboutToStartGreeter() {}
    void setForceSoftwareRendering(bool value) { m_forceSoftwareRendering = value; }
    bool isConnected() const { return connected; }
    void signalChild() { p.signal = running; }
    void terminate() { p.terminate = running; }
    QProcess::ProcessState state() const { return running ? QProcess::Running : QProcess::NotRunning; }
    void setProcessEnvironment(QProcessEnvironment env) { p.software = env.value(s_qtQuickBackend) == "software"; }
    void start(QString, QStringList args) {
        running = p.launch = true;
        p.immediate = args.contains("--immediateLock");
        p.noLock = args.contains("--nolock");
        if (args.contains("--graceTime")) p.grace = args.value(args.indexOf("--graceTime") + 1).toInt();
    }
#include "locker.inc"
};

static auto decisions(Plan p)
{
    return std::tuple(p.lock, p.unlock, p.terminate, p.kill, p.signal, p.emergency, p.launch, p.ours,
                      p.immediate, p.noLock, p.software, p.grace);
}

static void run(int rounds)
{
    for (int r = 0; r < rounds; ++r) {
        now = 1;
        Original k;
        Policy *l = facet_locker_new(0);
        auto configure = [&] {
            settings = {roll(30) / 8., roll(7), roll(8) != 0, roll(8) != 0, roll(6) != 0, roll(3) != 0, false};
            k.configure();
            facet_locker_configure(l, settings);
        };
        configure();
        facet_locker_event(l, Event::Connected, now, false);
        auto check = [&](Event event) {
            auto p = facet_locker_event(l, event, now, false);
            // Ours alone tries once more after the text when the computer wakes up. Here that try fails at once.
            if (event == Event::Wake && k.m_emergencyLockWindow && p.launch && !p.lock) {
                if (!facet_locker_event(l, facet_locker_exit(1, true), now, false).emergency) ++differences;
                p = {};
            }
            if (decisions(p) != decisions(k.p) || facet_locker_active(l) != (k.lockState() == Original::Locked)
                || facet_locker_time(l, now) != k.activeTime() || facet_locker_idle(l) != KIdleTime::instance()->duration) {
                if (++differences < 6) printf("round %d at %lu ms event %d differs\n", r, now, int(event));
            }
            if (p.lock) facet_locker_outputs(l, now, nullptr, 0);
            if (p.launch) facet_locker_event(l, Event::Window, now, false);
            k.p = {};
        };
        auto exit = [&](int code, bool normal) {
            k.running = false;
            k.finished(code, normal ? QProcess::NormalExit : QProcess::CrashExit);
            k.p.emergency = bool(k.m_emergencyLockWindow);
            check(facet_locker_exit(code, normal));
        };
        for (int step = 0; step < 250; ++step) {
            now += roll(4) ? roll(300) : roll(10000);
            if (k.timer.time && now >= k.timer.time) k.endGraceTime();
            k.client = QString::number(roll(5));
            const auto owner = k.client.toUtf8();
            const int choice = roll(22);
            switch (choice) {
            case 0: k.lock(EstablishLock::Immediate); check(Event::Immediate); break;
            case 1: k.lock(EstablishLock::Delayed); check(Event::Delayed); break;
            case 2: k.shortcut(); check(Event::Shortcut); break;
            case 3: case 4: k.idle(1); check(Event::Idle); break;
            case 5: case 6:
                k.userActivity();
                check(Event::Activity);
                if (k.s_graceTimeKill) { k.running = false; k.finished(1, QProcess::NormalExit); }
                break;
            case 7: k.sleep(true); check(Event::Sleep); k.sleep(false); check(Event::Wake); break;
            case 8:
                k.requestUnlock();
                check(Event::Unlock);
                if (k.s_logindExit) exit(1, false);
                break;
            case 9: case 10:
                if (k.Inhibit({}, {}) != facet_locker_inhibit(l, owner.constData())) ++differences;
                break;
            case 11: {
                uint cookie = roll(k.m_next_cookie + 1);
                const int before = k.m_requests.size();
                k.UnInhibit(cookie);
                if (facet_locker_release(l, cookie) != (before != k.m_requests.size())) ++differences;
                break;
            }
            case 12: {
                QList<uint> removed(k.m_requests.size());
                removed.resize(facet_locker_vanished(l, owner.constData(), removed.data(), removed.size()));
                QList<uint> expected;
                for (const auto &request : std::as_const(k.m_requests)) if (request.dbusid == k.client) expected.append(request.cookie);
                k.serviceUnregistered(k.client);
                if (expected != removed) ++differences;
                break;
            }
            case 13: k.power.on = !k.power.on; k.updateIdleTimeout(); facet_locker_power(l, k.power.on); break;
            case 14: configure(); break;
            case 15: k.connected = !k.connected; check(k.connected ? Event::Connected : Event::Disconnected); break;
            case 16: k.solidSuspend(); check(Event::SolidSuspend); break;
            default:
                if (k.running) exit(roll(2) ? 0 : roll(255) + 1, choice == 17 || roll(4) == 0);
            }
            check(Event::Timer);
        }
        facet_locker_free(l);
    }
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    const int rounds = argc > 1 ? atoi(argv[1]) : 2000;
    run(rounds);
    for (const auto &[path, expression] : s_shortcutWhitelist.asKeyValueRange()) {
        for (auto name : expression.pattern().split('|')) {
            name.replace(".*", "en");
            for (const auto &s : {name, "x" + name + "y", name.toLower(), name.left(3)}) {
                if (expression.match(s).hasMatch() != facet_locker_allowed(qPrintable(path), qPrintable(s))) ++differences;
            }
        }
    }
    for (int i = 0; i < 10000; ++i) {
        shiftAllowed = roll(2);
        QKeyEvent event(QEvent::KeyPress, roll(256), Qt::KeyboardModifiers(roll(8) << 25));
        if (originalKey(&event) != facet_locker_shortcut(event.key(), event.modifiers().toInt(), Qt::SHIFT, shiftAllowed)) ++differences;
    }
    printf("%d events, %d differences\n", 250 * rounds, differences);
    Original k;
    Policy *l = facet_locker_new(0);
    k.lock(EstablishLock::Immediate);
    facet_locker_event(l, Event::Immediate, now, false);
    printTimesHeader();
    printTimes("Activity while locked", nanoseconds([&] { k.userActivity(); keep(k); }),
        nanoseconds([&] { keep(facet_locker_event(l, Event::Activity, now, false)); }));
    facet_locker_free(l);
    return differences != 0;
}
