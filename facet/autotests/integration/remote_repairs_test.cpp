/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// Mistakes of the original that nobody should make again: keys, buttons and touches that stayed down after a program that
// sends or captures input was done with them.

#include "kwin_wayland_test.h"

#include "input.h"
#include "keyboard_input.h"
#include "keyboard_layout.h"
#include "pluginmanager.h"
#include "wayland_server.h"
#include "xkb.h"

#include <KWayland/Client/keyboard.h>
#include <KWayland/Client/pointer.h>
#include <KWayland/Client/seat.h>
#include <KWayland/Client/surface.h>
#include <KWayland/Client/touch.h>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCall>
#include <QDBusUnixFileDescriptor>

#include <libei.h>
#include <linux/input-event-codes.h>
#include <xkbcommon/xkbcommon-keysyms.h>

#include <map>

using namespace std::chrono_literals;

namespace KWin
{

using Mouse = KWayland::Client::Pointer;
using Keys = KWayland::Client::Keyboard;
using Touches = KWayland::Client::Touch;

static const QString s_capturePath = QStringLiteral("/org/kde/KWin/EIS/InputCapture");
static const QString s_captureInterface = QStringLiteral("org.kde.KWin.EIS.InputCapture");
static const QString s_remotePath = QStringLiteral("/org/kde/KWin/EIS/RemoteDesktop");
static const QString s_remoteInterface = QStringLiteral("org.kde.KWin.EIS.RemoteDesktop");
constexpr uint s_everything = 7; // keyboard, pointer and touch
constexpr uint32_t s_unknownSymbol = 0x01000000 | 0xC548; // a Korean one, which no key of the test's keyboard has

static QVariantList ask(const QDBusConnection &bus, const QString &path, const QString &interface, const QString &method, const QVariantList &arguments = {})
{
    auto question = QDBusMessage::createMethodCall(QDBusConnection::sessionBus().baseService(), path, interface, method);
    question.setArguments(arguments);
    const QDBusPendingCall call = bus.asyncCall(question);
    if (!QTest::qWaitFor([&] {
        return call.isFinished();
    }, 5s) || call.isError()) {
        qWarning() << method << "failed:" << call.error();
        return {};
    }
    return call.reply().arguments();
}

// The end of libei that is with the program
class Program
{
public:
    struct Event
    {
        ei_event_type type;
        uint32_t code = 0;
        bool press = false;
        bool cancel = false;
        uint64_t time = 0;
    };

    Program(ei *context, int socket)
        : m_ei(context, ei_unref)
    {
        ei_setup_backend_fd(context, socket);
    }

    bool waitFor(const std::function<bool()> &done)
    {
        return QTest::qWaitFor([&] {
            read();
            return done();
        }, 5s);
    }

    // Until the compositor has seen everything that was sent
    bool sync()
    {
        const std::unique_ptr<struct ei_ping, decltype(&ei_ping_unref)> ping(ei_new_ping(m_ei.get()), ei_ping_unref);
        const int before = m_pongs;
        ei_ping(ping.get());
        return waitFor([&] {
            return m_pongs > before;
        });
    }

    bool waitForDevices(const std::vector<ei_device_capability> &all)
    {
        return waitFor([&] {
            return std::ranges::all_of(all, [this](ei_device_capability what) {
                return m_devices.contains(what);
            });
        });
    }

    ei_device *device(ei_device_capability what)
    {
        return m_devices.at(what).get();
    }

    void start()
    {
        for (const auto &[what, device] : m_devices) {
            ei_device_start_emulating(device.get(), 1);
        }
    }

    void frame(ei_device_capability what)
    {
        ei_device_frame(device(what), ei_now(m_ei.get()));
    }

    void key(uint32_t code, bool press)
    {
        ei_device_keyboard_key(device(EI_DEVICE_CAP_KEYBOARD), code, press);
        frame(EI_DEVICE_CAP_KEYBOARD);
    }

    void symbol(uint32_t symbol, bool press)
    {
        ei_device_text_keysym(device(EI_DEVICE_CAP_TEXT), symbol, press);
        frame(EI_DEVICE_CAP_TEXT);
    }

    bool heard(ei_event_type type) const
    {
        return std::ranges::contains(events, type, &Event::type);
    }

    QList<Event> events;

private:
    using Device = std::unique_ptr<ei_device, decltype(&ei_device_unref)>;

