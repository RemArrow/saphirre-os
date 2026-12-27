/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// Mistakes of the original and of our own that nobody should make again.

#include "config-kwin.h"

#include "kwin_wayland_test.h"

#include "core/backendoutput.h"
#include "core/output.h"
#include "options.h"
#include "scripting/scripting.h"
#include "tiles/tilemanager.h"
#include "virtualdesktops.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"
#if KWIN_BUILD_TABBOX
#include "tabbox/tabbox.h"
#endif

#include <KConfigGroup>
#include <KWayland/Client/surface.h>

#include <QAction>
#include <QDBusConnection>
#include <QTemporaryFile>
#include <QUuid>

#include <linux/input-event-codes.h>

namespace KWin
{

struct Toplevel
{
    std::unique_ptr<KWayland::Client::Surface> surface = Test::createSurface();
    std::unique_ptr<Test::XdgToplevel> shell = Test::createXdgToplevelSurface(surface.get());
    Window *window = Test::renderAndWaitForShown(surface.get(), QSize(100, 50), Qt::blue);
};

class WindowRepairsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanup();
    void refusedParent();
    void parentThatGoes();
    void lateStep();
    void scriptNumbers();
    void spaceBetweenTiles();
    void lastTileOfColumn();
    void unknownCommand();
};

void WindowRepairsTest::initTestCase()
{
    QVERIFY(waylandServer()->init(qAppName()));

    KSharedConfigPtr config = KSharedConfig::openConfig(QString(), KConfig::SimpleConfig);
    config->group(QStringLiteral("TabBox")).writeEntry("ShowTabBox", false);
    config->sync();
    kwinApp()->setConfig(config);
    qputenv("KWIN_XKB_DEFAULT_KEYMAP", "1");

    kwinApp()->start();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
}

void WindowRepairsTest::init()
{
    QVERIFY(Test::setupWaylandConnection(Test::AdditionalWaylandInterface::Seat));
}

void WindowRepairsTest::cleanup()
{
    Test::destroyWaylandConnection();
}

void WindowRepairsTest::refusedParent()
{
    // A window can't belong to one that belongs to itself. Once that is over, the same wish is fine.
    Toplevel a, b, c;
    QVERIFY(a.window && b.window && c.window);
    a.shell->set_parent(b.shell->object());
    b.shell->set_parent(c.shell->object());
    c.shell->set_parent(a.shell->object());
    QVERIFY(Test::waylandSync());
    QCOMPARE(a.window->transientFor(), b.window);
    QCOMPARE(b.window->transientFor(), c.window);
    QCOMPARE(c.window->transientFor(), nullptr);

    a.shell->set_parent(nullptr);
    c.shell->set_parent(a.shell->object());
    QVERIFY(Test::waylandSync());
    QCOMPARE(a.window->transientFor(), nullptr);
    QCOMPARE(c.window->transientFor(), a.window);
}

void WindowRepairsTest::parentThatGoes()
{
    // Whoever hears that the parent has changed has to see it, also when the parent is closed.
    Toplevel child;
    auto parent = std::make_unique<Toplevel>();
    QVERIFY(child.window && parent->window);
    QList<bool> seen;
    QObject listener;
    connect(child.window, &Window::transientChanged, &listener, [&] {
        seen << child.window->isTransient();
    });
    child.shell->set_parent(parent->shell->object());
    QVERIFY(Test::waylandSync());
    QCOMPARE(seen, QList{true});

    Window *const window = parent->window;
    parent.reset();
    QVERIFY(Test::waitForWindowClosed(window));
    QCOMPARE(seen, (QList{true, false}));
    QCOMPARE(child.window->transientFor(), nullptr);
    QVERIFY(!child.window->isTransient());
}

void WindowRepairsTest::lateStep()
{
#if !KWIN_BUILD_GLOBALSHORTCUTS || !KWIN_BUILD_TABBOX
    QSKIP("There is no window switcher without shortcuts");
#else
    // After a change to other windows, the switcher takes its step a moment later. It must not take it in the next list.
    Toplevel a, b, c, d;
    QVERIFY(a.window && b.window && c.window && d.window);
    TabBox::TabBox *const switcher = workspace()->tabbox();
    int time = 0;
    const auto tap = [&](int key) {
        Test::keyboardKeyPressed(key, time++);
        Test::keyboardKeyReleased(key, time++);
    };

    // Nothing here waits, so that the step can only come at the end.
    QAction *const open = switcher->findChild<QAction *>(QStringLiteral("Walk Through Windows"));
    QVERIFY(open);
    Test::keyboardKeyPressed(KEY_LEFTALT, time++);
    open->trigger();
    QVERIFY(switcher->isGrabbed());
    tap(KEY_GRAVE);
    tap(KEY_ESC);
    QVERIFY(!switcher->isGrabbed());
    open->trigger();
    QVERIFY(switcher->isGrabbed());
    tap(KEY_TAB);
    Window *const chosen = switcher->currentClient();
    QVERIFY(chosen);
    QTest::qWait(150);
    QCOMPARE(switcher->currentClient(), chosen);

    tap(KEY_ESC);
    Test::keyboardKeyReleased(KEY_LEFTALT, time++);
    QVERIFY(!switcher->isGrabbed());
#endif
}

