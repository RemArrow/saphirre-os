/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// Mistakes of the original that nobody should make again: rebound buttons that stayed down after the screens went dark, keys
// and clicks that did more than wake them, pictures that the graphics card never gave, and files and programs that say something that can't be.

#include "kwin_wayland_test.h"

#include "compositor.h"
#include "core/output.h"
#include "core/outputbackend.h"
#include "core/outputconfiguration.h"
#include "core/renderdevice.h"
#include "effect/effecthandler.h"
#include "effect/effectloader.h"
#include "input.h"
#include "input_event.h"
#include "input_event_spy.h"
#include "keyboard_input.h"
#include "opengl/eglcontext.h"
#include "opengl/glframebuffer.h"
#include "opengl/gltexture.h"
#include "outputconfigurationstore.h"
#include "pluginmanager.h"
#include "pointer_input.h"
#include "utils/orientationsensor.h"
#include "wayland/seat.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#include "xkb.h"
#if KWIN_BUILD_X11
#include "x11window.h"
#endif

#include <KConfigGroup>
#include <KWayland/Client/keyboard.h>
#include <KWayland/Client/pointer.h>
#include <KWayland/Client/seat.h>
#include <KWayland/Client/surface.h>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>

#include <linux/input-event-codes.h>

using namespace std::chrono_literals;

namespace KWin
{

static const QString s_rebinds = QStringLiteral("buttonsrebind");
static const QString s_picker = QStringLiteral("colorpicker");
constexpr quint32 s_mouseButton = 0x119; // Qt::ExtraButton7

// Everything that happens to keys and buttons, in the order in which it does
class Diary : public InputEventSpy
{
public:
    QStringList lines;
    void keyboardKey(KeyboardKeyEvent *event) override
    {
        note("key", event->nativeScanCode, event->state == KeyboardKeyState::Pressed);
    }
    void pointerButton(PointerButtonEvent *event) override
    {
        note("button", event->nativeButton, event->state == PointerButtonState::Pressed);
    }
    void tabletPadButtonEvent(TabletPadButtonEvent *event) override
    {
        note("pad", event->button, event->pressed);
    }
    void tabletToolButtonEvent(TabletToolButtonEvent *event) override
    {
        note("tool", event->button, event->pressed);
    }

private:
    void note(const char *what, uint number, bool pressed)
    {
        lines << QStringLiteral("%1 %2 %3").arg(QLatin1StringView(what)).arg(number).arg(QLatin1StringView(pressed ? "down" : "up"));
    }
};

// What gets past the filter for dark screens
class Past : public InputEventFilter
{
public:
    Past()
        : InputEventFilter(InputFilterOrder::ButtonRebind)
    {
        input()->installInputEventFilter(this);
    }
    QStringList lines;
    bool tabletToolTipEvent(TabletToolTipEvent *event) override
    {
        return note("tip", event->type == TabletToolTipEvent::Press);
    }
    bool tabletToolButtonEvent(TabletToolButtonEvent *event) override
    {
        return note("tool", event->pressed);
    }
    bool tabletPadButtonEvent(TabletPadButtonEvent *event) override
    {
        return note("pad", event->pressed);
    }

private:
    bool note(const char *what, bool pressed)
    {
        lines << QStringLiteral("%1 %2").arg(QLatin1StringView(what), QLatin1StringView(pressed ? "down" : "up"));
        return false;
    }
};

// As long as this lives, there is no room for any picture that somebody wants to have back from the graphics card.
class NoRoom
{
public:
    NoRoom()
    {
        makeCurrent();
        glGenBuffers(1, &m_buffer);
        glBindBuffer(GL_PIXEL_PACK_BUFFER, m_buffer);
        glBufferData(GL_PIXEL_PACK_BUFFER, 1, nullptr, GL_STREAM_READ);
    }
    ~NoRoom()
    {
        makeCurrent();
        glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        glDeleteBuffers(1, &m_buffer);
    }
    static void makeCurrent()
    {
        if (!Compositor::self()->primaryDevice()->eglContext()->makeCurrent()) {
            qFatal("There is no OpenGL");
        }
    }

private:
    GLuint m_buffer = 0;
};

class PluginRepairsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanup();
    void buttonInTheDark_data();
    void buttonInTheDark();
    void keyInTheDark_data();
    void keyInTheDark();
    void clickInTheDark();
    void penAndPadInTheDark_data();
    void penAndPadInTheDark();
    void tapsAfterACancelledTouch();
    void buttonInTheLight_data();
    void buttonInTheLight();
    void buttonWithoutScreens();
    void pictureThatNeverCame();
    void colorThatNeverCame();
    void strangeScreenFile_data();
    void strangeScreenFile();
#if KWIN_BUILD_X11
    void shortShadow();
#endif

private:
    void rebind(const QStringList &to);
    void press(const QByteArray &source, bool down);
    quint32 m_time = 1;
};

