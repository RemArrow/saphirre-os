/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// What scripts can do that made KWin's original crash, hang or use memory that was gone. Scripts are files that people
// download, so none of this may happen again.

#include "kwin_wayland_test.h"

#include "effect/effecthandler.h"
#include "effect/effectloader.h"
#include "input.h"
#include "options.h"
#include "pointer_input.h"
#include "scripting/scriptedeffect.h"
#include "scripting/scripting.h"
#include "scripting/workspace_wrapper.h"
#include "tiles/tilemanager.h"
#include "virtualdesktops.h"
#include "wayland_server.h"
#include "window.h"
#include "workspace.h"

#include <KConfigGroup>
#include <KWayland/Client/surface.h>

#include <QAction>
#include <QJSEngine>
#include <QMenu>
#include <QPointer>
#include <QSignalSpy>
#include <QTemporaryDir>

#include <malloc.h>

namespace KWin
{

struct Toplevel
{
    std::unique_ptr<KWayland::Client::Surface> surface = Test::createSurface();
    std::unique_ptr<Test::XdgToplevel> shell = Test::createXdgToplevelSurface(surface.get());
    Window *window = Test::renderAndWaitForShown(surface.get(), QSize(100, 50), Qt::blue);
};

static const QString s_name = QStringLiteral("hostile");

// Each one has a folder of its own, because Qt remembers what is in the folders of QML files.
struct ScriptFile
{
    QTemporaryDir folder;
    QString name = folder.filePath(QStringLiteral("script"));

    explicit ScriptFile(const QByteArray &script)
    {
        QFile file(name);
        if (!file.open(QIODevice::WriteOnly) || file.write(script) != script.size()) {
            qFatal("There is no place for a script");
        }
    }
};

// An effect whose script can unload it
class HostileEffect : public ScriptedEffect
{
public:
    bool load(const QByteArray &script)
    {
        const ScriptFile file(script);
        if (!init(s_name, file.name)) {
            return false;
        }
        QObject *const loader = effects->findChild<EffectLoader *>();
        return loader && QMetaObject::invokeMethod(loader, "effectLoaded", Q_ARG(KWin::Effect *, this), Q_ARG(QString, s_name))
            && effects->isEffectLoaded(s_name);
    }
    QJSValue result(const char *name)
    {
        return engine()->globalObject().property(QString::fromLatin1(name));
    }
};

class ScriptRepairsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanup();
    void strangeCalls();
    void removedDesktop();
    void removedTile();
    void windowThatHasGone();
    void endlessMenu();
    void menuThatRegistersMenus();
    void edgeThatRegistersEdges();
    void unknownEdgeMode();
    void listThatHasGone();
    void effectAndLostWindow();
    void effectThatUnloadsItself();
    void effectThatGoesInTheMiddle_data();
    void effectThatGoesInTheMiddle();
    void unknownNumbers();
    void typeForAllAnimations();
    void scriptsThatLeave();

private:
    AbstractScript *load(const QByteArray &script, bool qml = false);
    QJSValue result(const char *name);
    QJSEngine *m_engine = nullptr;
};

void ScriptRepairsTest::initTestCase()
{
    mallopt(M_PERTURB, 0x5a); // so that nothing is left in memory that has been given back
    qRegisterMetaType<KWin::Effect *>();
    QVERIFY(waylandServer()->init(qAppName()));

    KSharedConfigPtr config = KSharedConfig::openConfig(QString(), KConfig::SimpleConfig);
    KConfigGroup plugins(config, QStringLiteral("Plugins"));
    for (const QString &name : EffectLoader().listOfKnownEffects()) {
        plugins.writeEntry(name + QStringLiteral("Enabled"), false);
    }
    KConfigGroup windows = config->group(QStringLiteral("Windows"));
    for (const char *key : {"ElectricBorderPushbackPixels", "ElectricBorderDelay", "ElectricBorderCooldown"}) {
        windows.writeEntry(key, 0);
    }
    config->sync();
    kwinApp()->setConfig(config);

    qputenv("KWIN_EFFECTS_FORCE_ANIMATIONS", "1");
    kwinApp()->start();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
}

