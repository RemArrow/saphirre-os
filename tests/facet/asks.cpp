// Lets scripts ask KWin's original code and ours for edges of the screen, shortcuts, menus, D-Bus calls, uniforms, windows,
// desktops and areas, and looks at what comes of it. Also which scripts are loaded and unloaded. Everything is cut out of
// the files in scripting. The scripts are real ones, the rest of KWin is simple and writes down what it hears. What is
// called asks for more edges and gives some back while it's called. See tests/facet/compare.sh and asks.sh.
//
// These things differ on purpose. asks.sh repairs the first three in the original too, the others are only asked of ours:
// - A callback that asked for one more menu or edge moved the list that was just being read, which is freed memory then.
// - A ScreenEdgeHandler with a mode that stands for nothing was undefined behaviour. Now it holds no edge.
// - A new script could get the number of another one that still runs, after others had gone.
// - A menu that contains itself never ended.
// - A desktop that had been removed could become the current one, and was freed soon after.
// - Sending no window to a screen, or a window to none, crashed. So did an effect that animated or grabbed none.
// - An area that ClientAreaOption doesn't know was undefined behaviour. Now it is empty.
#include <QtCore>
#include <QtGui>
#include <QtQml>
#include <algorithm>
#include <functional>
#include <ranges>

#include "compare.h"
#include "core/rect.h"
#include "effect/globals.h"
#include "facet/scripting.h"

namespace Facet = KWin::Facet;
using KWin::clientAreaOption;
using KWin::ElectricBorder;
using KWin::Rect;
using KWin::RectF;

static QStringList calls; // what the code did
static void did(const QString &what) { calls << what; }
static QString text(const QRectF &r) { return QStringLiteral("%1 %2 %3 %4").arg(r.x()).arg(r.y()).arg(r.width()).arg(r.height()); }

struct Named : QObject
{
    Named(const QString &name) { setObjectName(name), QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership); }
};
static QString text(const QObject *object) { return object ? object->objectName() : QStringLiteral("none"); }
struct LogicalOutput : Named
{
    using Named::Named;
};
struct VirtualDesktop : Named
{
    using Named::Named;
    QString id() const { return objectName(); }
};
struct TileManager
{
    LogicalOutput *of;
};
struct Window : Named
{
    using Named::Named;
    bool deleted = false, activity = true, desktop = true, minimized = false, hidden = false, away = false;
    QRectF area;
    LogicalOutput *screen = nullptr;
    bool isDeleted() const { return deleted; }
    bool isOnCurrentActivity() const { return activity; }
    bool isOnCurrentDesktop() const { return desktop; }
    bool isMinimized() const { return minimized; }
    bool isHidden() const { return hidden; }
    bool isHiddenByShowDesktop() const { return away; }
    bool hitTest(const QPointF &pos) const { return area.contains(pos); }
    LogicalOutput *output() const { return screen; }
    void sendToOutput(LogicalOutput *output) { did(QStringLiteral("%1 to %2").arg(objectName(), text(output))); }
};

using Progress = std::function<void(ElectricBorder, const QPointF &, LogicalOutput *)>;
struct ScreenEdges
{
    struct Touch
    {
        int border;
        QAction *action;
        Progress progress;
    };
    QList<Touch> touches;
    void reserve(ElectricBorder border, QObject *owner, const char *slot) { did(QStringLiteral("reserve %1 for %2 in %3").arg(int(border)).arg(text(owner), slot)); }
    void unreserve(ElectricBorder border, QObject *owner) { did(QStringLiteral("give back %1 of %2").arg(int(border)).arg(text(owner))); }
    void reserveTouch(ElectricBorder border, QAction *action, const Progress &progress = {})
    {
        did(QStringLiteral("reserve %1 for fingers of %2").arg(int(border)).arg(text(action->parent())));
        touches << Touch{border, action, progress};
        QObject::connect(action, &QObject::destroyed, [this, action] { unreserveTouch(ElectricBorder(-100), action); });
    }
    void unreserveTouch(ElectricBorder border, QAction *action)
    {
        touches.removeIf([&](const Touch &touch) {
            const bool gone = touch.action == action && (border == -100 || touch.border == border);
            gone ? did(QStringLiteral("give back %1 for fingers").arg(touch.border)) : void();
            return gone;
        });
    }
};
static ScreenEdges *theEdges = nullptr;

struct Workspace
{
    QList<Window *> stacking;
    QList<LogicalOutput *> screens;
    static Workspace *self();
    ScreenEdges *screenEdges() const { return theEdges; }
    const QList<Window *> &stackingOrder() const { return stacking; }
    QList<LogicalOutput *> outputs() const { return screens; }
    LogicalOutput *findOutput(const QString &name) const
    {
        const auto at = std::ranges::find(screens, name, &QObject::objectName);
        return at == screens.end() ? nullptr : *at;
    }
    TileManager *tileManager(LogicalOutput *output)
    {
        static QHash<LogicalOutput *, TileManager *> managers;
        return output ? managers.contains(output) ? managers[output] : managers.insert(output, new TileManager{output}).value() : nullptr;
    }
    RectF clientArea(clientAreaOption option, const LogicalOutput *output) const { return RectF(int(option), screens.indexOf(output), 100, 200); }
    RectF clientArea(clientAreaOption option, const Window *window) const { return clientArea(option, window->output()); }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }
Workspace *Workspace::self() { return &theWorkspace; }

struct VirtualDesktopManager
{
    QList<VirtualDesktop *> all;
    static VirtualDesktopManager *self();
    QList<VirtualDesktop *> desktops() const { return all; }
    void setCurrent(VirtualDesktop *desktop) { did("current " + text(desktop)); }
    void setCurrent(VirtualDesktop *desktop, LogicalOutput *output) { did("current " + text(desktop) + " on " + text(output)); }
    VirtualDesktop *currentDesktop(LogicalOutput *output) const { return all[theWorkspace.screens.indexOf(output) + 1]; }
    void removeVirtualDesktop(const QString &id) { did("remove " + id); }
    void moveVirtualDesktop(VirtualDesktop *desktop, int position) { did(QStringLiteral("move %1 to %2").arg(text(desktop)).arg(position)); }
};
static VirtualDesktopManager theDesktops;
VirtualDesktopManager *VirtualDesktopManager::self() { return &theDesktops; }