void PluginRepairsTest::initTestCase()
{
    qRegisterMetaType<KWin::Window *>();
    QVERIFY(waylandServer()->init(qAppName()));

    KSharedConfigPtr config = KSharedConfig::openConfig(QString(), KConfig::SimpleConfig);
    KConfigGroup plugins(config, QStringLiteral("Plugins"));
    for (const QString &name : EffectLoader().listOfKnownEffects()) {
        plugins.writeEntry(name + QStringLiteral("Enabled"), false);
    }
    config->sync();
    kwinApp()->setConfig(config);

    kwinApp()->start();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
}

void PluginRepairsTest::init()
{
    QVERIFY(Test::setupWaylandConnection());
    input()->pointer()->warp(QPointF(640, 512));
}

void PluginRepairsTest::cleanup()
{
    workspace()->requestDpmsState(Workspace::DpmsState::On);
    kwinApp()->pluginManager()->unloadPlugin(s_rebinds);
    effects->unloadEffect(s_picker);
    Test::destroyWaylandConnection();
}

// A button of the mouse, of a drawing tablet and of its pen, all to the same
void PluginRepairsTest::rebind(const QStringList &to)
{
    auto all = KSharedConfig::openConfig(QStringLiteral("kcminputrc"))->group(QStringLiteral("ButtonRebinds"));
    all.group(QStringLiteral("Mouse")).writeEntry("ExtraButton7", to);
    all.group(QStringLiteral("Tablet")).group(QStringLiteral("Virtual Tablet Pad 1")).writeEntry("1", to);
    all.group(QStringLiteral("TabletTool")).group(QStringLiteral("Virtual Tablet Tool 1")).writeEntry(QString::number(BTN_STYLUS), to);
    all.sync();
    kwinApp()->pluginManager()->unloadPlugin(s_rebinds);
    kwinApp()->pluginManager()->loadPlugin(s_rebinds);
}

void PluginRepairsTest::press(const QByteArray &source, bool down)
{
    if (source == "mouse") {
        down ? Test::pointerButtonPressed(s_mouseButton, m_time++) : Test::pointerButtonReleased(s_mouseButton, m_time++);
    } else if (source == "pad") {
        down ? Test::tabletPadButtonPressed(1, m_time++) : Test::tabletPadButtonReleased(1, m_time++);
    } else {
        down ? Test::tabletToolButtonPressed(BTN_STYLUS, m_time++) : Test::tabletToolButtonReleased(BTN_STYLUS, m_time++);
    }
}

static QStringList lines(const QByteArray &source, bool down)
{
    static const QHash<QByteArray, uint> numbers{{"mouse", s_mouseButton}, {"pad", 1}, {"pen", BTN_STYLUS}};
    static const QHash<QByteArray, QString> names{{"mouse", QStringLiteral("button")}, {"pad", QStringLiteral("pad")}, {"pen", QStringLiteral("tool")}};
    return {QStringLiteral("%1 %2 %3").arg(names[source]).arg(numbers[source]).arg(QLatin1StringView(down ? "down" : "up"))};
}