    void read()
    {
        ei_dispatch(m_ei.get());
        while (ei_event *const event = ei_get_event(m_ei.get())) {
            Event seen{.type = ei_event_get_type(event)};
            switch (seen.type) {
            case EI_EVENT_SEAT_ADDED:
                ei_seat_bind_capabilities(ei_event_get_seat(event), EI_DEVICE_CAP_POINTER, EI_DEVICE_CAP_POINTER_ABSOLUTE, EI_DEVICE_CAP_KEYBOARD, EI_DEVICE_CAP_TOUCH, EI_DEVICE_CAP_SCROLL, EI_DEVICE_CAP_BUTTON, EI_DEVICE_CAP_TEXT, nullptr);
                break;
            case EI_EVENT_DEVICE_RESUMED:
                for (const auto what : {EI_DEVICE_CAP_POINTER, EI_DEVICE_CAP_KEYBOARD, EI_DEVICE_CAP_TOUCH, EI_DEVICE_CAP_TEXT}) {
                    if (ei_device_has_capability(ei_event_get_device(event), what)) {
                        m_devices.insert_or_assign(what, Device(ei_device_ref(ei_event_get_device(event)), ei_device_unref));
                    }
                }
                break;
            case EI_EVENT_PONG:
                ++m_pongs;
                break;
            case EI_EVENT_KEYBOARD_KEY:
                seen.code = ei_event_keyboard_get_key(event);
                seen.press = ei_event_keyboard_get_key_is_press(event);
                break;
            case EI_EVENT_BUTTON_BUTTON:
                seen.code = ei_event_button_get_button(event);
                seen.press = ei_event_button_get_is_press(event);
                break;
            case EI_EVENT_TOUCH_UP:
                seen.cancel = ei_event_touch_get_is_cancel(event);
                break;
            case EI_EVENT_FRAME:
                seen.time = ei_event_get_time(event);
                break;
            default:
                break;
            }
            events << seen;
            ei_event_unref(event);
        }
    }

    // Goes last, after its devices
    const std::unique_ptr<ei, decltype(&ei_unref)> m_ei;
    std::map<ei_device_capability, Device> m_devices;
    int m_pongs = 0;
};

static int socketOf(const QVariant &answer)
{
    return answer.value<QDBusUnixFileDescriptor>().takeFileDescriptor();
}

// Sends input
class Remote
{
public:
    Remote()
    {
        const QVariantList answer = ask(QDBusConnection::sessionBus(), s_remotePath, s_remoteInterface, QStringLiteral("connectToEIS"), {int(s_everything)});
        m_cookie = answer.value(1).toInt();
        program = std::make_unique<Program>(ei_new_sender(nullptr), socketOf(answer.value(0)));
        ready = program->waitForDevices({EI_DEVICE_CAP_POINTER, EI_DEVICE_CAP_KEYBOARD, EI_DEVICE_CAP_TOUCH, EI_DEVICE_CAP_TEXT});
        if (ready) {
            program->start();
        }
    }

    ~Remote()
    {
        ask(QDBusConnection::sessionBus(), s_remotePath, s_remoteInterface, QStringLiteral("disconnect"), {m_cookie});
    }

    std::unique_ptr<Program> program;
    bool ready = false;

private:
    int m_cookie = 0;
};

// Gets the input after the mouse pointer was pushed across the left edge
class Capture
{
public:
    explicit Capture(const QDBusConnection &bus = QDBusConnection::sessionBus())
        : m_bus(bus)
    {
        path = ask(bus, s_capturePath, s_captureInterface + QStringLiteral("Manager"), QStringLiteral("addInputCapture"), {s_everything}).value(0).value<QDBusObjectPath>().path();
        program = std::make_unique<Program>(ei_new_receiver(nullptr), socketOf(ask(bus, path, s_captureInterface, QStringLiteral("connectToEIS")).value(0)));
        const QList<std::tuple<uint, QPoint, QPoint>> barriers{{1u, QPoint(0, 0), QPoint(0, 1023)}};
        ask(bus, path, s_captureInterface, QStringLiteral("enable"), {QVariant::fromValue(barriers)});
        ready = program->waitForDevices({EI_DEVICE_CAP_POINTER, EI_DEVICE_CAP_KEYBOARD, EI_DEVICE_CAP_TOUCH});
    }

