// Stand-ins for everything that a toplevel window has to do with. toplevels.cpp includes this twice, once around KWin's original
// code and once around ours.
struct Tile
{
    Qt::Edges anchors() const { return facts.anchors; }
};
struct SurfaceInterface;
struct ClientConnection
{
    QString securityContextAppId() const { return {}; }
};
struct SurfaceInterface
{
    int number;
    ClientConnection theClient;
    ClientConnection *client() { return &theClient; }
    void setPreferredBufferScale(double scale) { did("buffer scale", scale); }
    void setPreferredBufferTransform(int) { did("transform"); }
    void setPreferredColorDescription(int) { did("color"); }
};
struct Session
{
    QVariant read() const { return {}; }
    void sendRestored() { did("restored"); }
};
struct XdgSurfaceInterface
{
    RectF windowGeometry() const { return facts.drawn; }
};
struct XdgToplevelInterface : ToplevelTypes
{
    XdgSurfaceInterface theSurface;
    Session theSession;
    XdgToplevelInterface *parent = nullptr;
    SurfaceInterface *mine = nullptr;
    XdgSurfaceInterface *xdgSurface() { return &theSurface; }
    Session *session() { return facts.session ? &theSession : nullptr; }
    XdgToplevelInterface *parentXdgToplevel() { return parent; }
    SurfaceInterface *surface() { return mine; }
    quint32 sendConfigure(QSizeF size, States states)
    {
        did("configure", size, int(states));
        return 7;
    }
    void sendConfigureBounds(QSizeF size) { did("bounds", size); }
    void sendWmCapabilities(Capabilities capabilities) { did("capabilities", int(capabilities)); }
    bool isConfigured() const { return true; }
};
struct PlasmaShellSurfaceInterface : PlasmaTypes
{
    Role role() const { return Role(facts.role); }
    bool panelTakesFocus() const { return facts.panelFocus; }
    bool isPositionSet() const { return facts.positionSet; }
    bool wantsOpenUnderCursor() const { return facts.underCursor; }
};
struct XdgToplevelDecorationV1Interface : DecorationTypes
{
    Mode preferredMode() const { return Mode(facts.wish); }
    void sendConfigure(Mode mode) { did("frame", int(mode)); }
};
struct ServerSideDecorationManagerInterface : OldDecorationTypes
{
};
struct ServerSideDecorationInterface
{
    ServerSideDecorationManagerInterface::Mode preferredMode() const { return ServerSideDecorationManagerInterface::Mode(facts.oldWish); }
    void setMode(ServerSideDecorationManagerInterface::Mode mode) { did("old frame", int(mode)); }
};
struct XdgToplevelSessionData : SessionValues
{
    static std::optional<XdgToplevelSessionData> parse(const QVariant &)
    {
        if (!facts.saved) {
            return std::nullopt;
        }
        return XdgToplevelSessionData{facts.values};
    }
};
struct LogicalOutput
{
    int number;
};
struct VirtualDesktop
{
    int number;
};
static VirtualDesktop someDesktops[4]{{0}, {1}, {2}, {3}};
static LogicalOutput someOutputs[2]{{0}, {1}};
static QString names(const QList<VirtualDesktop *> &desktops)
{
    QString all;
    for (const auto desktop : desktops) {
        all += QString::number(desktop->number) + QChar(' ');
    }
    return all;
}
struct VirtualDesktopManager
{
    static VirtualDesktopManager *self()
    {
        static VirtualDesktopManager it;
        return &it;
    }
    VirtualDesktop *desktopForId(const QString &id) const
    {
        const int number = id.toInt();
        return number < 4 ? &someDesktops[number] : nullptr;
    }
    VirtualDesktop *currentDesktop(LogicalOutput *output) const { return &someDesktops[output->number]; }
};
struct Rules
{
    enum Kind {
        All,
        DecorationPolicy,
    };
    template<typename T>
    T say(const char *what, T value) const
    {
        did(what, value);
        return value;
    }
    QPointF checkPosition(QPointF position) const { return facts.fixedPosition ? QPointF(4, 4) : position; }
    std::optional<QPointF> checkPositionSafe(bool) const { return facts.fixedPosition ? std::optional(QPointF(4, 4)) : std::nullopt; }
    QSizeF checkSize(QSizeF size, bool init = false) const
    {
        if (init) {
            did("size rule", size);
        }
        return facts.fixedSize ? QSizeF(300, 200) : size;
    }
    bool checkCloseable(bool set) const { return set; }
    bool checkFullScreen(bool set, bool init = false) const
    {
        if (init) {
            did("fullscreen rule", set);
        }
        return facts.fullscreenRule < 2 ? facts.fullscreenRule : set;
    }
    MaximizeMode checkMaximize(MaximizeMode mode, bool init = false) const
    {
        if (init) {
            did("maximize rule", int(mode));
        }
        return facts.maximizeRule < 4 ? MaximizeMode(facts.maximizeRule) : mode;
    }
    bool checkMinimize(bool set, bool init = false) const
    {
        if (init) {
            did("minimize rule", set);
        }
        return facts.minimizeRule < 2 ? facts.minimizeRule : set;
    }
    double checkOpacityInactive(double opacity) const { return opacity; }
    QStringList checkActivity(const QStringList &activities, bool) const { return say("activities", activities); }
    QList<VirtualDesktop *> checkDesktops(const QList<VirtualDesktop *> &desktops, bool) const
    {
        did("desktops", names(desktops));
        return desktops;
    }
    QString checkDesktopFile(const QString &name, bool) const { return name; }
    bool checkSkipTaskbar(bool set, bool) const { return say("skip taskbar", set); }
    bool checkSkipPager(bool set, bool) const { return say("skip pager", set); }
    bool checkSkipSwitcher(bool set, bool) const { return say("skip switcher", set); }
    bool checkKeepAbove(bool set, bool) const { return say("above", set); }
    bool checkKeepBelow(bool set, bool) const { return say("below", set); }
    QString checkShortcut(const QString &shortcut, bool) const { return say("shortcut", shortcut); }
    KWin::DecorationPolicy checkDecorationPolicy(KWin::DecorationPolicy policy, bool) const
    {
        did("policy", int(policy));
        return policy;
    }
    bool checkExcludeFromCapture(bool set, bool) const { return say("capture", set); }
};
struct Placement
{
    std::optional<std::variant<QPointF, RectF, MaximizeMode>> place(const void *, const RectF &) const
    {
        did("ask placement");
        return facts.placement == 0 ? std::nullopt
            : facts.placement == 1  ? std::optional<std::variant<QPointF, RectF, MaximizeMode>>(QPointF(1, 1))
                                    : std::optional<std::variant<QPointF, RectF, MaximizeMode>>(MaximizeFull);
    }
};
struct RuleBook
{
    void discardUsed(const void *, bool) { did("discard rules"); }
};
namespace KDecoration3
{
enum class Style {
    Titled,
    Shadow,
};
struct DecorationState
{
    QMarginsF borders() const { return facts.borders; }
    std::shared_ptr<DecorationState> clone() const { return std::make_shared<DecorationState>(); }
};
struct Decoration
{
    Style theStyle;
    Style style() const { return theStyle; }
    std::shared_ptr<DecorationState> nextState() const { return std::make_shared<DecorationState>(); }
    void apply(const std::shared_ptr<DecorationState> &) { did("apply frame"); }
    void nextStateChanged() { }
};
}
namespace Decoration
{
struct DecorationBridge
{
    static bool hasPlugin() { return facts.plugin; }
    static QSet<KDecoration3::Style> supportedStyles() { return facts.shadows ? QSet<KDecoration3::Style>{KDecoration3::Style::Shadow} : QSet<KDecoration3::Style>{}; }
    KDecoration3::Decoration *createDecoration(const void *, KDecoration3::Style style)
    {
        did("create frame", int(style));
        return facts.frameFails ? nullptr : new KDecoration3::Decoration{style};
    }
};
}
struct Workspace
{
    Placement thePlacement;
    RuleBook theBook;
    Decoration::DecorationBridge theBridge;
    static Workspace *self()
    {
        static Workspace it;
        return &it;
    }
    QString outputLayoutId() const { return facts.layout; }
    LogicalOutput *activeOutput() const { return someOutputs; }
    RectF clientArea(int kind, const void *, const LogicalOutput *) const { return kind == PlacementArea ? facts.area : RectF(); }
    Placement *placement() { return &thePlacement; }
    RuleBook *rulebook() { return &theBook; }
    Decoration::DecorationBridge *decorationBridge() { return &theBridge; }
};
static Workspace *workspace() { return Workspace::self(); }