struct KGlobalAccel
{
    static KGlobalAccel *self() { return nullptr; }
    bool setShortcut(QAction *action, const QList<QKeySequence> &keys)
    {
        did(QStringLiteral("shortcut %1 '%2' %3 of %4").arg(action->objectName(), action->text(), QKeySequence::listToString(keys), text(action->parent())));
        return true;
    }
};
class QMenu : public QObject
{
public:
    QMenu(const QString &title, QObject *parent)
        : QObject(parent)
        , action(new QAction(title, this))
    {
        ++made;
    }
    void addAction(QAction *entry) { entries << entry; }
    QAction *menuAction() const { return action; }
    static inline int made = 0;
    QList<QAction *> entries;
    QAction *action;
};

// D-Bus
static QString text(const QVariantList &list)
{
    QString all;
    QDebug(&all) << list;
    return all;
}
struct QDBusMessage
{
    QVariantList list;
    QString what;
    static QDBusMessage createMethodCall(const QString &service, const QString &path, const QString &interface, const QString &method) { return {{}, QStringList{service, path, interface, method}.join(' ')}; }
    void setArguments(const QVariantList &arguments) { list = arguments; }
    QVariantList arguments() const { return list; }
};
struct QDBusError
{
    QString message() const { return QStringLiteral("no"); }
};
struct QDBusPendingCall
{
};
struct QDBusConnection
{
    static QDBusConnection sessionBus() { return {}; }
    QDBusPendingCall asyncCall(const QDBusMessage &message) { return did("call " + message.what + ' ' + text(message.list)), QDBusPendingCall(); }
};
struct QDBusPendingCallWatcher : QObject
{
    static inline QList<QDBusPendingCallWatcher *> all;
    static inline QVariantList answer;
    static inline bool fails = false;
    std::function<void(QDBusPendingCallWatcher *)> then;
    QDBusPendingCallWatcher(const QDBusPendingCall &, QObject *parent)
        : QObject(parent)
    {
        all << this;
    }
    void finished(QDBusPendingCallWatcher *) { }
    bool isError() const { return fails; }
    QDBusError error() const { return {}; }
    QDBusMessage reply() const { return {answer, {}}; }
};
static QVariant dbusToVariant(const QVariant &value) { return value; }

// What effects need
struct EffectWindow
{
    QHash<int, QVariant> all;
    QVariant data(int role) const { return all.value(role); }
    void setData(int role, const QVariant &value) { all[role] = value, did(QStringLiteral("role %1 %2").arg(role).arg(value.value<void *>() != nullptr)); }
};
static struct
{
    bool works = true;
    bool makeOpenGLContextCurrent() { return works; }
    void registerRealtimeTouchBorder(ElectricBorder border, QAction *action, const Progress &progress) { theEdges->reserveTouch(border, action, progress); }
} theEffects, *effects = &theEffects;
struct GLShader
{
    static inline bool knows = true;
    static bool took(const char *name, std::initializer_list<float> numbers)
    {
        QString all = QString::fromUtf8(name);
        for (float number : numbers) {
            all += QStringLiteral(" %1").arg(std::bit_cast<quint32>(number), 0, 16);
        }
        return did("uniform " + all), knows;
    }
    bool setUniform(const char *name, float x) { return took(name, {x}); }
    bool setUniform(const char *name, const QVector2D &v) { return took(name, {v.x(), v.y()}); }
    bool setUniform(const char *name, const QVector3D &v) { return took(name, {v.x(), v.y(), v.z()}); }
    bool setUniform(const char *name, const QVector4D &v) { return took(name, {v.x(), v.y(), v.z(), v.w()}); }
    bool setUniform(const char *name, const QColor &color) { return did(color.name(QColor::HexArgb)), knows; }
};
struct ShaderBinder
{
    ShaderBinder(GLShader *) { did("shader"); }
    ~ShaderBinder() { did("no shader"); }
};
static GLShader theShader;

#undef qCWarning
#define qCWarning(...) QNoDebug()

#define SCRIPT                                                                                                              \
    QJSEngine *m_engine;                                                                                                    \
    QJSValueList m_userActionsMenuCallbacks;                                                                                \
    using QObject::connect;                                                                                                 \
    template<typename F>                                                                                                    \
    static void connect(QDBusPendingCallWatcher *watcher, void (QDBusPendingCallWatcher::*)(QDBusPendingCallWatcher *), QObject *, F then) \
    {                                                                                                                       \
        watcher->then = then;                                                                                               \
    }                                                                                                                       \
    QString fileName() const { return QString(); }                                                                          \
    void callDBus(const QString &service, const QString &path, const QString &interface, const QString &method, const QJSValue &arg1, const QJSValue &arg2, \
                  const QJSValue &arg3, const QJSValue &arg4, const QJSValue &arg5, const QJSValue &arg6, const QJSValue &arg7, const QJSValue &arg8, const QJSValue &arg9); \
    bool registerShortcut(const QString &objectName, const QString &text, const QString &keySequence, const QJSValue &callback); \
    bool registerScreenEdge(int edge, const QJSValue &callback);                                                            \
    bool unregisterScreenEdge(int edge);                                                                                    \
    bool registerTouchScreenEdge(int edge, const QJSValue &callback);                                                       \
    bool unregisterTouchScreenEdge(int edge);                                                                               \
    void registerUserActionsMenu(const QJSValue &callback);                                                                 \
    QList<QAction *> actionsForUserActionMenu(Window *client, QMenu *parent);                                               \
    bool slotBorderActivated(ElectricBorder border);