    // Whether the pointer is over there now
    bool isGoingOn()
    {
        return program->sync() && program->heard(EI_EVENT_DEVICE_START_EMULATING) && !program->heard(EI_EVENT_DEVICE_STOP_EMULATING);
    }

    void release()
    {
        ask(m_bus, path, s_captureInterface, QStringLiteral("release"), {QPointF(640, 512), true});
    }

    void remove()
    {
        ask(m_bus, s_capturePath, s_captureInterface + QStringLiteral("Manager"), QStringLiteral("removeInputCapture"), {QVariant::fromValue(QDBusObjectPath(path))});
    }

    // It leaves D-Bus, but not libei
    void vanish()
    {
        const QString name = m_bus.name();
        m_bus = QDBusConnection(QString());
        QDBusConnection::disconnectFromBus(name);
    }

    QString path;
    std::unique_ptr<Program> program;
    bool ready = false;

private:
    QDBusConnection m_bus;
};

// Covers the screen and writes down what it gets
struct Screen
{
    std::unique_ptr<KWayland::Client::Surface> surface = Test::createSurface();
    std::unique_ptr<Test::XdgToplevel> shell = Test::createXdgToplevelSurface(surface.get());
    std::unique_ptr<Mouse> mouse{Test::waylandSeat()->createPointer()};
    std::unique_ptr<Keys> keys{Test::waylandSeat()->createKeyboard()};
    std::unique_ptr<Touches> touches{Test::waylandSeat()->createTouch()};
    Window *window = Test::renderAndWaitForShown(surface.get(), QSize(1280, 1024), Qt::cyan);
    QStringList heard;

    Screen()
    {
        QObject::connect(mouse.get(), &Mouse::buttonStateChanged, mouse.get(), [this](quint32, quint32, quint32 button, Mouse::ButtonState state) {
            heard << QStringLiteral("button %1 %2").arg(button - BTN_LEFT).arg(state == Mouse::ButtonState::Pressed ? "down" : "up");
        });
        QObject::connect(mouse.get(), &Mouse::frame, mouse.get(), [this] {
            if (!heard.isEmpty() && heard.last().startsWith("button")) {
                heard << QStringLiteral("complete");
            }
        });
        QObject::connect(keys.get(), &Keys::keyChanged, keys.get(), [this](quint32 key, Keys::KeyState state) {
            heard << QStringLiteral("key %1 %2").arg(key).arg(state == Keys::KeyState::Pressed ? "down" : "up");
        });
        QObject::connect(touches.get(), &Touches::sequenceStarted, touches.get(), [this] {
            heard << QStringLiteral("touch down");
        });
        QObject::connect(touches.get(), &Touches::sequenceEnded, touches.get(), [this] {
            heard << QStringLiteral("touch up");
        });
        QObject::connect(touches.get(), &Touches::sequenceCanceled, touches.get(), [this] {
            heard << QStringLiteral("touch cancelled");
        });
    }

    QStringList take()
    {
        Test::waylandSync();
        return std::exchange(heard, {});
    }
};

class RemoteRepairsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanup();
    void unknownSymbol_data();
    void unknownSymbol();
    void otherScreens();
    void otherKeymap();
    void buttonOfWhoeverGoes_data();
    void buttonOfWhoeverGoes();
    void timesOfCapture();
    void endOfCapture_data();
    void endOfCapture();
    void pressedBeforeCapture();
    void captureAfterVanishedOne();
    void capturerThatEnds();

private:
    // With the test's own mouse, over to the other computer
    void push()
    {
        Test::pointerMotion(QPointF(0, 512), ++m_time);
        Test::pointerMotionRelative(QPointF(-1, 0), ++m_time);
    }

    void completeTouch()
    {
        const auto touch = static_cast<WaylandTestApplication *>(kwinApp())->virtualTouch();
        Q_EMIT touch->touchFrame(touch);
    }

    int m_time = 0;
};

static uint32_t modifiers()
{
    return input()->keyboard()->xkb()->modifierState().depressed;
}

void RemoteRepairsTest::initTestCase()
{
    QVERIFY(waylandServer()->init(qAppName()));
    qputenv("KWIN_XKB_DEFAULT_KEYMAP", "1");
    kwinApp()->start();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
    QVERIFY(kwinApp()->pluginManager()->loadedPlugins().contains("eis"));
}