class XdgToplevelWindow;
struct WaylandServer
{
    XdgToplevelWindow *findWindow(SurfaceInterface *surface) const;
    SurfaceInterface *findForeignTransientForSurface(SurfaceInterface *) const { return nullptr; }
};
static WaylandServer *waylandServer()
{
    static WaylandServer it;
    return &it;
}

struct XdgSurfaceConfigure
{
    RectF bounds;
    Gravity gravity;
    qreal serial;
    double scale;
};
struct XdgToplevelConfigure final : XdgSurfaceConfigure
{
    std::shared_ptr<KDecoration3::Decoration> decoration;
    std::shared_ptr<KDecoration3::DecorationState> decorationState;
    XdgToplevelInterface::States states;
    Tile *tile = nullptr;
};
struct Timer
{
    bool isActive() const { return facts.waiting; }
};

using Window = XdgToplevelWindow;
class XdgToplevelWindow
{
public:
    // What is asked for in the code that takes part.
    int number = 0;
    SurfaceInterface own;
    XdgToplevelInterface shell, *m_shellSurface = &shell;
    PlasmaShellSurfaceInterface plasma, *m_plasmaShellSurface = nullptr;
    XdgToplevelDecorationV1Interface frame, *m_xdgDecoration = nullptr;
    ServerSideDecorationInterface oldFrame, *m_serverDecoration = nullptr;
    Tile theTile, *m_requestedTile = &theTile;
    Rules theRules;
    XdgToplevelInterface::States m_nextStates, m_acknowledgedStates, m_initialStates;
    XdgToplevelInterface::Capabilities m_capabilities;
    KWin::DecorationPolicy m_decorationPolicy = KWin::DecorationPolicy::ClientPreference;
    WindowType m_windowType = WindowType::Normal;
    Gravity m_spontaneousGravity, m_configureGravity;
    RectF m_windowGeometry, m_frameGeometry;
    XdgToplevelConfigure event;
    QList<XdgSurfaceConfigure *> m_configureEvents;
    Timer theTimer, *m_configureTimer = &theTimer;
    std::shared_ptr<KDecoration3::Decoration> m_nextDecoration, m_decoration;
    std::shared_ptr<KDecoration3::DecorationState> m_nextDecorationState;
    double m_nextTargetScale = 1;
    bool m_isInitialized = false, m_isTransient = false /* only the original has this */, m_isUnrestricted = false, m_isMinimized = false;
    XdgToplevelWindow *m_transientFor = nullptr;
    QList<XdgToplevelWindow *> m_transients;