static const QString s_down = QStringLiteral("key %1 down").arg(KEY_LEFTCTRL), s_up = QStringLiteral("key %1 up").arg(KEY_LEFTCTRL);

void PluginRepairsTest::buttonInTheDark_data()
{
    QTest::addColumn<QByteArray>("source");
    QTest::addColumn<bool>("wakes"); // when somebody lets go of it
    QTest::newRow("mouse") << QByteArray("mouse") << true;
    QTest::newRow("pad") << QByteArray("pad") << false;
    QTest::newRow("pen") << QByteArray("pen") << false;
}

void PluginRepairsTest::buttonInTheDark()
{
    // Dark screens keep the event with which a button goes up, so the key that went down in its place stayed down.
    QFETCH(QByteArray, source);
    QFETCH(bool, wakes);
    rebind({QStringLiteral("Key"), QStringLiteral("Control")});
    Test::XdgToplevelWindow window;
    QVERIFY(window.show());
    Test::tabletToolProximityEvent(QPointF(640, 512), 0, 0, 0, 0, false, 0, m_time++);

    Diary diary;
    input()->installInputEventSpy(&diary);
    press(source, true);
    QCOMPARE(input()->keyboardModifiers(), Qt::ControlModifier);
    QCOMPARE(diary.lines, lines(source, true) << s_down);

    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    QVERIFY(workspace()->dpmsState() != Workspace::DpmsState::On);
    diary.lines.clear();
    press(source, false);
    QTRY_COMPARE(input()->keyboardModifiers(), Qt::NoModifier);
    QCOMPARE(diary.lines, lines(source, false) << s_up);
    QCOMPARE(workspace()->dpmsState() == Workspace::DpmsState::On, wakes);

    // What goes down in the dark only wakes the screens, and the next time everything is as before.
    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    diary.lines.clear();
    press(source, true);
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
    press(source, false);
    QTest::qWait(20);
    QCOMPARE(diary.lines, lines(source, true) << lines(source, false));
    QCOMPARE(input()->keyboardModifiers(), Qt::NoModifier);
    diary.lines.clear();
    press(source, true), press(source, false);
    QTest::qWait(20);
    QCOMPARE(diary.lines, lines(source, true) << s_down << lines(source, false) << s_up);
}

void PluginRepairsTest::keyInTheDark_data()
{
    QTest::addColumn<bool>("isLoginScreen"); // or the desktop, which isn't locked
    QTest::addColumn<uint>("key");
    QTest::addColumn<bool>("counts"); // as part of a password
    QTest::newRow("a letter") << false << uint(KEY_A) << false;
    QTest::newRow("shift") << false << uint(KEY_LEFTSHIFT) << false;
    QTest::newRow("caps lock") << false << uint(KEY_CAPSLOCK) << false;
    QTest::newRow("login, a letter") << true << uint(KEY_A) << true;
    QTest::newRow("login, shift") << true << uint(KEY_LEFTSHIFT) << true;
    QTest::newRow("login, space") << true << uint(KEY_SPACE) << false;
    QTest::newRow("login, enter") << true << uint(KEY_ENTER) << false;
    QTest::newRow("login, backspace") << true << uint(KEY_BACKSPACE) << false;
    QTest::newRow("login, escape") << true << uint(KEY_ESC) << false;
    QTest::newRow("login, the power button") << true << uint(KEY_POWER) << false;
}