void ScriptRepairsTest::init()
{
    QVERIFY(Test::setupWaylandConnection());
    input()->pointer()->warp(QPointF(640, 512));
}

void ScriptRepairsTest::cleanup()
{
    Scripting *const scripting = workspace()->scripting();
    if (scripting->isScriptLoaded(s_name)) {
        scripting->unloadScript(s_name);
        QTRY_VERIFY(!scripting->isScriptLoaded(s_name));
    }
    effects->unloadEffect(s_name);
    VirtualDesktopManager::self()->setCount(1);
    Test::destroyWaylandConnection();
}

AbstractScript *ScriptRepairsTest::load(const QByteArray &script, bool qml)
{
    const ScriptFile file(script);
    Scripting *const scripting = workspace()->scripting();
    qml ? scripting->loadDeclarativeScript(file.name, s_name) : scripting->loadScript(file.name, s_name);
    AbstractScript *const loaded = scripting->findScript(s_name);
    if (!loaded) {
        return nullptr;
    }
    QSignalSpy running(loaded, &AbstractScript::runningChanged);
    loaded->run();
    if (running.isEmpty() && !running.wait()) {
        return nullptr;
    }
    m_engine = loaded->findChild<QJSEngine *>();
    return loaded;
}

QJSValue ScriptRepairsTest::result(const char *name)
{
    return m_engine->globalObject().property(QString::fromLatin1(name));
}