    const Rules *rules() const { return &theRules; }
    SurfaceInterface *surface() { return &own; }
    XdgToplevelInterface *shellSurface() { return m_shellSurface; }
    WindowType windowType() const { return m_windowType; }
    bool isSplash() const { return m_windowType == WindowType::Splash; }
    bool isToolbar() const { return m_windowType == WindowType::Toolbar; }
    bool isAppletPopup() const { return m_windowType == WindowType::AppletPopup; }
    bool isSpecialWindow() const
    {
        return QList{WindowType::Desktop, WindowType::Dock, WindowType::Splash, WindowType::Toolbar, WindowType::Notification, WindowType::OnScreenDisplay, WindowType::CriticalNotification, WindowType::AppletPopup, WindowType::Tooltip}.contains(m_windowType);
    }
    bool isTransient() const;
    bool isDeleted() const { return facts.closed; }
    bool readyForPainting() const { return facts.ready; }
    bool isActive() const { return facts.active; }
    bool isSuspended() const { return facts.suspended; }
    bool isFullScreen() const { return facts.fullscreen; }
    bool isRequestedFullScreen() const { return facts.requestedFullscreen; }
    bool isInteractiveMove() const { return facts.moving; }
    bool isInteractiveMoveResize() const { return facts.moving; }
    bool isMinimized() const { return m_isMinimized; }
    MaximizeMode requestedMaximizeMode() const { return MaximizeMode(facts.requestedMaximize); }
    Tile *requestedTile() const { return facts.tiled ? m_requestedTile : nullptr; }
    QSizeF minSize() const { return facts.least; }
    QSizeF maxSize() const { return facts.most; }
    QPointF pos() const { return m_frameGeometry.topLeft(); }
    RectF moveResizeGeometry() const { return facts.wanted; }
    LogicalOutput *moveResizeOutput() const { return &someOutputs[facts.elsewhere]; }
    LogicalOutput *output() const { return someOutputs; }
    double nextTargetScale() const { return m_nextTargetScale; }
    double targetScale() const { return m_nextTargetScale; }
    int preferredBufferTransform() const { return 0; }
    int preferredColorDescription() const { return 0; }
    QSizeF clientSizeToFrameSize(QSizeF size) const { return size.grownBy(facts.borders); }
    KDecoration3::Decoration *decoration() const { return m_decoration.get(); }
    XdgSurfaceConfigure *lastAcknowledgedConfigure() { return facts.answers ? &event : nullptr; }
    bool keepAbove() const { return facts.now & 1; }
    bool keepBelow() const { return facts.now & 2; }
    bool skipSwitcher() const { return facts.now & 4; }
    bool skipPager() const { return facts.now & 8; }
    bool skipTaskbar() const { return facts.now & 16; }
    bool excludeFromCapture() const { return facts.now & 32; }
    QStringList activities() const { return {QStringLiteral("here")}; }
    QKeySequence shortcut() const { return QKeySequence(Qt::Key_F5); }
    KWin::DecorationPolicy decorationPolicy() const { return m_decorationPolicy; }
    QList<VirtualDesktop *> desktops() const { return facts.everywhere ? QList<VirtualDesktop *>() : QList<VirtualDesktop *>{&someDesktops[3]}; }
    QString desktopFileName() const { return {}; }
    double opacity() const { return 1; }
    XdgToplevelWindow *transientFor() const { return m_transientFor; }