void PluginRepairsTest::keyInTheDark()
{
    // A key that only wakes the screens changed the modifiers, repeated once they were on, and was let go of by whoever had
    // never heard of it. In front of a lock or login screen, Space ended up in the password, and the power button shut down.
    QFETCH(bool, isLoginScreen);
    QFETCH(uint, key);
    QFETCH(bool, counts);
    qputenv("XDG_SESSION_CLASS", isLoginScreen ? "greeter" : "user");
    const auto restore = qScopeGuard([] {
        qunsetenv("XDG_SESSION_CLASS");
    });
    Test::destroyWaylandConnection();
    QVERIFY(Test::setupWaylandConnection(Test::AdditionalWaylandInterface::Seat));
    QVERIFY(Test::waitForWaylandKeyboard());
    std::unique_ptr<KWayland::Client::Keyboard> keyboard(Test::waylandSeat()->createKeyboard());
    QSignalSpy entered(keyboard.get(), &KWayland::Client::Keyboard::entered);
    QSignalSpy heard(keyboard.get(), &KWayland::Client::Keyboard::keyChanged);
    Test::XdgToplevelWindow window;
    QVERIFY(window.show());
    QVERIFY(entered.wait());

    Diary diary;
    input()->installInputEventSpy(&diary);
    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    Test::keyboardKeyPressed(key, m_time++);
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
    QTest::qWait(900); // longer than it takes for a key to repeat
    Test::keyboardKeyReleased(key, m_time++);
    QTest::qWait(20);
    if (counts) {
        QVERIFY(!diary.lines.isEmpty());
        QCOMPARE(diary.lines.first(), QStringLiteral("key %1 down").arg(key));
        QVERIFY(heard.size() >= 2);
    } else {
        QCOMPARE(diary.lines, QStringList());
        QCOMPARE(heard.size(), 0);
        QVERIFY(!(input()->keyboard()->xkb()->leds() & LED::CapsLock));
    }
    QCOMPARE(input()->keyboardModifiers(), Qt::NoModifier);

    // Then everything is as before.
    diary.lines.clear();
    heard.clear();
    Test::keyboardKeyPressed(KEY_B, m_time++);
    Test::keyboardKeyReleased(KEY_B, m_time++);
    QCOMPARE(diary.lines, QStringList({QStringLiteral("key %1 down").arg(KEY_B), QStringLiteral("key %1 up").arg(KEY_B)}));
    QTRY_COMPARE(heard.size(), 2);
}

void PluginRepairsTest::clickInTheDark()
{
    // A button that was down when the screens went dark stayed down, and one that only woke them was let go of by a window
    // that had never heard of it.
    Test::destroyWaylandConnection();
    QVERIFY(Test::setupWaylandConnection(Test::AdditionalWaylandInterface::Seat));
    QVERIFY(Test::waitForWaylandPointer());
    std::unique_ptr<KWayland::Client::Pointer> pointer(Test::waylandSeat()->createPointer());
    QSignalSpy entered(pointer.get(), &KWayland::Client::Pointer::entered);
    QSignalSpy heard(pointer.get(), &KWayland::Client::Pointer::buttonStateChanged);
    Test::XdgToplevelWindow window;
    QVERIFY(window.show());
    input()->pointer()->warp(window.m_window->frameGeometry().center());
    QVERIFY(entered.wait());
    Diary diary;
    input()->installInputEventSpy(&diary);
    const QStringList both{QStringLiteral("button %1 down").arg(BTN_LEFT), QStringLiteral("button %1 up").arg(BTN_LEFT)};

    Test::pointerButtonPressed(BTN_LEFT, m_time++);
    QTRY_COMPARE(heard.size(), 1);
    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    Test::pointerButtonReleased(BTN_LEFT, m_time++);
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
    QVERIFY(!waylandServer()->seat()->isPointerButtonPressed(BTN_LEFT));
    QTRY_COMPARE(heard.size(), 2);

    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    diary.lines.clear();
    Test::pointerButtonPressed(BTN_LEFT, m_time++);
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
    Test::pointerButtonReleased(BTN_LEFT, m_time++);
    QTest::qWait(20);
    QCOMPARE(heard.size(), 2);
    QCOMPARE(diary.lines, both); // spies see everything

    Test::pointerButtonPressed(BTN_LEFT, m_time++);
    Test::pointerButtonReleased(BTN_LEFT, m_time++);
    QTRY_COMPARE(heard.size(), 4);
}