void ScriptRepairsTest::strangeCalls()
{
    // No window, no screen, and an area that doesn't exist.
    Toplevel a;
    QVERIFY(a.window);
    QVERIFY(load(R"(
        const screen = workspace.screens[0], desktop = workspace.desktops[0], window = workspace.windowList()[0];
        const calls = [
            () => workspace.sendClientToScreen(null, screen),
            () => workspace.sendClientToScreen(window, null),
            () => workspace.sendClientToScreen(null, null),
            () => workspace.setCurrentDesktopForScreen(null, null),
            () => workspace.setCurrentDesktopForScreen(desktop, null),
            () => workspace.clientArea(99, screen, desktop),
            () => workspace.clientArea(-1, screen, desktop),
            () => workspace.clientArea(99, window),
            () => workspace.clientArea(KWin.MaximizeArea, null, null),
            () => workspace.tilingForScreen("no such screen"),
            () => workspace.windowAt({x: NaN, y: -1e300}, -5),
            () => workspace.rootTile(null, null),
        ];
        var done = 0, width = 0;
        for (const call of calls) {
            try {
                const area = call();
                width += area && area.width ? area.width : 0;
            } catch (error) {
            }
            ++done;
        }
        var real = workspace.clientArea(KWin.ScreenArea, screen, desktop).width;
    )"));
    QCOMPARE(result("done").toInt(), 12);
    QCOMPARE(result("width").toNumber(), 0);
    QCOMPARE(result("real").toNumber(), 1280);
    QCOMPARE(a.window->output(), workspace()->outputs().constFirst());
}

void ScriptRepairsTest::removedDesktop()
{
    // It is still there for a moment after it was removed, and must not come back in that time.
    VirtualDesktopManager *const manager = VirtualDesktopManager::self();
    manager->setCount(3);
    QVERIFY(load(R"(
        const old = workspace.desktops[1];
        workspace.removeDesktop(old);
        workspace.removeDesktop(old);
        workspace.currentDesktop = old;
        workspace.setCurrentDesktopForScreen(old, workspace.screens[0]);
        workspace.moveDesktop(old, 0);
        var count = workspace.desktops.length;
    )"));
    QCOMPARE(result("count").toInt(), 2);
    QCOMPARE(manager->desktops().size(), 2);
    QVERIFY(manager->desktops().contains(manager->currentDesktop()));
    QTest::qWait(10);
    QVERIFY(manager->desktops().contains(manager->currentDesktop()));
}

void ScriptRepairsTest::removedTile()
{
    QVERIFY(load(R"(
        const root = workspace.tilingForScreen(workspace.screens[0]).rootTile;
        const old = root.tiles[root.tiles.length - 1];
        var before = root.tiles.length;
        old.remove();
        var split = old.split(1), after = root.tiles.length;
        old.remove();
        old.moveByPixels({x: 1e300, y: NaN});
    )"));
    QCOMPARE(result("after").toInt(), result("before").toInt() - 1);
    QCOMPARE(result("split").property(QStringLiteral("length")).toInt(), 0);
}

void ScriptRepairsTest::windowThatHasGone()
{
    // A closed window can be in a script for as long as it fades out.
    auto a = std::make_unique<Toplevel>();
    QVERIFY(a->window);
    QVERIFY(load(R"(
        var managed, tile = workspace.tilingForScreen(workspace.screens[0]).rootTile.tiles[0];
        workspace.windowRemoved.connect(window => { managed = tile.manage(window) || tile.manage(null); });
    )"));
    Window *const window = a->window;
    a.reset();
    QVERIFY(Test::waitForWindowClosed(window));
    QVERIFY(result("managed").isBool());
    QVERIFY(!result("managed").toBool());
    QVERIFY(workspace()->rootTile(workspace()->activeOutput())->childTile(0)->windows().isEmpty());
}

void ScriptRepairsTest::endlessMenu()
{
    // A menu in itself, once in a row and once as a tree that doubles with every step.
    Toplevel a;
    QVERIFY(a.window);
    QVERIFY(load(R"(
        const row = {text: "row"}, tree = {text: "tree"};
        row.items = [row];
        tree.items = [tree, tree];
        registerUserActionsMenu(() => row);
        registerUserActionsMenu(() => tree);
        registerUserActionsMenu(() => ({text: "long", items: new Proxy([], {get: (list, name) => name === "length" ? 2147483647 : list[name]})}));
        registerUserActionsMenu(() => ({text: "fine", triggered: () => {}}));
    )"));
    QMenu menu;
    QElapsedTimer timer;
    timer.start();
    const QList<QAction *> actions = workspace()->scripting()->actionsForUserActionMenu(a.window, &menu);
    QVERIFY(timer.elapsed() < 10000);
    QVERIFY(actions.size() >= 2);
    QCOMPARE(actions.constLast()->text(), QStringLiteral("fine"));
}

void ScriptRepairsTest::menuThatRegistersMenus()
{
    Toplevel a;
    QVERIFY(a.window);
    QVERIFY(load(R"(
        const more = () => {
            for (let i = 0; i < 100; ++i) {
                registerUserActionsMenu(() => ({text: "more", triggered: () => {}}));
            }
            return {text: "first", triggered: () => {}};
        };
        registerUserActionsMenu(more);
    )"));
    QMenu menu;
    QCOMPARE(workspace()->scripting()->actionsForUserActionMenu(a.window, &menu).size(), 1);
    QCOMPARE(workspace()->scripting()->actionsForUserActionMenu(a.window, &menu).size(), 101);
}

// The pointer goes to the left or right edge and back, so slowly that the edge is ready again.
static void touch(int x)
{
    static quint32 time = 0;
    Test::pointerMotion(QPointF(x, 512), time += 1000);
    Test::pointerMotion(QPointF(640, 512), time += 1000);
}

void ScriptRepairsTest::edgeThatRegistersEdges()
{
    // The new ones are called the next time, and an edge can be given back while it is used.
    QVERIFY(load(R"(
        var count = 0;
        registerScreenEdge(KWin.ElectricLeft, () => {
            for (let i = 0; i < 100; ++i) {
                registerScreenEdge(KWin.ElectricLeft, () => { ++count; });
            }
        });
        registerScreenEdge(KWin.ElectricRight, () => { unregisterScreenEdge(KWin.ElectricRight); ++count; });
        registerScreenEdge(KWin.ElectricRight, () => { ++count; });
    )"));
    touch(0);
    QCOMPARE(result("count").toInt(), 0);
    touch(0);
    QCOMPARE(result("count").toInt(), 100);
    touch(1279);
    QCOMPARE(result("count").toInt(), 102);
    touch(1279);
    QCOMPARE(result("count").toInt(), 102);
}

void ScriptRepairsTest::unknownEdgeMode()
{
    AbstractScript *const script = load("import org.kde.kwin\nScreenEdgeHandler {\n    property int count: 0\n    edge: ScreenEdgeHandler.LeftEdge\n"
                                        "    onActivated: ++count\n}\n", true);
    QVERIFY(script);
    QObject *handler = nullptr;
    for (QObject *const child : script->children()) {
        handler = child->property("mode").isValid() ? child : handler;
    }
    QVERIFY(handler);
    const auto count = [&] {
        touch(0);
        return handler->property("count").toInt();
    };
    QCOMPARE(count(), 1);
    handler->setProperty("mode", 5);
    QCOMPARE(count(), 1);
    handler->setProperty("mode", 0);
    QCOMPARE(count(), 2);
}

void ScriptRepairsTest::listThatHasGone()
{
    // A filter says what changes, once each, and forgets a list of windows that a script has destroyed.
    AbstractScript *const script = load(R"(
        import QtQuick
        import org.kde.kwin

        Item {
            id: all
            property string heard: ""
            property WindowFilterModel filter: WindowFilterModel {
                onActivityChanged: all.heard += "a"
                onDesktopChanged: all.heard += "d"
                onScreenNameChanged: all.heard += "s"
                onFilterChanged: all.heard += "f"
                onWindowTypeChanged: all.heard += "w"
                onMinimizedWindowsChanged: all.heard += "m"
            }
            Component {
                id: list
                WindowModel {}
            }
            Component.onCompleted: {
                const windows = list.createObject(null);
                filter.windowModel = windows;
                for (let i = 0; i < 2; ++i) {
                    filter.activity = "one";
                    filter.desktop = Workspace.desktops[0];
                    filter.screenName = Workspace.screens[0].name;
                    filter.filter = "x";
                    filter.windowType = WindowFilterModel.Dock;
                    filter.minimizedWindows = false;
                }
                for (let i = 0; i < 2; ++i) {
                    filter.activity = undefined;
                    filter.desktop = undefined;
                    filter.screenName = undefined;
                    filter.windowType = undefined;
                }
                windows.destroy();
            }
        }
    )", true);
    QVERIFY(script);
    QObject *all = nullptr;
    for (QObject *const child : script->children()) {
        all = child->property("heard").isValid() ? child : all;
    }
    QVERIFY(all);
    QCOMPARE(all->property("heard").toString(), QStringLiteral("adsfwmadsw"));
    QObject *const filter = all->property("filter").value<QObject *>();
    QVERIFY(filter);
    QTRY_VERIFY(!filter->property("windowModel").value<QObject *>());
}

void ScriptRepairsTest::effectAndLostWindow()
{
    // Qt itself refuses a window that has been destroyed, but none at all gets through.
    auto a = std::make_unique<Toplevel>();
    QVERIFY(a->window);
    auto *const effect = new HostileEffect;
    QVERIFY(effect->load(R"(
        const window = effects.stackingOrder[0];
        var errors = 0, grabbed = false, tries = 0;
        function again() {
            for (const lost of [window, null]) {
                for (const call of [
                    () => effect.animate(lost, Effect.Opacity, 100, 0),
                    () => effect.set(lost, Effect.Opacity, 100, 0),
                    () => animate({window: lost, duration: 100, type: Effect.Opacity, to: 0}),
                    () => { grabbed |= effect.isGrabbed(lost, Effect.WindowClosedGrabRole); },
                    () => { grabbed |= effect.grab(lost, Effect.WindowClosedGrabRole, true); },
                    () => effect.ungrab(lost, Effect.WindowClosedGrabRole),
                ]) {
                    try {
                        call();
                    } catch (error) {
                        ++errors;
                    }
                }
            }
            ++tries;
        }
        effects.desktopAdded.connect(again);
    )"));
    const QPointer<EffectWindow> window = a->window->effectWindow();
    a.reset();
    QTRY_VERIFY(!window);
    VirtualDesktopManager::self()->setCount(2);
    QCOMPARE(effect->result("tries").toInt(), 1);
    QCOMPARE(effect->result("errors").toInt(), 9);
    QVERIFY(!effect->result("grabbed").toBool());
}

void ScriptRepairsTest::effectThatUnloadsItself()
{
    // Its engine is still in the middle of the call then.
    const QPointer<HostileEffect> effect = new HostileEffect;
    QVERIFY(effect->load(R"(
        effects.desktopAdded.connect(() => {
            effects.unloadEffect("hostile");
            for (let i = 0; ; ++i) {
                effect.pluginId;
            }
        });
    )"));
    VirtualDesktopManager::self()->setCount(2);
    QVERIFY(!effect);
    QVERIFY(!effects->isEffectLoaded(s_name));
    QTest::qWait(10);
}

void ScriptRepairsTest::effectThatGoesInTheMiddle_data()
{
    QTest::addColumn<QByteArray>("script");

    // A signal of the effect, on which it unloads itself, and what brings it about
    QTest::newRow("an animation ends") << QByteArray("effect.animationEnded.connect(leave); play(false);");
    QTest::newRow("it gets the whole screen") << QByteArray("effect.isActiveFullScreenEffectChanged.connect(leave); start = () => play(true);");
    QTest::newRow("it gets the whole screen twice") << QByteArray(R"(effect.isActiveFullScreenEffectChanged.connect(leave);
        start = () => animate({window: window, duration: 10, animations: [{type: Effect.Opacity, to: 0.5, fullScreen: true}, {type: Effect.Scale, to: 0.5}]});)");
    QTest::newRow("the whole screen is free again") << QByteArray("effect.isActiveFullScreenEffectChanged.connect(() => { if (!effect.isActiveFullScreenEffect) { leave(); } }); play(true);");
    QTest::newRow("it cancels what has the whole screen") << QByteArray(R"(effect.isActiveFullScreenEffectChanged.connect(() => { if (!effect.isActiveFullScreenEffect) { leave(); } });
        const all = [effect.animate(window, Effect.Opacity, 100000, 0.5, 1, 0, 0, 0, true), effect.animate(window, Effect.Scale, 100000, 0.5)];
        start = () => effect.cancel(all);)");
    QTest::newRow("somebody else unloads it") << QByteArray(R"(effect.isActiveFullScreenEffectChanged.connect(() => { if (!effect.isActiveFullScreenEffect) { leave(); } });
        effect.animate(window, Effect.Opacity, 100000, 0.5, 1, 0, 0, 0, true);)");
    QTest::newRow("new settings") << QByteArray("effect.configChanged.connect(leave);");
}

void ScriptRepairsTest::effectThatGoesInTheMiddle()
{
    // What called the script isn't done then, and must not touch the effect any more.
    Toplevel a;
    QVERIFY(a.window);
    QFETCH(QByteArray, script);
    const QPointer<HostileEffect> effect = new HostileEffect;
    QVERIFY(effect->load(R"(
        const window = effects.stackingOrder[0];
        const leave = () => effects.unloadEffect("hostile");
        const play = whole => effect.animate(window, Effect.Opacity, 10, 0.5, 1, 0, 0, 0, whole);
        var start = () => {};
        effects.desktopAdded.connect(() => start());
    )" + script));
    QVERIFY(effect);
    VirtualDesktopManager::self()->setCount(2);
    if (qstrcmp(QTest::currentDataTag(), "somebody else unloads it") == 0) {
        effects->unloadEffect(s_name);
    } else if (qstrcmp(QTest::currentDataTag(), "new settings") == 0) {
        Q_EMIT options->animationSpeedChanged();
    }
    QTRY_VERIFY(!effect);
    QVERIFY(!effects->isEffectLoaded(s_name));
    QVERIFY(!effects->activeFullScreenEffect());

    // The others go on.
    auto *const next = new HostileEffect;
    QVERIFY(next->load("var ended = 0; effect.animationEnded.connect(() => { ++ended; }); effect.animate(effects.stackingOrder[0], Effect.Opacity, 10, 0.5);"));
    QTRY_COMPARE(next->result("ended").toInt(), 1);
}

// Only an enum with a type of its own may hold a number that it has no name for. The compiler is free to believe that others
// never do.
template<typename Enum>
concept HoldsAnyNumber = requires { Enum{99u}; };

void ScriptRepairsTest::unknownNumbers()
{
    QVERIFY(HoldsAnyNumber<ElectricBorder>);
    QVERIFY(HoldsAnyNumber<DataRole>);
    QVERIFY(HoldsAnyNumber<AnimationEffect::Direction>);
    QVERIFY(HoldsAnyNumber<ScriptedEffect::DataRole>);
    QVERIFY(HoldsAnyNumber<QtScriptWorkspaceWrapper::ClientAreaOption>);
    QVERIFY(HoldsAnyNumber<QtScriptWorkspaceWrapper::ElectricBorder>);
    QVERIFY(HoldsAnyNumber<XwaylandEavesdropsMode>);
    QVERIFY(HoldsAnyNumber<XwaylandCrashPolicy>);
    QVERIFY(HoldsAnyNumber<PlacementPolicy>);
    QVERIFY(HoldsAnyNumber<Options::FocusPolicy>);
    QVERIFY(HoldsAnyNumber<Options::ActivationDesktopPolicy>);
    QVERIFY(HoldsAnyNumber<Options::WindowOperation>);
    QVERIFY(HoldsAnyNumber<MaximizeMode>);

    // Nothing that a script says for an enum has to be in it.
    const auto command = options->commandWindow1();
    const auto corner = options->pictureInPictureHomeCorner();
    for (const char *number : {"99", "-1", "2147483647", "-2147483648"}) {
        QVERIFY(load(QByteArrayLiteral("options.commandWindow1 = N; options.pictureInPictureHomeCorner = N;").replace("N", number)));
        QCOMPARE(options->commandWindow1(), Options::MouseNothing);
        QCOMPARE(options->pictureInPictureHomeCorner(), Options::BottomRightCorner);
        cleanup();
        init();
    }
    options->setCommandWindow1(command);
    options->setPictureInPictureHomeCorner(corner);

    Toplevel a;
    QVERIFY(a.window);
    auto *const effect = new HostileEffect;
    QVERIFY(effect->load(R"(
        const window = effects.stackingOrder[0];
        var begun = 0;
        for (const number of [99, -1, 2147483647, -2147483648]) {
            begun += effect.animate(window, number, 10, 1) > 0;
            begun += effect.animate(window, Effect.Opacity, 10, 1, 1, 0, number) > 0;
            begun += animate({window: window, type: number, curve: number, duration: 10, to: 1}).length;
        }
    )"));
    QCOMPARE(effect->result("begun").toInt(), 12);
    QTRY_VERIFY(!effect->isActive());
}

void ScriptRepairsTest::typeForAllAnimations()
{
    // An object that says a type for all animations but no time isn't one more animation, which would divide by that time.
    Toplevel a;
    QVERIFY(a.window);
    auto *const effect = new HostileEffect;
    QVERIFY(effect->load(R"(
        const window = effects.stackingOrder[0];
        var ended = 0;
        effect.animationEnded.connect(() => { ++ended; });
        var one = animate({window: window, type: Effect.Opacity, animations: [{duration: 10, from: 0.5, to: 1}]}).length;
        var two = animate({window: window, type: Effect.Opacity, duration: 10, to: 1, animations: [{from: 0.5}]}).length;
    )"));
    QCOMPARE(effect->result("one").toInt(), 1);
    QCOMPARE(effect->result("two").toInt(), 2);
    QTRY_VERIFY(!effect->isActive());
    QCOMPARE(effect->result("ended").toInt(), 3);
}

void ScriptRepairsTest::scriptsThatLeave()
{
    // Both kinds leave the list, also when they go at once.
    Scripting *const scripting = workspace()->scripting();
    for (const bool qml : {false, true}) {
        AbstractScript *const script = load(qml ? "import QtQml\nQtObject {}\n" : "var fine = true;", qml);
        QVERIFY(script);
        QVERIFY(scripting->isScriptLoaded(s_name));
        delete script;
        QVERIFY(!scripting->isScriptLoaded(s_name));
        QVERIFY(!scripting->findScript(s_name));
    }
}

}

WAYLANDTEST_MAIN(KWin::ScriptRepairsTest)
#include "script_repairs_test.moc"