#define EFFECT                                                                                                              \
    enum DataRole {                                                                                                         \
        WindowAddedGrabRole = 1,                                                                                            \
        WindowClosedGrabRole,                                                                                               \
    };                                                                                                                      \
    QJSEngine *m_engine;                                                                                                    \
    GLShader *findShader(uint id) const { return id == 1 ? &theShader : nullptr; }                                          \
    bool isGrabbed(EffectWindow *w, DataRole grabRole);                                                                     \
    bool grab(EffectWindow *w, DataRole grabRole, bool force);                                                              \
    bool ungrab(EffectWindow *w, DataRole grabRole);                                                                        \
    void registerShortcut(const QString &objectName, const QString &text, const QString &keySequence, const QJSValue &callback); \
    bool registerScreenEdge(int edge, const QJSValue &callback);                                                            \
    bool registerRealtimeScreenEdge(int edge, const QJSValue &callback);                                                    \
    bool unregisterScreenEdge(int edge);                                                                                    \
    bool registerTouchScreenEdge(int edge, const QJSValue &callback);                                                       \
    bool unregisterTouchScreenEdge(int edge);                                                                               \
    bool borderActivated(ElectricBorder border);                                                                            \
    void setUniform(uint shaderId, const QString &name, const QJSValue &value);

#define HANDLER                                                                                                             \
    enum Edge {                                                                                                             \
        TopEdge,                                                                                                            \
        EDGE_COUNT = 8,                                                                                                     \
        NoEdge,                                                                                                             \
    };                                                                                                                      \
    enum class Mode {                                                                                                       \
        Pointer,                                                                                                            \
        Touch,                                                                                                              \
    };                                                                                                                      \
    explicit ScreenEdgeHandler(QObject *parent);                                                                            \
    void setEnabled(bool enabled);                                                                                          \
    void setEdge(Edge edge);                                                                                                \
    void setMode(Mode mode);                                                                                                \
    void enabledChanged() { did("enabled changed"); }                                                                       \
    void edgeChanged() { did("edge changed"); }                                                                             \
    void modeChanged() { did("mode changed"); }                                                                             \
    void activated() { did("activated"); }                                                                                  \
    bool borderActivated(ElectricBorder edge);                                                                              \
    bool m_enabled;                                                                                                         \
    Edge m_edge;                                                                                                            \
    Mode m_mode = Mode::Pointer;                                                                                            \
    QAction *m_action;

#define WRAPPER                                                                                                             \
    struct WorkspaceWrapper                                                                                                 \
    {                                                                                                                       \
        enum ClientAreaOption {                                                                                             \
            PlacementArea,                                                                                                  \
            ScreenArea = 7,                                                                                                 \
        };                                                                                                                  \
        void setCurrentDesktop(VirtualDesktop *desktop);                                                                    \
        VirtualDesktop *currentDesktopForScreen(LogicalOutput *output) const;                                               \
        void setCurrentDesktopForScreen(VirtualDesktop *desktop, LogicalOutput *output);                                    \
        RectF clientArea(ClientAreaOption option, const Window *c) const;                                                   \
        RectF clientArea(ClientAreaOption option, Window *c) const;                                                         \
        RectF clientArea(ClientAreaOption option, LogicalOutput *output, VirtualDesktop *desktop) const;                    \
        void removeDesktop(VirtualDesktop *desktop) const;                                                                  \
        void moveDesktop(VirtualDesktop *desktop, int position);                                                            \
        QList<Window *> windowAt(const QPointF &pos, int count) const;                                                      \
        void sendClientToScreen(Window *client, LogicalOutput *output);                                                     \
        TileManager *tilingForScreen(const QString &screenName) const;                                                      \
    };

using LoadScriptList = QList<QPair<bool, QPair<QString, QString>>>;
static LoadScriptList wanted; // what the settings say
struct AnyScript : QObject
{
    int id;
    QString file, name;
    const char *kind;
    AnyScript(const char *kind, int id, const QString &file, const QString &name, QObject *parent)
        : QObject(parent)
        , id(id)
        , file(file)
        , name(name.isNull() ? file : name)
        , kind(kind)
    {
        did(QStringLiteral("new %1 %2 %3 '%4'").arg(kind).arg(id).arg(file, this->name));
    }
    ~AnyScript() override { did(QStringLiteral("gone %1").arg(id)); }
    int scriptId() const { return id; }
    const QString &pluginName() const { return name; }
    void run() { did(QStringLiteral("run %1").arg(id)); }
};
#define LOADING                                                                                                             \
    using AbstractScript = AnyScript;                                                                                       \
    struct Script : AbstractScript                                                                                          \
    {                                                                                                                       \
        Script(int id, const QString &file, const QString &name, QObject *parent) : AbstractScript("JavaScript", id, file, name, parent) { } \
    };                                                                                                                      \
    struct DeclarativeScript : AbstractScript                                                                               \
    {                                                                                                                       \
        DeclarativeScript(int id, const QString &file, const QString &name, QObject *parent) : AbstractScript("QML", id, file, name, parent) { } \
    };                                                                                                                      \
    struct Scripting : QObject                                                                                              \
    {                                                                                                                       \
        std::unique_ptr<QRecursiveMutex> m_scriptsLock = std::make_unique<QRecursiveMutex>();                               \
        QList<AbstractScript *> scripts;                                                                                    \
        ~Scripting() override { disconnect(), qDeleteAll(std::exchange(scripts, {})); }                                     \
        LoadScriptList queryScriptsToLoad() { return wanted; }                                                              \
        void start();                                                                                                       \
        bool isScriptLoaded(const QString &pluginName) const;                                                               \
        AbstractScript *findScript(const QString &pluginName) const;                                                        \
        bool unloadScript(const QString &pluginName);                                                                       \
        void runScripts();                                                                                                  \
        void scriptDestroyed(QObject *object);                                                                              \
        template<typename AnyScript>                                                                                        \
        int load(const QString &filePath, const QString &pluginName);                                                       \
        int loadScript(const QString &filePath, const QString &pluginName);                                                 \
        int loadDeclarativeScript(const QString &filePath, const QString &pluginName);                                      \
    };