    // What it does about it.
    void setupWindowRules() { did("rules"); }
    void place(QPointF position) { did("place", position); }
    void resize(QSizeF size) { did("resize", size); }
    void setOpacity(double) { }
    void maximize(MaximizeMode mode) { did("maximize", int(mode)); }
    void setFullScreen(bool set) { did("fullscreen", set); }
    void setOnActivities(const QStringList &) { }
    void setDesktops(const QList<VirtualDesktop *> &) { }
    void setDesktopFileName(const QByteArray &) { }
    void setMinimized(bool set)
    {
        did("minimize", set);
        m_isMinimized = set;
    }
    void setSkipTaskbar(bool) { }
    void setSkipPager(bool) { }
    void setSkipSwitcher(bool) { }
    void setKeepAbove(bool) { }
    void setKeepBelow(bool) { }
    void setShortcut(const QString &) { }
    void setDecorationPolicy(KWin::DecorationPolicy policy) { did("set policy", int(policy)); }
    void setExcludeFromCapture(bool) { }
    void setOnAllDesktops(bool set) { did("everywhere", set); }
    void setOnAllActivities(bool set) { did("all activities", set); }
    void updateWindowRules(int) { did("use rules"); }
    void updateColorScheme() { }
    void updateIcon() { }
    void setupWindowManagementInterface() { did("announce"); }
    void updateMaximizeMode(MaximizeMode mode) { did("is maximized", int(mode)); }
    void updateFullScreenMode(bool set) { did("is fullscreen", set); }
    void commitTile(Tile *) { did("tile"); }
    void updateShadow() { did("shadow"); }
    void setDecoration(const std::shared_ptr<KDecoration3::Decoration> &decoration)
    {
        did("new frame");
        m_decoration = decoration;
    }
    void scheduleConfigure() { did("schedule"); }
    void setMoveResizeGeometry(const RectF &geometry) { did("wanted", geometry); }
    void updateGeometry(const RectF &geometry)
    {
        did("geometry", geometry);
        m_frameGeometry = geometry;
    }
    RectF nextInteractiveMoveGeometry(const RectF &geometry)
    {
        did("follow", geometry);
        return geometry.translated(3, 4);
    }
    std::optional<QPointF> confineInteractiveMove(const RectF &geometry)
    {
        did("confine", geometry);
        return facts.confined ? std::optional(QPointF(9, 9)) : std::nullopt;
    }
    void processDecorationState(std::shared_ptr<KDecoration3::DecorationState>) { }
    void addTransient(XdgToplevelWindow *window)
    {
        did("add child", number, window->number);
        m_transients.append(window);
    }
    void removeTransient(XdgToplevelWindow *window)
    {
        did("remove child", number, window->number);
        m_transients.removeAll(window);
        if (window->m_transientFor == this) {
            window->m_transientFor = nullptr;
        }
    }
    void setTransientFor(XdgToplevelWindow *window)
    {
        did("parent", window ? window->number : -1);
        m_transientFor = window;
    }