void RemoteRepairsTest::init()
{
    QTest::failOnWarning(QRegularExpression(QStringLiteral("Libeis: 🪲  Bug")));
    QVERIFY(Test::setupWaylandConnection(Test::AdditionalWaylandInterface::Seat | Test::AdditionalWaylandInterface::FakeInput));
    QVERIFY(Test::waitForWaylandPointer());
    QVERIFY(Test::waitForWaylandKeyboard());
    QVERIFY(Test::waitForWaylandTouch());
    Test::pointerMotion(QPointF(640, 512), ++m_time);
}

void RemoteRepairsTest::cleanup()
{
    Test::destroyWaylandConnection();
    QVERIFY(input()->keyboard()->pressedKeys().isEmpty());
    QCOMPARE(modifiers(), 0u);
}

void RemoteRepairsTest::unknownSymbol_data()
{
    QTest::addColumn<bool>("fake");
    QTest::addColumn<QString>("holder");
    for (const bool fake : {false, true}) {
        for (const char *holder : {"symbol", "key", "somebody else"}) {
            QTest::addRow("%s, %s", fake ? "fake input" : "libei", holder) << fake << QString::fromLatin1(holder);
        }
    }
}

void RemoteRepairsTest::unknownSymbol()
{
    // A symbol that is on no key gets a keymap of its own for a moment. Whoever holds Shift meanwhile can still let go of it.
    QFETCH(bool, fake);
    QFETCH(QString, holder);
    std::optional<Remote> remote;
    Test::FakeInput *const input = Test::waylandFakeInput();
    if (fake) {
        input->authenticate(QStringLiteral("test"), QStringLiteral("test"));
    } else {
        remote.emplace();
        QVERIFY(remote->ready);
    }
    const auto symbol = [&](uint32_t which, bool press) {
        if (fake) {
            input->keyboard_keysym(which, press);
        } else {
            remote->program->symbol(which, press);
        }
        return fake ? Test::waylandSync() : remote->program->sync();
    };
    const auto shift = [&](bool press) {
        if (holder == QLatin1String("symbol")) {
            return symbol(XKB_KEY_Shift_L, press);
        } else if (holder == QLatin1String("somebody else")) {
            press ? Test::keyboardKeyPressed(KEY_LEFTSHIFT, ++m_time) : Test::keyboardKeyReleased(KEY_LEFTSHIFT, ++m_time);
            return true;
        } else if (fake) {
            input->keyboard_key(KEY_LEFTSHIFT, press);
            return Test::waylandSync();
        }
        remote->program->key(KEY_LEFTSHIFT, press);
        return remote->program->sync();
    };

    QVERIFY(shift(true));
    QCOMPARE(modifiers(), uint32_t(Xkb::Shift));
    QSignalSpy typed(KWin::input(), &InputRedirection::keyStateChanged);
    QVERIFY(symbol(s_unknownSymbol, true));
    QVERIFY(symbol(s_unknownSymbol, false));
    QVERIFY(typed.count() >= 2);
    if (holder == QLatin1String("somebody else")) {
        QCOMPARE(modifiers(), uint32_t(Xkb::Shift));
    }
    QVERIFY(shift(false));
    QCOMPARE(modifiers(), 0u);
}

void RemoteRepairsTest::otherScreens()
{
    // Screens and keymaps belong to a device of libei, so there is another one when they change. What the program does with the
    // old one doesn't count any more.
    Screen screen;
    QVERIFY(screen.window);
    Remote remote;
    QVERIFY(remote.ready);
    ei_device *const device = remote.program->device(EI_DEVICE_CAP_TOUCH);
    ei_device_button_button(device, BTN_LEFT, true);
    remote.program->frame(EI_DEVICE_CAP_TOUCH);
    ei_touch *const touch = ei_device_touch_new(device);
    ei_touch_down(touch, 50, 50);
    remote.program->frame(EI_DEVICE_CAP_TOUCH);
    QVERIFY(remote.program->sync());
    QCOMPARE(screen.take(), (QStringList{"button 0 down", "complete", "touch down"}));

    Test::setOutputConfig({Rect(0, 0, 1280, 1024), Rect(1280, 0, 1280, 1024)});
    const QStringList heard = screen.take();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
    QCOMPARE(heard, (QStringList{"button 0 up", "complete", "touch cancelled"}));
    ei_touch_unref(touch);
}