namespace Before
{
#include "asks-old-first.inc"
struct Script : Named
{
    SCRIPT
    QHash<int, QJSValueList> m_screenEdgeCallbacks;
    QHash<int, QAction *> m_touchScreenEdgeCallbacks;
    Script(QJSEngine *engine) : Named("the script"), m_engine(engine) { }
    QAction *scriptValueToAction(const QJSValue &value, QMenu *parent);
    QAction *createAction(const QString &title, const QJSValue &item, QMenu *parent);
    QAction *createMenu(const QString &title, const QJSValue &items, QMenu *parent);
};
struct ScriptedEffect : Named
{
    EFFECT
    QHash<int, QJSValueList> edges, realtimeEdges;
    QHash<int, QAction *> m_touchScreenEdgeCallbacks;
    QHash<int, QJSValueList> &screenEdgeCallbacks() { return edges; }
    QHash<int, QJSValueList> &realtimeScreenEdgeCallbacks() { return realtimeEdges; }
    ScriptedEffect(QJSEngine *engine) : Named("the effect"), m_engine(engine) { }
};
struct ScreenEdgeHandler : QObject
{
    HANDLER
    void enableEdge();
    void disableEdge();
};
WRAPPER
#include "asks-old.inc"
namespace Loading
{
LOADING
#include "asks-old-loading.inc"
}
}
namespace After
{
#include "asks-new-first.inc"
struct Script : Named
{
    SCRIPT
    ScriptHooks m_hooks;
    Script(QJSEngine *engine) : Named("the script"), m_engine(engine), m_hooks(ScriptHooks::Kind::Script, this, engine, "slotBorderActivated") { }
    QAction *menuEntry(const QJSValue &entry, QMenu *parent, uint depth, Facet::MenuReading &reading);
};
struct ScriptedEffect : Named
{
    EFFECT
    ScriptHooks m_hooks;
    ScriptedEffect(QJSEngine *engine) : Named("the effect"), m_engine(engine), m_hooks(ScriptHooks::Kind::Effect, this, engine, "borderActivated") { }
};
struct ScreenEdgeHandler : QObject
{
    HANDLER
    void hold(bool on);
    template<typename T>
    bool change(T &what, T to);
};
WRAPPER
#include "asks-new.inc"
namespace Loading
{
LOADING
#include "asks-new-loading.inc"
}
}

static QMap<QByteArray, int> found; // differences of each kind
static void differ(const char *what, const QString &now, const QString &was)
{
    if (now != was && ++differences && ++found[what] <= 3) {
        printf("%s:\n  %s\ninstead of\n  %s\n", what, qPrintable(now.left(1500)), qPrintable(was.left(1500)));
    }
}
template<size_t N>
static QString one(const char *const (&of)[N]) { return QString::fromUtf8(of[roll(N)]); }

struct Op
{
    int what, edge, which;
    QPointF by;
};
static Op someOp(bool isInside)
{
    static const int odd[] = {-1, 9, 10, 57, INT_MAX, INT_MIN};
    // Inside a call edges only come and go. Otherwise it wouldn't end.
    return Op{roll(isInside ? 7 : 14), roll(12) ? roll(5) : odd[roll(6)], roll(64), QPointF(roll(-9.0, 9.0), roll(200))};
}

// A script and an effect, and somebody who uses the edges and the keys
template<typename Script, typename Effect>
struct Side
{
    QJSEngine engine;
    QAction door; // how the scripts get to this program
    ScreenEdges edges;
    std::unique_ptr<Script> script;
    std::unique_ptr<Effect> effect;
    QList<QJSValue> things;
    QList<Op> inside;
    int insideLeft = 0;
    LogicalOutput screen{"a screen"};

    Side()
    {
        QJSEngine::setObjectOwnership(&door, QJSEngine::CppOwnership);
        engine.globalObject().setProperty("door", engine.newQObject(&door));
        engine.evaluate(R"(
            function say(text) { door.text = 'say ' + text; door.trigger(); }
            function act(number) { door.text = 'act ' + number; door.trigger(); }
            function about(x) { return x === null || typeof x != 'object' ? String(x) : 'width' in x ? x.width + ' x ' + x.height : x.objectName + ' ' + x.text; }
            function watch(x) { return new Proxy(x, {get(from, name) { say('look at ' + String(name)); return from[name]; }}); }
        )");
        QObject::connect(&door, &QAction::triggered, &door, [this] {
            const QString text = door.text();
            if (text.startsWith("say ")) {
                did(text);
            } else if (insideLeft-- > 0) {
                const int number = text.mid(4).toInt();
                number < 0 ? script->registerUserActionsMenu(things[0]) : act(inside[number]);
            }
        });
    }
    ~Side() { theEdges = &edges, script.reset(), effect.reset(); }
    void start(const QStringList &texts, const QList<Op> &operations)
    {
        theEdges = &edges;
        script.reset(), effect.reset();
        script = std::make_unique<Script>(&engine), effect = std::make_unique<Effect>(&engine);
        things.clear(), inside = operations, insideLeft = 25;
        for (const QString &text : texts) {
            things << engine.evaluate(text);
        }
    }
    void act(const Op &op)
    {
        const QJSValue &thing = things[op.which % things.size()];
        const bool forEffect = op.which & 32;
        const auto ask = [&](const auto &question) { did(forEffect ? question(*effect) ? "yes" : "no" : question(*script) ? "yes" : "no"); };
        switch (op.what) {
        case 0:
        case 1:
            ask([&](auto &who) { return who.registerScreenEdge(op.edge, thing); });
            break;
        case 2:
            ask([&](auto &who) { return who.unregisterScreenEdge(op.edge); });
            break;
        case 3:
            ask([&](auto &who) { return who.registerTouchScreenEdge(op.edge, thing); });
            break;
        case 4:
            ask([&](auto &who) { return who.unregisterTouchScreenEdge(op.edge); });
            break;
        case 5:
            did(effect->registerRealtimeScreenEdge(op.edge, thing) ? "yes" : "no");
            break;
        case 6: {
            const QString name = QStringLiteral("name %1").arg(op.edge), keys = op.which % 3 ? "Meta+Ctrl+K" : "nonsense, , +";
            forEffect ? effect->registerShortcut(name, "text", keys, thing) : void(did(script->registerShortcut(name, "text", keys, thing) ? "yes" : "no"));
            break;
        }
        case 7:
        case 8:
        case 9:
            did((forEffect ? effect->borderActivated(ElectricBorder(op.edge)) : script->slotBorderActivated(ElectricBorder(op.edge))) ? "used" : "not used");
            break;
        case 10:
        case 11:
            if (!edges.touches.isEmpty()) {
                const ScreenEdges::Touch touch = edges.touches[op.which % edges.touches.size()];
                if (op.what == 10) {
                    touch.action->trigger();
                } else if (touch.progress) {
                    touch.progress(ElectricBorder(touch.border), op.by, &screen);
                }
            }
            break;
        default:
            const QObject *who = forEffect ? static_cast<QObject *>(effect.get()) : script.get();
            if (const auto actions = who->template findChildren<QAction *>(); !actions.isEmpty()) {
                actions[op.which % actions.size()]->trigger();
            }
        }
    }
    QString play(const QList<Op> &operations)
    {
        calls.clear();
        for (const Op &op : operations) {
            act(op);
            did(engine.hasError() ? engine.catchError().toString() : ".");
        }
        script.reset(), effect.reset();
        return calls.join("\n  ");
    }
};
using OldSide = Side<Before::Script, Before::ScriptedEffect>;
using NewSide = Side<After::Script, After::ScriptedEffect>;