    // What takes part.
    bool isMovable() const;
    bool isMovableAcrossScreens() const;
    bool isResizable() const;
    bool isFullScreenable() const;
    bool isMaximizable() const;
    bool isMinimizable() const;
    bool isPlaceable() const;
    bool acceptsFocus() const;
    XdgSurfaceConfigure *sendRoleConfigure();
    void handleRoleCommit();
    void doSetActive();
    void doSetFullScreen();
    void doSetMaximized();
    void doSetQuickTileMode();
    void doSetSuspended();
    void handleStatesAcknowledged(const XdgToplevelInterface::States &states);
    void handleTransientForChanged();
    void initialize();
    void updateCapabilities();
    void updateRole(PlasmaShellSurfaceInterface *shellSurface);
    Gravity preferredConfigureGravity() const;
    Gravity preferredSpontaneousGravity() const;
    DecorationMode preferredDecorationMode() const;
    void configureDecoration();
    void configureXdgDecoration(DecorationMode decorationMode);
    void configureServerDecoration(DecorationMode decorationMode);
    void clearDecoration();
    using Saved = std::optional<XdgToplevelSessionData>;
    std::optional<QPointF> initialPosition(const Saved &session) const;
    QSizeF initialSize(const Saved &session) const;
    bool initialKeepAbove(const Saved &session) const;
    bool initialKeepBelow(const Saved &session) const;
    bool initialSkipSwitcher(const Saved &session) const;
    bool initialSkipPager(const Saved &session) const;
    bool initialSkipTaskbar(const Saved &session) const;
    bool initialMinimizeMode(const Saved &session) const;
    KWin::DecorationPolicy initialDecorationPolicy(const Saved &session) const;
    MaximizeMode initialMaximizeMode(const Saved &session) const;
    MaximizeMode initialMaximizeMode(const XdgToplevelSessionData &session) const;
    bool initialFullScreenMode(const Saved &session) const;
    QVector<VirtualDesktop *> initialDesktops(const Saved &session) const;
    QVector<VirtualDesktop *> initialDesktops(const XdgToplevelSessionData &session) const;
    QString initialShortcut(const Saved &session) const;
    QStringList initialActivities(const Saved &session) const;
    bool initialExcludeFromCapture(const Saved &session) const;
};
static std::vector<std::unique_ptr<XdgToplevelWindow>> all;
XdgToplevelWindow *WaylandServer::findWindow(SurfaceInterface *surface) const { return surface ? all[surface->number].get() : nullptr; }