void RemoteRepairsTest::otherKeymap()
{
    Remote remote;
    QVERIFY(remote.ready);
    remote.program->key(KEY_LEFTSHIFT, true);
    QVERIFY(remote.program->sync());
    QCOMPARE(modifiers(), uint32_t(Xkb::Shift));
    Q_EMIT input()->keyboard()->keyboardLayout()->layoutsReconfigured();
    QCOMPARE(modifiers(), 0u);
    QVERIFY(input()->keyboard()->pressedKeys().isEmpty());
}

void RemoteRepairsTest::buttonOfWhoeverGoes_data()
{
    QTest::addColumn<bool>("fake");
    QTest::addRow("libei") << false;
    QTest::addRow("fake input") << true;
}

void RemoteRepairsTest::buttonOfWhoeverGoes()
{
    // Programs only look at a button when the events around it are complete.
    QFETCH(bool, fake);
    Screen screen;
    QVERIFY(screen.window);
    std::optional<Remote> remote;
    std::unique_ptr<Test::Connection> other;
    if (fake) {
        other = Test::Connection::setup(Test::AdditionalWaylandInterface::FakeInput);
        QVERIFY(other);
        other->fakeInput->authenticate(QStringLiteral("test"), QStringLiteral("test"));
        other->fakeInput->button(BTN_LEFT, WL_POINTER_BUTTON_STATE_PRESSED);
        QVERIFY(other->sync());
    } else {
        remote.emplace();
        QVERIFY(remote->ready);
        ei_device_button_button(remote->program->device(EI_DEVICE_CAP_POINTER), BTN_LEFT, true);
        remote->program->frame(EI_DEVICE_CAP_POINTER);
        QVERIFY(remote->program->sync());
    }
    QCOMPARE(screen.take(), (QStringList{"button 0 down", "complete"}));

    other.reset();
    remote.reset();
    QTRY_VERIFY(screen.heard.size() >= 2);
    QCOMPARE(screen.take(), (QStringList{"button 0 up", "complete"}));
}