static QString someThing(int number, int insides)
{
    if (roll(8) == 0) {
        return one({"null", "undefined", "5", "'f'", "({})", "[]", "(class A {})", "Math.max", "(function*() { })"});
    }
    QString text = QStringLiteral("(function(...all) { say('%1 ' + all.map(about).join(', ')); ").arg(number);
    for (int i = roll(3); i > 0; --i) {
        text += QStringLiteral("act(%1); ").arg(roll(insides));
    }
    return text + (roll(6) ? "})" : "throw 'no'; })");
}

static int share = 1;
static void edges()
{
    OldSide before;
    NewSide after;
    qsizetype all = 0, called = 0, nested = 0;
    for (int round = 0; round < 15000 / share; ++round) {
        QStringList things;
        QList<Op> inside, operations;
        for (int i = 0; i < 8; ++i) {
            things << someThing(i, 8), inside << someOp(true);
        }
        for (int i = 0; i < 40; ++i) {
            operations << someOp(false);
        }
        before.start(things, inside);
        const QString was = before.play(operations);
        after.start(things, inside);
        const QString now = after.play(operations);
        differ("edges and shortcuts", now, was);
        all += operations.size(), called += now.count("say "), nested += 25 - std::max(after.insideLeft, 0);
    }
    printf("%lld wishes for edges and shortcuts, %lld callbacks, %lld wishes inside of them\n", qlonglong(all), qlonglong(called), qlonglong(nested));
}

static QString someEntry(int deep)
{
    QStringList fields;
    if (roll(12)) {
        fields << "text: " + (roll(6) ? QStringLiteral("'entry %1'").arg(roll(100)) : one({"''", "5", "null", "undefined", "{}", "[]"}));
    }
    if (roll(8)) {
        fields << "triggered: " + (roll(8) ? QStringLiteral("function(a) { say('go ' + about(a) + a.checked); }") : one({"5", "null", "'x'", "{}"}));
    }
    for (const char *name : {"checkable: ", "checked: "}) {
        if (roll(2)) {
            fields << name + one({"true", "false", "1", "0", "'x'", "''", "null", "{}", "NaN"});
        }
    }
    if (deep > 0 && roll(3) == 0) {
        QStringList items;
        for (int i = roll(5); i > 0; --i) {
            items << (roll(8) ? someEntry(deep - 1) : one({"5", "null", "", "'x'", "[]", "function() { }"}));
        }
        fields << "items: " + (roll(10) ? "[" + items.join(",") + "]" : one({"undefined", "null", "{length: 2}", "'ab'", "5", "new Array(7)"}));
    }
    const QString object = "{" + fields.join(", ") + "}";
    return roll(3) ? object : "watch(" + object + ")";
}
static void describe(const QList<QAction *> &actions, const QObject *parent, int deep = 0)
{
    for (QAction *action : actions) {
        did(QStringLiteral("%1%2 %3 %4").arg(QString(deep, '-'), action->text()).arg(action->isCheckable()).arg(action->isChecked()));
        if (QMenu *menu = dynamic_cast<QMenu *>(action->parent()); menu && menu->action == action) {
            did(menu->parent() == parent ? "a menu" : "a menu of another");
            describe(menu->entries, menu, deep + 1);
        } else {
            did(action->parent() == parent ? "an entry" : "an entry of another");
            action->trigger();
        }
    }
}

static void menus()
{
    OldSide before;
    NewSide after;
    Window window("a window");
    window.setProperty("text", "of mine");
    int entries = 0;
    for (int round = 0; round < 30000 / share; ++round) {
        QStringList functions;
        for (int i = 1 + roll(3); i > 0; --i) {
            functions << (roll(12) ? QString("(function(w) { say('for ' + about(w)); ") + (roll(12) ? "" : "act(-1); ") + "return (" + (roll(12) ? someEntry(3) : one({"5", "null", "undefined", "[]", "(new Error('x'))"})) + "); })"
                                   : one({"5", "null", "(function() { throw 'no'; })", "({})"}));
        }
        const auto ask = [&](auto &side) {
            side.start(functions, {});
            calls.clear();
            QMenu menu("top", nullptr);
            for (const QJSValue &function : side.things) {
                side.script->registerUserActionsMenu(function);
                did(side.engine.hasError() ? side.engine.catchError().toString() : ".");
            }
            describe(side.script->actionsForUserActionMenu(roll(30) ? &window : nullptr, &menu), &menu);
            return calls.join("\n  ");
        };
        const std::mt19937 again = dice;
        const QString was = ask(before);
        dice = again;
        const QString now = ask(after);
        differ("menus", now, was);
        entries += now.count("an entry") + now.count("a menu");
    }
    printf("%d times the menus of a script, %d entries\n", 30000 / share, entries);

    // Only for ours, because the original never comes back from these.
    for (const char *endless : {"(function() { const m = {text: 'm', items: []}; m.items.push(m); return m; })", "(function() { const m = {text: 'm', items: []}; m.items.push(m, m, m); return m; })",
                                "(function() { return {text: 'm', items: new Array(2147483647)}; })"}) {
        after.start({endless}, {});
        QMenu menu("top", nullptr);
        QMenu::made = 0;
        after.script->registerUserActionsMenu(after.things[0]);
        const auto actions = after.script->actionsForUserActionMenu(&window, &menu);
        if (actions.size() != 1 || QMenu::made > 60) {
            printf("%d menus of an endless one\n", QMenu::made), ++differences;
        }
    }
}