void PluginRepairsTest::penAndPadInTheDark_data()
{
    QTest::addColumn<QByteArray>("source");
    QTest::newRow("tip") << QByteArray("tip");
    QTest::newRow("tool") << QByteArray("tool");
    QTest::newRow("pad") << QByteArray("pad");
}

void PluginRepairsTest::penAndPadInTheDark()
{
    // As with the mouse, but nothing here is rebound.
    QFETCH(QByteArray, source);
    const auto press = [this, &source](bool down) {
        if (source == "tip") {
            down ? Test::tabletToolTipEvent(QPointF(640, 512), 1, 0, 0, 0, 0, true, 0, m_time++)
                 : Test::tabletToolTipEvent(QPointF(640, 512), 0, 0, 0, 0, 0, false, 0, m_time++);
        } else if (source == "tool") {
            down ? Test::tabletToolButtonPressed(BTN_STYLUS, m_time++) : Test::tabletToolButtonReleased(BTN_STYLUS, m_time++);
        } else {
            down ? Test::tabletPadButtonPressed(1, m_time++) : Test::tabletPadButtonReleased(1, m_time++);
        }
    };
    const QString went = QString::fromLatin1(source) + QStringLiteral(" down"), came = QString::fromLatin1(source) + QStringLiteral(" up");
    Test::tabletToolProximityEvent(QPointF(640, 512), 0, 0, 0, 0, false, 0, m_time++);
    Past past;

    press(true);
    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    press(false);
    QCOMPARE(past.lines, QStringList({went, came}));

    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    past.lines.clear();
    press(true);
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
    press(false);
    QCOMPARE(past.lines, QStringList());

    press(true);
    press(false);
    QCOMPARE(past.lines, QStringList({went, came}));
}

void PluginRepairsTest::tapsAfterACancelledTouch()
{
    // A finger whose touch was cancelled never leaves, and counted as lying on the screen.
    workspace()->requestDpmsState(Workspace::DpmsState::Off);
    Test::touchDown(1, QPointF(100, 100), m_time++);
    Test::touchCancel();
    QVERIFY(workspace()->dpmsState() != Workspace::DpmsState::On);
    for (const qint32 id : {2, 3}) {
        Test::touchDown(id, QPointF(100, 100), m_time++);
        Test::touchUp(id, m_time++);
    }
    QCOMPARE(workspace()->dpmsState(), Workspace::DpmsState::On);
}

void PluginRepairsTest::buttonInTheLight_data()
{
    QTest::addColumn<QByteArray>("source");
    QTest::newRow("mouse") << QByteArray("mouse");
    QTest::newRow("pad") << QByteArray("pad");
    QTest::newRow("pen") << QByteArray("pen");
}

void PluginRepairsTest::buttonInTheLight()
{
    // With screens that are on, everything happens at once and only once, also for whoever listens to all events.
    QFETCH(QByteArray, source);
    Test::XdgToplevelWindow window;
    QVERIFY(window.show());
    Test::tabletToolProximityEvent(QPointF(640, 512), 0, 0, 0, 0, false, 0, m_time++);
    Diary diary;
    input()->installInputEventSpy(&diary);

    rebind({QStringLiteral("Key"), QStringLiteral("Control")});
    for (int i = 0; i < 3; ++i) {
        diary.lines.clear();
        press(source, true);
        QCOMPARE(diary.lines, lines(source, true) << s_down);
        press(source, false);
        QCOMPARE(diary.lines, lines(source, true) << s_down << lines(source, false) << s_up);
        QTest::qWait(10);
        QCOMPARE(diary.lines.size(), 4);
    }

    // Let go and pressed again before anybody can look
    press(source, true), press(source, false), press(source, true);
    QTest::qWait(10);
    QCOMPARE(input()->keyboardModifiers(), Qt::ControlModifier);
    press(source, false);
    QCOMPARE(input()->keyboardModifiers(), Qt::NoModifier);

    // And without any new meaning
    rebind({});
    diary.lines.clear();
    press(source, true), press(source, false);
    QTest::qWait(10);
    QCOMPARE(diary.lines, lines(source, true) << lines(source, false));
}