void RemoteRepairsTest::timesOfCapture()
{
    // The other computer compares them with its clock, in microseconds.
    Capture capture;
    QVERIFY(capture.ready);
    push();
    Test::keyboardKeyPressed(KEY_A, std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
    Test::keyboardKeyReleased(KEY_A, std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
    QVERIFY(capture.isGoingOn());
    capture.remove();
    const uint64_t now = std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
    int frames = 0;
    for (const Program::Event &event : std::as_const(capture.program->events)) {
        if (event.type == EI_EVENT_FRAME) {
            ++frames;
            QVERIFY2(event.time <= now && now - event.time < 60'000'000, qPrintable(QStringLiteral("%1, but now it is %2").arg(event.time).arg(now)));
        }
    }
    QVERIFY(frames >= 3);
}

void RemoteRepairsTest::endOfCapture_data()
{
    QTest::addColumn<bool>("remove");
    QTest::addRow("released") << false;
    QTest::addRow("removed") << true;
}

void RemoteRepairsTest::endOfCapture()
{
    // libei leaves it to the compositor to let go of everything, and only takes it before the end.
    QFETCH(bool, remove);
    Capture capture;
    QVERIFY(capture.ready);
    push();
    QVERIFY(capture.isGoingOn());

    capture.program->events.clear();
    Test::keyboardKeyPressed(KEY_A, ++m_time);
    Test::pointerButtonPressed(BTN_LEFT, ++m_time);
    Test::pointerButtonPressed(BTN_RIGHT, ++m_time);
    Test::pointerButtonReleased(BTN_RIGHT, ++m_time);
    Test::touchDown(1, QPointF(100, 100), ++m_time);
    completeTouch();
    QVERIFY(capture.program->sync());
    QVERIFY(capture.program->heard(EI_EVENT_TOUCH_DOWN));

    capture.program->events.clear();
    remove ? capture.remove() : capture.release();
    // A capture that is removed takes the connection with it.
    QVERIFY(capture.program->waitFor([&] {
        return capture.program->heard(remove ? EI_EVENT_DISCONNECT : EI_EVENT_DEVICE_STOP_EMULATING);
    }));
    QStringList heard;
    for (const Program::Event &event : std::as_const(capture.program->events)) {
        if (event.type == EI_EVENT_DEVICE_STOP_EMULATING || event.type == EI_EVENT_DISCONNECT) {
            break;
        } else if (event.type == EI_EVENT_KEYBOARD_KEY || event.type == EI_EVENT_BUTTON_BUTTON) {
            heard << QStringLiteral("%1 %2").arg(event.code).arg(event.press ? "down" : "up");
        } else if (event.type == EI_EVENT_TOUCH_UP) {
            heard << (event.cancel ? QStringLiteral("touch cancelled") : QStringLiteral("touch up"));
        }
    }
    heard.sort();
    Test::keyboardKeyReleased(KEY_A, ++m_time);
    Test::pointerButtonReleased(BTN_LEFT, ++m_time);
    Test::touchUp(1, ++m_time);
    if (!remove) {
        capture.remove();
    }
    QCOMPARE(heard, (QStringList{"272 up", "30 up", "touch cancelled"}));
}

void RemoteRepairsTest::pressedBeforeCapture()
{
    // Whoever pushes a window across the edge lets go of the button over there. The window has to hear of it, too.
    Screen screen;
    QVERIFY(screen.window);
    Capture capture;
    QVERIFY(capture.ready);
    Test::keyboardKeyPressed(KEY_A, ++m_time);
    Test::pointerButtonPressed(BTN_LEFT, ++m_time);
    Test::touchDown(1, QPointF(100, 100), ++m_time);
    completeTouch();
    QCOMPARE(screen.take(), (QStringList{"key 30 down", "button 0 down", "complete", "touch down"}));
    push();
    QVERIFY(capture.isGoingOn());

    // Nobody here hears of these.
    Test::keyboardKeyPressed(KEY_B, ++m_time);
    Test::keyboardKeyReleased(KEY_B, ++m_time);
    Test::pointerButtonPressed(BTN_RIGHT, ++m_time);
    Test::pointerButtonReleased(BTN_RIGHT, ++m_time);
    const QStringList secret = screen.take();
    Test::keyboardKeyReleased(KEY_A, ++m_time);
    Test::pointerButtonReleased(BTN_LEFT, ++m_time);
    Test::touchUp(1, ++m_time);
    completeTouch();
    const QStringList heard = screen.take();
    capture.release();
    capture.remove();
    QCOMPARE(secret, QStringList());
    QCOMPARE(heard, (QStringList{"key 30 up", "button 0 up", "complete", "touch up"}));
}

void RemoteRepairsTest::captureAfterVanishedOne()
{
    // The one that vanished must not leave anything behind that makes the next one begin too early.
    Capture vanishing(QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("somebody else")));
    QVERIFY(vanishing.ready);
    vanishing.vanish();
    QTRY_COMPARE(QDBusConnection::sessionBus().objectRegisteredAt(vanishing.path), nullptr);
    Capture capture;
    QVERIFY(capture.ready);
    Test::pointerMotionRelative(QPointF(-640, 0), ++m_time);
    const bool early = capture.isGoingOn();
    Test::pointerMotionRelative(QPointF(-1, 0), ++m_time);
    const bool inTime = capture.isGoingOn();
    capture.release();
    capture.remove();
    QVERIFY(!early);
    QVERIFY(inTime);
}

void RemoteRepairsTest::capturerThatEnds()
{
    // libei forgets the program before its fingers, so somebody has to lift them first. The original crashes here.
    Screen screen;
    QVERIFY(screen.window);
    Capture capture;
    QVERIFY(capture.ready);
    push();
    QVERIFY(capture.isGoingOn());
    Test::keyboardKeyPressed(KEY_A, ++m_time);
    Test::pointerButtonPressed(BTN_LEFT, ++m_time);
    Test::touchDown(1, QPointF(100, 100), ++m_time);
    completeTouch();
    QVERIFY(capture.program->sync());
    screen.take();

    capture.program.reset();
    QTRY_COMPARE(QDBusConnection::sessionBus().objectRegisteredAt(capture.path), nullptr);
    Test::keyboardKeyReleased(KEY_A, ++m_time);
    Test::pointerButtonReleased(BTN_LEFT, ++m_time);
    Test::touchUp(1, ++m_time);
    completeTouch();
    screen.take();
    Test::keyboardKeyPressed(KEY_B, ++m_time);
    Test::keyboardKeyReleased(KEY_B, ++m_time);
    QCOMPARE(screen.take(), (QStringList{"key 48 down", "key 48 up"}));
}

}

WAYLANDTEST_MAIN(KWin::RemoteRepairsTest)
#include "remote_repairs_test.moc"