static void calling()
{
    OldSide before;
    NewSide after;
    int answered = 0;
    for (int round = 0; round < 30000 / share; ++round) {
        QStringList arguments;
        for (int i = 0; i < 9; ++i) {
            arguments << (i < 5 || roll(3) == 0 ? one({"undefined", "undefined", "5", "'x'", "null", "[1, 'a']", "({a: 1})", "true", "2.5", "(function(...all) { say(all.map(about).join(' ')); })"}) : "undefined");
        }
        QDBusPendingCallWatcher::fails = roll(6) == 0;
        QDBusPendingCallWatcher::answer = QVariantList{roll(9), one({"yes", "no"})}.mid(0, roll(3));
        const auto ask = [&](auto &side) {
            side.start(arguments, {});
            calls.clear();
            const auto &a = side.things;
            side.script->callDBus("org.example", "/path", "interface", "Method", a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]);
            for (QDBusPendingCallWatcher *watcher : std::exchange(QDBusPendingCallWatcher::all, {})) {
                did("waits"), watcher->then(watcher);
            }
            return calls.join("\n  ");
        };
        const QString was = ask(before), now = ask(after);
        differ("calls on D-Bus", now, was);
        answered += now.contains("waits");
    }
    printf("%d calls on D-Bus, %d with somebody who waits for the answer\n", 30000 / share, answered);
}

static void effectsOnly()
{
    OldSide before;
    NewSide after;
    int took = 0;
    for (int round = 0; round < 200000 / share; ++round) {
        const auto number = [] { return roll(5) ? QString::number(roll(-2.0, 2.0), 'g', 17) : one({"NaN", "'5'", "undefined", "1e300", "-0", "{}", "null"}); };
        QString value;
        if (roll(2)) {
            QStringList numbers;
            for (int i = roll(6); i > 0; --i) {
                numbers << number();
            }
            value = "[" + numbers.join(",") + "]";
        } else {
            value = "(" + (roll(2) ? number() : one({"'red'", "'#80ff0000'", "'no colour'", "''", "null", "{}", "true", "colour", "nothing", "function() { }"})) + ")";
        }
        effects->works = roll(20), GLShader::knows = roll(5);
        const int id = roll(10) ? 1 : roll(3);
        const auto ask = [&](auto &side) {
            side.engine.globalObject().setProperty("colour", side.engine.toScriptValue(QVariant(QColor(1, 2, 3, 4))));
            side.engine.globalObject().setProperty("nothing", side.engine.toScriptValue(QVariant(QSizeF(1, 2))));
            side.start({value}, {});
            calls.clear();
            side.effect->setUniform(id, QStringLiteral("größe"), side.things[0]);
            did(side.engine.hasError() ? side.engine.catchError().toString() : ".");
            return calls.join("\n  ");
        };
        const QString was = ask(before), now = ask(after);
        differ("uniforms", now, was);
        took += now.contains("uniform ");
    }
    effects->works = GLShader::knows = true;
    printf("%d values for shaders, %d with numbers\n", 200000 / share, took);

    before.start({"5"}, {}), after.start({"5"}, {});
    int refused = 0;
    for (int round = 0; round < 20000 / share; ++round) {
        EffectWindow a, b;
        QObject other;
        QString was, now;
        for (int step = 0; step < 12; ++step) {
            const int role = 1 + roll(2), what = roll(5);
            const bool force = roll(3) == 0;
            const auto ask = [&](auto &effect, EffectWindow &window) {
                using Role = std::remove_cvref_t<decltype(effect)>::DataRole;
                calls.clear();
                if (what == 4) {
                    window.setData(role, QVariant::fromValue(static_cast<void *>(&other)));
                    return calls.join(' ');
                }
                const bool yes = what == 0 ? effect.isGrabbed(&window, Role(role)) : what == 1 ? effect.ungrab(&window, Role(role)) : effect.grab(&window, Role(role), force);
                return calls.join(' ') + (yes ? " yes" : " no");
            };
            differ("windows of effects", now = ask(*after.effect, b), was = ask(*before.effect, a));
            refused += now.endsWith(" no");
        }
    }
    using Role = After::ScriptedEffect::DataRole;
    if (after.effect->isGrabbed(nullptr, Role(1)) || after.effect->grab(nullptr, Role(1), true) || !after.effect->ungrab(nullptr, Role(1))) {
        printf("no window is not like one that nobody has\n"), ++differences;
    }
    printf("%d times an effect wants a window for itself, %d times not so\n", 240000 / share, refused);
}

static void handlers()
{
    int held = 0;
    for (int round = 0; round < 100000 / share; ++round) {
        ScreenEdges edgesA, edgesB;
        Before::ScreenEdgeHandler before(nullptr);
        After::ScreenEdgeHandler after(nullptr);
        before.setObjectName("handler"), after.setObjectName("handler");
        for (int step = 0; step < 12; ++step) {
            const int what = roll(5), edge = roll(6) ? roll(10) : roll(2) ? -1 : 100, mode = roll(8) ? roll(2) : 2 + roll(5);
            const bool on = roll(2);
            const auto ask = [&](auto &handler, ScreenEdges &edges) {
                using Handler = std::remove_cvref_t<decltype(handler)>;
                theEdges = &edges, calls.clear();
                switch (what) {
                case 0:
                    handler.setEnabled(on);
                    break;
                case 1:
                    handler.setEdge(typename Handler::Edge(edge));
                    break;
                case 2:
                    handler.setMode(typename Handler::Mode(mode));
                    break;
                case 3:
                    did(handler.borderActivated(ElectricBorder(edge)) ? "yes" : "no");
                    break;
                case 4:
                    handler.m_action->trigger();
                }
                return calls.join("\n  ");
            };
            const QString was = ask(before, edgesA), now = ask(after, edgesB);
            differ("handlers of edges", now, was);
            held += now.contains("reserve ");
        }
    }
    printf("%d changes of handlers of edges, %d with a new edge\n", 1200000 / share, held);
}