void PluginRepairsTest::buttonWithoutScreens()
{
    // The same when the last screen goes: a stand-in for it takes all events.
    rebind({QStringLiteral("Key"), QStringLiteral("Control")});
    press("mouse", true);
    QCOMPARE(input()->keyboardModifiers(), Qt::ControlModifier);
    Test::setOutputConfig(QList<Rect>());
    press("mouse", false);
    QTest::qWait(20);
    const auto modifiers = input()->keyboardModifiers();
    const auto keys = input()->keyboard()->pressedKeys();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
    QCOMPARE(modifiers, Qt::NoModifier);
    QCOMPARE(keys, QList<uint32_t>());
}

void PluginRepairsTest::pictureThatNeverCame()
{
    // Nobody may see what was in the memory before.
    NoRoom::makeCurrent();
    const auto texture = GLTexture::allocate(GL_RGBA8, QSize(16, 16));
    QVERIFY(texture);
    {
        GLFramebuffer target(texture.get());
        GLFramebuffer::pushFramebuffer(&target);
        glClearColor(1, 0, 0, 1);
        glClear(GL_COLOR_BUFFER_BIT);
        GLFramebuffer::popFramebuffer();
    }
    QCOMPARE(texture->toImage().pixelColor(3, 3), QColor(Qt::red));
    {
        const NoRoom noRoom;
        QVERIFY(texture->toImage().isNull());
    }
    while (glGetError() != GL_NO_ERROR) { }
    glEnable(GL_INVALID_ENUM); // An old mistake of somebody else is none of this picture.
    QCOMPARE(texture->toImage().pixelColor(3, 3), QColor(Qt::red));
}

void PluginRepairsTest::colorThatNeverCame()
{
    QVERIFY(effects->loadEffect(s_picker));
    // Only somebody else gets an answer that takes a while.
    QDBusConnection other = QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("other"));
    const auto close = qScopeGuard([] { QDBusConnection::disconnectFromBus(QStringLiteral("other")); });
    const auto pick = [&] {
        const auto question = QDBusMessage::createMethodCall(QDBusConnection::sessionBus().baseService(), QStringLiteral("/ColorPicker"), QStringLiteral("org.kde.kwin.ColorPicker"), QStringLiteral("pick"));
        const QDBusPendingCall call = other.asyncCall(question);
        if (QTest::qWaitFor([&] { return input()->isSelectingWindow(); }, 5s)) {
            Test::pointerButtonPressed(BTN_LEFT, m_time++);
            Test::pointerButtonReleased(BTN_LEFT, m_time++);
        }
        return QTest::qWaitFor([&] { return call.isFinished(); }, 5s) ? call.reply() : QDBusMessage();
    };
    QCOMPARE(pick().type(), QDBusMessage::ReplyMessage);
    {
        const NoRoom noRoom;
        QCOMPARE(pick().type(), QDBusMessage::ErrorMessage);
    }
    QCOMPARE(pick().type(), QDBusMessage::ReplyMessage);
}

void PluginRepairsTest::strangeScreenFile_data()
{
    QTest::addColumn<int>("rotation");
    QTest::addColumn<int>("range");
    QTest::addColumn<OutputTransform::Kind>("turned");
    QTest::addColumn<int>("colors");
    QTest::newRow("usual") << 2 << 1 << OutputTransform::Rotate90 << 1;
    for (const int number : {0, 3, 5, 7, 9, 16, 1000, -1, INT_MAX, INT_MIN}) {
        QTest::addRow("%d", number) << number << (number == 0 ? 3 : number) << OutputTransform::Normal << 0;
    }
}