void WindowRepairsTest::scriptNumbers()
{
    // The number of a script is also its name on D-Bus, so no two may have the same, also after others have gone.
    Scripting *const scripting = workspace()->scripting();
    QTemporaryFile file;
    QVERIFY(file.open());
    const auto load = [&](const char *name) {
        return scripting->loadScript(file.fileName(), QString::fromLatin1(name));
    };
    const auto unload = [&](const char *name) {
        scripting->unloadScript(QString::fromLatin1(name));
        return QTest::qWaitFor([&] {
            return !scripting->isScriptLoaded(QString::fromLatin1(name));
        });
    };
    const auto onBus = [](int number) {
        return QDBusConnection::sessionBus().objectRegisteredAt(QStringLiteral("/Scripting/Script%1").arg(number));
    };
    const int first = load("first"), second = load("second"), third = load("third");
    QCOMPARE(second, first + 1);
    QCOMPARE(third, first + 2);
    QObject *const thirdScript = onBus(third);
    QVERIFY(thirdScript);
    QVERIFY(unload("second"));

    const int fourth = load("fourth");
    QCOMPARE_NE(fourth, first);
    QCOMPARE_NE(fourth, third);
    QVERIFY(onBus(fourth));
    QCOMPARE(onBus(third), thirdScript);
    for (const char *name : {"first", "third", "fourth"}) {
        QVERIFY(unload(name));
    }
}

void WindowRepairsTest::spaceBetweenTiles()
{
    // Older versions kept one padding for all desktops, and layouts under another name for the screen.
    VirtualDesktopManager::self()->setCount(4);
    const auto desktops = VirtualDesktopManager::self()->desktops();
    LogicalOutput *const output = workspace()->activeOutput();
    const QString payload = QStringList{output->name(), output->backendOutput()->eisaId(), output->model(), output->serialNumber()}.join(':');
    const QUuid space = QUuid::createUuidV5(QUuid("6ba7b811-9dad-11d1-80b4-00c04fd430c8"), QStringLiteral("https://kwin.kde.org/o/"));
    const QString oldName = QUuid::createUuidV5(space, payload).toString(QUuid::WithoutBraces);

    KConfigGroup all = kwinApp()->config()->group(QStringLiteral("Tiling"));
    all.deleteGroup();
    all.writeEntry("padding", 10);
    const auto save = [&](int desktop, const QString &screen, const char *layout) {
        KConfigGroup group = all.group(desktops[desktop]->id()).group(screen);
        group.writeEntry("tiles", layout);
        return group;
    };
    save(1, output->uuid(), R"({"layoutDirection":"horizontal","tiles":[{"width":0.5},{"width":0.5}]})");
    save(2, oldName, R"({"layoutDirection":"horizontal","tiles":[{"width":0.5},{"width":0.5}]})").writeEntry("padding", 7);
    save(3, output->uuid(), "not a layout");

    const TileManager manager(output);
    for (const auto &[desktop, padding] : {std::pair(0, 10), {1, 10}, {2, 7}, {3, 10}}) {
        QCOMPARE(manager.rootTile(desktops[desktop])->padding(), padding);
        QCOMPARE(manager.rootTile(desktops[desktop])->childTile(0)->padding(), padding);
    }
    all.deleteGroup();
    VirtualDesktopManager::self()->setCount(1);
}

void WindowRepairsTest::lastTileOfColumn()
{
    // It gets what is left, as in a row.
    LogicalOutput *const output = workspace()->activeOutput();
    VirtualDesktop *const desktop = VirtualDesktopManager::self()->currentDesktop();
    KConfigGroup all = kwinApp()->config()->group(QStringLiteral("Tiling"));
    all.group(desktop->id()).group(output->uuid()).writeEntry("tiles", R"({"layoutDirection":"vertical","tiles":[{"height":0.25},{"height":0.5}]})");
    const TileManager manager(output);
    const RootTile *column = manager.rootTile(desktop);
    QCOMPARE(column->childCount(), 2);
    QCOMPARE(column->childTiles().last()->relativeGeometry(), RectF(0, 0.25, 1, 0.75));
    all.deleteGroup();
}

void WindowRepairsTest::unknownCommand()
{
    // Scripts can set any number.
    const auto before = options->commandWindow1();
    options->setCommandWindow1(Options::MouseCommand(99));
    QCOMPARE(options->commandWindow1(), Options::MouseNothing);
    options->setCommandWindow1(Options::MouseActivateRaiseOnReleaseAndPassClick);
    QCOMPARE(options->commandWindow1(), Options::MouseActivateRaiseOnReleaseAndPassClick);
    options->setCommandWindow1(before);
}

}

WAYLANDTEST_MAIN(KWin::WindowRepairsTest)
#include "window_repairs_test.moc"