static void wrapper()
{
    LogicalOutput screens[4] = {{"screen 0"}, {"screen 1"}, {"screen 2"}, {"screen that has gone"}};
    VirtualDesktop desktops[5] = {{"desktop 0"}, {"desktop 1"}, {"desktop 2"}, {"desktop 3"}, {"desktop that has gone"}};
    for (int i = 0; i < 3; ++i) {
        theWorkspace.screens << &screens[i];
    }
    for (int i = 0; i < 4; ++i) {
        theDesktops.all << &desktops[i];
    }
    std::vector<std::unique_ptr<Window>> windows;
    for (int i = 0; i < 10; ++i) {
        windows.push_back(std::make_unique<Window>(QStringLiteral("window %1").arg(i)));
    }
    Before::WorkspaceWrapper before;
    After::WorkspaceWrapper after;
    int hit = 0, wrong = 0;
    for (int round = 0; round < 500000 / share; ++round) {
        theWorkspace.stacking.clear();
        for (int i = roll(11); i > 0; --i) {
            Window *window = windows[i - 1].get();
            window->deleted = roll(6) == 0, window->activity = roll(8), window->desktop = roll(8), window->minimized = roll(8) == 0, window->hidden = roll(12) == 0, window->away = roll(12) == 0;
            window->area = QRectF(roll(100), roll(100), 20 + roll(100), 20 + roll(100)), window->screen = &screens[roll(3)];
            theWorkspace.stacking << window;
        }
        LogicalOutput *screen = roll(12) ? &screens[roll(4)] : nullptr;
        VirtualDesktop *desktop = roll(12) ? &desktops[roll(5)] : nullptr;
        Window *window = theWorkspace.stacking.isEmpty() || roll(12) == 0 ? nullptr : theWorkspace.stacking[roll(theWorkspace.stacking.size())];
        const int what = roll(11), option = roll(6) ? roll(8) : roll(2) ? 8 + roll(100) : -1 - roll(100), count = roll(5) - 1, position = roll(12) - 3;
        const QPointF place(roll(200), roll(200));
        const QString name = one({"screen 0", "screen 2", "", "screen"});
        const auto ask = [&](auto &wrapper) {
            using Option = std::remove_cvref_t<decltype(wrapper)>::ClientAreaOption;
            calls.clear();
            switch (what) {
            case 0:
                wrapper.setCurrentDesktop(desktop);
                break;
            case 1:
                wrapper.setCurrentDesktopForScreen(desktop, screen);
                break;
            case 2:
                did(text(wrapper.currentDesktopForScreen(screen)));
                break;
            case 3:
                did(text(QRectF(roll(2) ? wrapper.clientArea(Option(option), window) : wrapper.clientArea(Option(option), static_cast<const Window *>(window)))));
                break;
            case 4:
                did(text(QRectF(wrapper.clientArea(Option(option), screen, desktop))));
                break;
            case 5:
                wrapper.removeDesktop(desktop);
                break;
            case 6:
                wrapper.moveDesktop(desktop, position);
                break;
            case 7:
                wrapper.sendClientToScreen(window, screen);
                break;
            case 8:
                if (TileManager *manager = wrapper.tilingForScreen(name)) {
                    did(text(manager->of));
                }
                break;
            default:
                for (Window *one : wrapper.windowAt(place, count)) {
                    did(text(one));
                }
            }
            return calls.join("\n  ");
        };
        // What the original doesn't survive
        const bool noDesktop = !theDesktops.all.contains(desktop), noScreen = !theWorkspace.screens.contains(screen), noArea = option < 0 || option > 7;
        const bool isWrong = (what == 0 && noDesktop) || (what == 1 && (noDesktop || noScreen)) || (what == 7 && (!window || noScreen)) || ((what == 3 || what == 4) && noArea);
        const std::mt19937 again = dice;
        const QString was = isWrong ? what == 3 || what == 4 ? "0 0 0 0" : "" : ask(before);
        dice = again;
        const QString now = ask(after);
        differ("the workspace", now, was);
        hit += what > 8 && !now.isEmpty(), wrong += isWrong;
    }
    printf("%d calls about the workspace, %d with things that have gone or never were, %d times windows at a place\n", 500000 / share, wrong, hit);
}

static void loading()
{
    int loaded = 0;
    for (int round = 0; round < 30000 / share; ++round) {
        QList<QPair<int, LoadScriptList>> steps;
        for (int i = 0; i < 14; ++i) {
            LoadScriptList list;
            for (int j = roll(4); j >= 0; --j) {
                const QString name = one({"tiler", "corners", "Ünsichtbar", "minimize", "", "tiler"});
                list << qMakePair(bool(roll(2)), qMakePair("/" + name + ".js", roll(8) ? name : QString()));
            }
            steps << qMakePair(roll(7), list);
        }
        const auto ask = [&](auto &&scripting) {
            calls.clear();
            for (const auto &[what, list] : steps) {
                const auto &[javaScript, script] = list[0];
                switch (what) {
                case 0:
                    wanted = list, scripting.start();
                    break;
                case 1:
                case 2:
                    did(QString::number(javaScript ? scripting.loadScript(script.first, script.second) : scripting.loadDeclarativeScript(script.first, script.second)));
                    break;
                case 3:
                case 4:
                    did(scripting.unloadScript(script.second) ? "unloaded" : "not there");
                    break;
                case 5:
                    did(scripting.isScriptLoaded(script.second) ? "there" : "not there");
                    break;
                case 6:
                    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete); // now they go
                }
            }
            return calls.join("\n  ");
        };
        const QString was = ask(Before::Loading::Scripting()), now = ask(After::Loading::Scripting());
        differ("loading", now, was);
        loaded += now.count("new ");
    }
    printf("%d times scripts come and go, %d of them new\n", 420000 / share, loaded);
}