void PluginRepairsTest::strangeScreenFile()
{
    // KScreen wrote these files before Plasma 6, and anybody can change them. A number that means nothing isn't there.
    QFETCH(int, rotation);
    QFETCH(int, range);
    const auto outputs = kwinApp()->outputBackend()->outputs();
    QCOMPARE(outputs.size(), 1);
    const QString id = outputs[0]->edid().hash().isEmpty() ? outputs[0]->name() : outputs[0]->edid().hash();
    const QDir folder(QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/kscreen"));
    QVERIFY(folder.mkpath(QStringLiteral(".")));
    QFile file(folder.filePath(QString::fromLatin1(QCryptographicHash::hash(id.toLatin1(), QCryptographicHash::Md5).toHex())));
    QVERIFY(file.open(QIODevice::WriteOnly));
    file.write(QStringLiteral(R"([{"id": "%1", "enabled": true, "rotation": %2, "rgbrange": %3}])").arg(id).arg(rotation).arg(range).toUtf8());
    file.close();

    OutputConfigurationStore store;
    store.clear();
    const auto answer = store.queryConfig(outputs, false, AccelerometerOrientation::Undefined, false);
    file.remove();
    QVERIFY(answer);
    const auto changes = answer->first.constChangeSet(outputs[0]);
    QVERIFY(changes);
    QTEST(changes->transform.value_or(OutputTransform::Normal).kind(), "turned");
    QTEST(int(changes->rgbRange.value_or(BackendOutput::RgbRange::Automatic)), "colors");
    store.clear();
}

#if KWIN_BUILD_X11
void PluginRepairsTest::shortShadow()
{
    // Parts of a shadow with one bit for each pixel, which are a lot shorter than colors would be
    const Test::XcbConnectionPtr connection = Test::createX11Connection();
    xcb_connection_t *const c = connection.get();
    QVERIFY(!xcb_connection_has_error(c));
    const xcb_window_t root = xcb_setup_roots_iterator(xcb_get_setup(c)).data->root;
    const xcb_window_t id = xcb_generate_id(c);
    xcb_create_window(c, XCB_COPY_FROM_PARENT, id, root, 0, 0, 100, 100, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT, XCB_COPY_FROM_PARENT, 0, nullptr);
    uint32_t shadow[12] = {};
    for (int i = 0; i < 8; ++i) {
        shadow[i] = xcb_generate_id(c);
        xcb_create_pixmap(c, 1, shadow[i], root, 4000, 4000);
    }
    const auto atom = [c](const QByteArray &name) {
        const std::unique_ptr<xcb_intern_atom_reply_t, decltype(&free)> reply(xcb_intern_atom_reply(c, xcb_intern_atom(c, false, name.size(), name.constData()), nullptr), free);
        return reply ? reply->atom : xcb_atom_t(XCB_ATOM_NONE);
    };
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, id, atom("_KDE_NET_WM_SHADOW"), XCB_ATOM_CARDINAL, 32, 12, shadow);
    // Without a frame, which would have a shadow of its own
    const uint32_t hints[5] = {2, 0, 0, 0, 0};
    const auto frame = atom("_MOTIF_WM_HINTS");
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, id, frame, frame, 32, 5, hints);

    QSignalSpy added(workspace(), &Workspace::windowAdded);
    xcb_map_window(c, id);
    xcb_flush(c);
    QVERIFY(added.wait());
    const auto window = added.first().first().value<Window *>();
    QVERIFY(window);
    QVERIFY(!window->isDecorated());
    QVERIFY(!window->shadow());
}
#endif

}

WAYLANDTEST_MAIN(KWin::PluginRepairsTest)
#include "plugin_repairs_test.moc"