template<typename T, typename From>
static void convertAll(const QList<From> &from, QStringList &to)
{
    for (const From &one : from) {
        T result;
        QString all;
        QDebug debug(&all);
        debug << qSetRealNumberPrecision(17);
        if (!QMetaType::convert(QMetaType::fromType<From>(), &one, QMetaType::fromType<T>(), &result)) {
            debug << "not at all";
        } else if constexpr (requires { result.x(); result.width(); }) {
            debug << result.x() << result.y() << result.width() << result.height();
        } else {
            debug << result;
        }
        to << all;
    }
    QMetaType::unregisterConverterFunction(QMetaType::fromType<From>(), QMetaType::fromType<T>());
}
static void conversions()
{
    QJSEngine engine;
    QList<QJSValue> objects;
    QList<QRect> rects;
    QList<QRectF> exactRects;
    QList<Rect> ourRects;
    QList<RectF> ourExactRects;
    for (int i = 0; i < 40000; ++i) {
        QStringList fields;
        for (const char *name : {"x", "y", "width", "height"}) {
            if (roll(12)) {
                fields << QLatin1StringView(name) + ": " + (roll(8) ? QString::number(roll(-3000.0, 3000.0), 'g', 17) : one({"NaN", "'12'", "1e20", "-Infinity", "null", "{}", "true", "-0", "'x'"}));
            }
        }
        objects << engine.evaluate(roll(20) ? "({" + fields.join(',') + "})" : one({"5", "null", "undefined", "'x'", "[1, 2, 3, 4]"}));
        rects << QRect(roll(9000) - 4000, roll(9000), roll(4000) - 5, roll(4000));
        exactRects << QRectF(roll(-1e4, 1e4), roll(-1e4, 1e4), roll(-5.0, 1e4), roll(-5.0, 1e4));
        ourRects << Rect(rects.last().x(), rects.last().y(), roll(500), roll(500)), ourExactRects << RectF(exactRects.last().x(), roll(0.0, 1.0), roll(0.0, 1e3), roll(0.0, 1e3));
    }
    const auto ask = [&](void (*prepare)()) {
        prepare();
        QStringList all;
        convertAll<QRect>(objects, all), convertAll<QRectF>(objects, all), convertAll<QPoint>(objects, all), convertAll<QPointF>(objects, all), convertAll<QSize>(objects, all);
        convertAll<QSizeF>(objects, all), convertAll<Rect>(objects, all), convertAll<RectF>(objects, all);
        convertAll<Rect>(rects, all), convertAll<RectF>(exactRects, all), convertAll<QRect>(ourRects, all), convertAll<QRectF>(ourExactRects, all);
        return all;
    };
    const QStringList was = ask(Before::converters), now = ask(After::converters);
    for (qsizetype i = 0; i < std::max(was.size(), now.size()); ++i) {
        differ("rectangles, places and sizes", now.value(i, "missing"), was.value(i, "missing"));
    }
    printf("%lld objects that become rectangles, places and sizes\n", qlonglong(now.size()));

    QRectF result;
    const auto convert = [&](void (*prepare)()) {
        prepare();
        const double time = nanoseconds([&] { keep(QMetaType::convert(QMetaType::fromType<QJSValue>(), &objects[1], QMetaType::fromType<QRectF>(), &result)); });
        QMetaType::unregisterConverterFunction(QMetaType::fromType<QJSValue>(), QMetaType::fromType<QRectF>());
        return time;
    };
    printTimesHeader();
    printTimes("an object as a rectangle", convert(Before::converters), convert(After::converters));
}

static void times()
{
    OldSide before;
    NewSide after;
    const auto measure = [&](const char *what, const auto &work) {
        const auto time = [&](auto &side) {
            side.start({"(function() { })", "(function() { return {text: 'm', items: [{text: 'a', triggered: () => 1}, {text: 'b', triggered: () => 1, checkable: true, checked: true}]}; })"}, {});
            return nanoseconds([&] { calls.clear(), work(side); });
        };
        const double was = time(before);
        printTimes(what, was, time(after));
    };
    measure("an edge for a script and back", [](auto &side) { side.script->registerScreenEdge(3, side.things[0]), side.script->unregisterScreenEdge(3); });
    measure("the pointer at an edge", [](auto &side) {
        if (!side.script->slotBorderActivated(ElectricBorder(3))) {
            side.script->registerScreenEdge(3, side.things[0]);
        }
    });
    Window window("a window");
    measure("a menu with two entries", [&](auto &side) {
        if (side.script->m_userActionsMenuCallbacks.isEmpty()) {
            side.script->registerUserActionsMenu(side.things[1]);
        }
        QMenu menu("top", nullptr);
        keep(side.script->actionsForUserActionMenu(&window, &menu));
    });
    measure("a call on D-Bus", [](auto &side) { const QJSValue none, five(5); side.script->callDBus("a", "b", "c", "d", five, five, none, none, none, none, none, none, none); });
    Before::WorkspaceWrapper old;
    After::WorkspaceWrapper ours;
    printTimes("the windows at a place", nanoseconds([&] { keep(old.windowAt(QPointF(80, 80), -1)); }), nanoseconds([&] { keep(ours.windowAt(QPointF(80, 80), -1)); }));
    ScreenEdges edges;
    theEdges = &edges;
    Before::ScreenEdgeHandler oldHandler(nullptr);
    After::ScreenEdgeHandler handler(nullptr);
    oldHandler.setEdge(oldHandler.TopEdge), handler.setEdge(handler.TopEdge);
    printTimes("a handler on and off", nanoseconds([&] { calls.clear(), oldHandler.setEnabled(false), oldHandler.setEnabled(true); }), nanoseconds([&] { calls.clear(), handler.setEnabled(false), handler.setEnabled(true); }));
}

int main(int argc, char **argv)
{
    qInstallMessageHandler([](QtMsgType type, const QMessageLogContext &, const QString &text) {
        if (type == QtFatalMsg) {
            printf("%s\n", qPrintable(text));
        }
    });
    qputenv("QT_QPA_PLATFORM", "offscreen");
    QGuiApplication application(argc, argv);
    setvbuf(stdout, nullptr, _IOLBF, 0); // so that it's known how far it got
    // asks 10 edges: only every tenth round, and only one part
    const QByteArray only = argc > 2 ? argv[2] : "";
    share = std::max(argc > 1 ? atoi(argv[1]) : 1, 1);
    const std::pair<const char *, void (*)()> parts[] = {{"edges", edges}, {"menus", menus}, {"calling", calling}, {"effects", effectsOnly}, {"handlers", handlers}, {"wrapper", wrapper}, {"loading", loading}, {"conversions", conversions}};
    for (const auto &[name, part] : parts) {
        if (only.isEmpty() || only == name) {
            part();
        }
    }
    times();
    for (const auto &[what, times] : found.asKeyValueRange()) {
        printf("%d %s differ\n", times, what.constData());
    }
    printf("asks: %d differences\n", differences);
    return differences != 0;
}
