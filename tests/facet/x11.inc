// What the functions in x11.cpp use of KWin's windows, once for the original and once for ours, and what happens to them.
struct X11Window;
struct Group
{
    QList<X11Window *> list;
    uint32_t leader_wid, user_time = UINT32_MAX;
    int number, references = 0;
    explicit Group(uint32_t leader);
    const QList<X11Window *> &members() const { return list; }
    uint32_t userTime() const { return user_time; }
    void ref() { ++references; }
    void deref();
    void addMember(X11Window *window) { list.append(window); }
    void removeMember(X11Window *window);
    void updateUserTime(uint32_t time = 0);
    void startupIdChanged();
};

struct Window : Facts
{
    enum class SameApplicationCheck { RelaxedForActive = 1, AllowCrossProcesses = 2 };
    Q_DECLARE_FLAGS(SameApplicationChecks, SameApplicationCheck)
    Window *m_transientFor = nullptr;
    QList<Window *> m_transients;
    explicit Window(const Facts &facts) : Facts(facts) { }
    virtual ~Window() = default;

    virtual bool isTransient() const = 0;
    virtual bool groupTransient() const = 0;
    virtual WindowType windowType() const = 0;
    virtual QList<Window *> mainWindows() const = 0;
    virtual const Group *group() const = 0;
    virtual Group *group() = 0;
    QList<Window *> allMainWindows() const;
    Window *transientFor() { return m_transientFor; }
    const Window *transientFor() const { return m_transientFor; }
    void setTransientFor(Window *window) { m_transientFor = window; }
    const QList<Window *> &transients() const { return m_transients; }
    virtual void addTransient(Window *window)
    {
        note("dialog of", {double(id), double(window->id)});
        m_transients.append(window);
    }
    void removeTransient(Window *window)
    {
        note("no longer a dialog of", {double(id), double(window->id)});
        m_transients.removeAll(window);
        if (window->m_transientFor == this) {
            window->m_transientFor = nullptr;
        }
    }
    void removeTransientFromList(Window *window) { m_transients.removeAll(window); }
    template<typename T, typename U>
    static T *findInList(const QList<T *> &list, std::function<bool(const U *)> accepts)
    {
        const auto it = std::ranges::find_if(list, accepts);
        return it == list.end() ? nullptr : *it;
    }

    bool isSpecialWindow() const;
    bool isNormalWindow() const { return windowType() == WindowType::Normal; }
    bool isDesktop() const { return windowType() == WindowType::Desktop; }
    bool isDock() const { return windowType() == WindowType::Dock; }
    bool isToolbar() const { return windowType() == WindowType::Toolbar; }
    bool isMenu() const { return windowType() == WindowType::Menu; }
    bool isDialog() const { return windowType() == WindowType::Dialog; }
    bool isUtility() const { return windowType() == WindowType::Utility; }
    bool isSplash() const { return windowType() == WindowType::Splash; }
    bool isTooltip() const { return windowType() == WindowType::Tooltip; }
    bool isNotification() const { return windowType() == WindowType::Notification; }
    bool isOnScreenDisplay() const { return windowType() == WindowType::OnScreenDisplay; }
    bool isCriticalNotification() const { return windowType() == WindowType::CriticalNotification; }
    bool isAppletPopup() const { return windowType() == WindowType::AppletPopup; }

    // Everything that gets announced or passed on
    template<typename... T> int connect(T &&...) { return 0; }
    void transientChanged() { note("parent changed"); }
    void minimizeableChanged(bool on) { note("minimizable", {double(on)}); }
    void maximizeableChanged(bool on) { note("maximizable", {double(on)}); }
    void closeableChanged(bool on) { note("closeable", {double(on)}); }
    void updateLayer() { note("layer", {double(id)}); }
    void demandAttention(bool set = true) { note("attention", {double(id), double(set)}); }
    void setShortcut(const QString &text) { note("shortcut", {double(text.size())}); }
    void setColorScheme(int) { note("colors"); }
    void updateWindowRules(int about) { note("rules", {double(about)}); }
    void applyWindowRules() { note("rules applied"); }
    void setOpacity(double to) { note("opacity", {to}); }
    bool isModal() const { return properties.flags & NET::Modal; }
    void setModal(bool set) { note("modal", {double(set)}); }
    void setSkipPager(bool set) { note("pager", {double(set)}); }
    void setSkipSwitcher(bool set) { note("switcher", {double(set)}); }
    void setKeepAbove(bool set) { note("above", {double(set)}); }
    void setKeepBelow(bool set) { note("below", {double(set)}); }
    void setOriginalSkipTaskbar(bool set) { note("taskbar", {double(set)}); wantsNoTask = set; }
    bool originalSkipTaskbar() const { return wantsNoTask; }
    void setSkipTaskbar(bool set) { note("taskbar now", {double(set)}); noTask = set; }
    bool skipTaskbar() const { return noTask; }

    const WindowRules *rules() const { return &rule; }
    QString windowRole() const { return role; }
    QString resourceClass() const { return program; }
    QString wmClientMachine(bool) const { return machine; }
    int pid() const { return process; }
    uint32_t window() const { return id; }
    uint32_t wmClientLeader() const { return leader ? leader : id; }
    bool isDeleted() const { return false; }
    bool isActive() const;
    bool isShown() const { return !m_hidden && !m_hiddenByShowDesktop && !m_minimized; }
    bool isMinimized() const { return m_minimized; }
    bool isHidden() const { return m_hidden; }
    bool isHiddenByShowDesktop() const { return m_hiddenByShowDesktop; }
    void setMinimized(bool set) { note("minimized", {double(set)}); m_minimized = set; }
    bool wantsTabFocus() const { return m_wantsTab; }
    bool isCloseable() const { return m_motif.close(); }
    bool isManaged() const { return m_managed; }
    bool isUnmanaged() const { return m_unmanaged; }
    bool hasNETSupport() const { return modern; }
    QSizeF minSize() const { return least; }
    QSizeF maxSize() const { return most; }

    const QList<VirtualDesktop *> &desktops() const { return m_desktops; }
    int desktopId() const { return m_desktops.isEmpty() ? -1 : m_desktops.last()->id; }
    bool isOnAllDesktops() const { return m_desktops.isEmpty(); }
    bool isOnCurrentDesktop() const { return m_desktops.isEmpty() || std::ranges::contains(m_desktops, desk.desktop, &VirtualDesktop::id); }
    void setDesktops(const QList<VirtualDesktop *> &list) { note("desktops", {number(list)}); m_desktops = list; }
    QStringList activities() const { return m_override ? QStringList() : m_activityList; }
    bool isOnCurrentActivity() const { return activities().isEmpty() || activities().contains(QStringLiteral("a")); }
    void setOnActivities(const QStringList &list) { note("activities", {number(list)}); m_activityList = list; }
    void setOnActivity(const QString &activity, bool) { note("activity"); m_activityList << activity; }
    void setSessionActivityOverride(bool set) { note("everywhere", {double(id), double(set)}); m_override = set; }
    void readActivities(int) { note("activities read"); }

    bool isDecorated() const { return decorated; }
    const Window *decoration() const { return this; }
    double borderLeft() const { return decorated ? borders.left() : 0; }
    double borderTop() const { return decorated ? borders.top() : 0; }
    double borderRight() const { return decorated ? borders.right() : 0; }
    double borderBottom() const { return decorated ? borders.bottom() : 0; }
    RectF frameGeometry() const { return m_frameGeometry; }
    RectF moveResizeGeometry() const { return m_frameGeometry; }
    QPointF pos() const { return m_frameGeometry.topLeft(); }
    QSizeF size() const { return m_frameGeometry.size(); }
    QSizeF clientSize() const { return m_frameGeometry.size() - QSizeF(borderLeft() + borderRight(), borderTop() + borderBottom()); }
    double x() const { return m_frameGeometry.x(); }
    double y() const { return m_frameGeometry.y(); }
    double width() const { return m_frameGeometry.width(); }
    double height() const { return m_frameGeometry.height(); }
    void moveResize(const RectF &rect) { note("move and resize", rect); m_frameGeometry = rect; }
    void resize(const QSizeF &size) { note("resize", {size.width(), size.height()}); m_frameGeometry.setSize(size); }
    void place(const QPointF &at) { note("place", {at.x(), at.y()}); m_frameGeometry.moveTo(at); }
    QSizeF constrainClientSize(const QSizeF &size) const { return size.expandedTo(QSizeF(20, 20)); }
    RectF keepInArea(const RectF &rect, const RectF &area, bool partial = false) const { note("kept in", area); return rect.translated(partial, 1); }
    void checkOffscreenPosition(RectF *rect, const RectF &area) const { note("kept in sight of", area); rect->translate(0, 2); }
    RectF geometryRestore() const { return restore; }
    void setGeometryRestore(const RectF &rect) { note("size to go back to", rect); restore = rect; }
    RectF fullscreenGeometryRestore() const { return fullRestore; }
    void setFullscreenGeometryRestore(const RectF &rect) { note("size after full screen", rect); fullRestore = rect; }
    LogicalOutput *output() const { return m_moveResizeOutput; }
    LogicalOutput *moveResizeOutput() const { return m_moveResizeOutput; }
    int requestedMaximizeMode() const { return max_mode; }
    void maximize(MaximizeMode mode) { note("maximize", {double(mode)}); max_mode = mode; }
    void setMaximize(bool vertically, bool horizontally) { maximize(MaximizeMode(vertically | horizontally << 1)); }
    bool isFullScreen() const { return m_fullscreenMode != FullScreenNone; }
    bool isRequestedFullScreen() const { return isFullScreen(); }
    void setFullScreen(bool set)
    {
        note("full screen", {double(set)});
        m_fullscreenMode = set ? FullScreenNormal : FullScreenNone;
        max_mode = set ? max_mode : MaximizeMode(max_mode ^ MaximizeVertical); // so that the order counts
    }

    bool isInteractiveMove() const { return moved && !resized; }
    bool isInteractiveResize() const { return resized; }
    bool isInteractiveMoveResize() const { return moved || resized; }
    Gravity interactiveMoveResizeGravity() const { return Gravity(pulled); }
    void setInteractiveMoveResizeGravity(Gravity gravity) { note("pulled", {double(Gravity::Kind(gravity))}); pulled = gravity; }
    void setInteractiveMoveResizePointerButtonDown(bool set) { note("button", {double(set)}); }
    void setInteractiveMoveResizeAnchor(const QPointF &at) { note("anchor", {at.x(), at.y()}); }
    void setInteractiveMoveResizeModifiers(Qt::KeyboardModifiers keys) { note("keys", {double(keys.toInt())}); }
    void setInteractiveMoveOffset(const QPointF &at) { note("offset", {at.x(), at.y()}); }
    void setUnrestrictedInteractiveMoveResize(bool set) { note("without limits", {double(set)}); }
    bool startInteractiveMoveResize() { note("start"); return resized = starts; }
    void finishInteractiveMoveResize(bool cancel) { note("finish", {double(cancel)}); moved = resized = false; }
    void updateInteractiveMoveResizeCursor() { note("pointer"); }
    void performMousePressCommand(int command, const QPointF &at) { note("command", {double(command), at.x(), at.y()}); }
};

struct X11Window : Window
{
#include "x11-sync.inc"
    SyncRequest m_syncRequest;
    Info *info;
    Group *in_group = nullptr;
    NET::Actions allowed_actions;
    Client m_client;
    NativeGeometry windowGeometry;
    uint32_t m_transientForId = 0, m_originalTransientForId = 0;
    enum MappingState { Withdrawn, Mapped, Unmapped, Kept } mapping_state = MappingState(id % 4);
    int sm_stacking_order = -1, activitiesCookie = 0, colorSchemeCookie = 0, applicationMenuServiceNameCookie = 0, applicationMenuObjectPathCookie = 0;
    static inline bool check_active_modal = false;

    explicit X11Window(const Facts &facts) : Window(facts), info(&properties), m_client{facts.id, facts.native}, windowGeometry{facts.native}
    {
        m_syncRequest.value = facts.counter;
        m_syncRequest.enabled = facts.counts;
    }
    ~X11Window() { delete m_syncRequest.timeout; }
    bool isTransient() const override { return m_transientForId != 0; }
    bool groupTransient() const override { return m_transientForId == kwinApp()->x11RootWindow(); }
    const Group *group() const override { return in_group; }
    Group *group() override { return in_group; }

    bool allowWindowActivation(uint32_t time) { note("may it have the keyboard", {double(id), double(time)}); return allowed; }
    bool allowWindowActivationOnMap(uint32_t time) { note("may it have the keyboard at once", {double(time)}); return allowed; }
    uint32_t readUserCreationTime() const { note("creation"); return 999; }
    int readPreferredColorScheme(int) { return 0; }
    void readApplicationMenuServiceName(int) { note("menu"); }
    void readApplicationMenuObjectPath(int) { note("menu path"); }
    void updateDecoration(bool)
    {
        const auto mode = preferredDecorationMode();
        note("frame", {double(mode)});
        decorated = mode == DecorationMode::Server || mode == DecorationMode::Shadow;
    }
    void blockGeometryUpdates(bool block) { note("blocked", {double(block)}); }
    // The original has the first three, and ours the last one.
    void internalShow();
    void internalHide();
    void internalKeep();
    void setMappingState(MappingState state);
    void map() { note("map"); }
    void unmap() { note("unmap"); }
    bool wantsFrameCallbackHeartbeat() const { return id % 3; }
    void setFrameCallbackHeartbeat(bool set) { note("heartbeat", {double(id), double(set), double(mapping_state)}); }
    void checkActiveModal() { note("modal checked"); }
    void setAllowCommits(bool set) { note("may draw", {double(set)}); }
    void sendSyntheticConfigureNotify() { note("told where it is"); }
    void sendClientMessage(uint32_t to, int atom, int protocol, uint32_t time, uint32_t one, uint32_t two) { note("message", {double(to), double(atom), double(protocol), double(time), double(one), double(two)}); }
    void configureRequest(int mask, double x, double y, double w, double h, int gravity, bool tool) { note("asks for a place", {double(mask), x, y, w, h, double(gravity), double(tool)}); }

    WindowType windowType() const override;
    bool isMovable() const;
    bool isMovableAcrossScreens() const;
    bool isResizable() const;
    bool isMaximizable() const;
    bool isFullScreenable() const;
    bool isMinimizable() const;
    void detectNoBorder();
    DecorationMode preferredDecorationMode() const;
    void updateAllowedActions(bool force = false);
    void updateVisibility();
    QPointF framePosToClientPos(const QPointF &point) const;
    QPointF clientPosToFramePos(const QPointF &point) const;
    QSizeF frameSizeToClientSize(const QSizeF &size) const;
    QSizeF clientSizeToFrameSize(const QSizeF &size) const;
    void configure(const Rect &nativeGeometry);
    void NETMoveResizeWindow(int flags, qreal x, qreal y, qreal width, qreal height);
    void NETMoveResize(qreal x_root, qreal y_root, NET::Direction direction, xcb_button_t button);
    void configureRequestEvent(xcb_configure_request_event_t *e);
    void focusInEvent(xcb_generic_event_t *event);
    void restackWindow(xcb_window_t above, int detail, NET::RequestSource source, xcb_timestamp_t timestamp);
    void sendSyncRequest();
    void ackSync();
    void ackSyncTimeout();
    void finishSync();
    bool isWaitingForInteractiveResizeSync() const;

    void readTransientProperty(Xcb::TransientFor &transientFor);
    void setTransient(xcb_window_t id);
    void removeFromMainClients();
    void cleanGrouping();
    void checkGroupTransients();
    xcb_window_t verifyTransientFor(xcb_window_t id, bool set);
    void addTransient(Window *window) override;
    void checkTransient(xcb_window_t id);
    bool hasTransient(const Window *window, bool indirect) const;
    bool hasTransientInternal(const X11Window *window, bool indirect, QList<const X11Window *> &set) const;
    QList<Window *> mainWindows() const override;
    void checkGroup(Group *group = nullptr, bool force = false);
    void changeClientLeaderGroup(Group *group);
    static bool belongToSameApplication(const X11Window *c1, const X11Window *c2, SameApplicationChecks checks = SameApplicationChecks());
    static bool sameAppWindowRoleMatch(const X11Window *c1, const X11Window *c2, bool active_hack);

    void updateUserTime(xcb_timestamp_t time = 0);
    xcb_timestamp_t userTime() const;
    xcb_timestamp_t readUserTimeMapTimestamp(const KStartupInfoId *asn_id, const KStartupInfoData *asn_data, bool session) const;
    void arrive(bool isMapped);
};

struct Workspace : Rooms
{
    enum class DpmsState { Off, On };
    QList<Window *> m_windows;
    std::vector<Group *> groups;
    Window *active = nullptr;
    int counted = 0;
    static Workspace *self();

    X11Window *findClient(uint32_t id) const
    {
        const auto it = std::ranges::find(m_windows, id, &Window::id);
        return it == m_windows.end() ? nullptr : static_cast<X11Window *>(*it);
    }
    template<std::predicate<const X11Window *> F>
    X11Window *findClient(F accepts) const
    {
        const auto it = std::ranges::find_if(m_windows, [&](const Window *window) { return accepts(static_cast<const X11Window *>(window)); });
        return it == m_windows.end() ? nullptr : static_cast<X11Window *>(*it);
    }
    Group *findGroup(uint32_t leader) const
    {
        const auto it = std::ranges::find(groups, leader, &Group::leader_wid);
        return it == groups.end() ? nullptr : *it;
    }
    Group *findClientLeaderGroup(const X11Window *window) const;
    Window *activeWindow() const { return active; }
    void focusToNull() { note("nobody has the keyboard"); }
    void forceRestacking() { note("in front of whom"); }
    const QList<Window *> &stackingOrder() const { return m_windows; }
    DpmsState dpmsState() const { return desk.awake ? DpmsState::On : DpmsState::Off; }
    Workspace *sessionManager() { return this; }
    SessionState state() const { return desk.saving ? SessionState::Saving : SessionState::Normal; }
    std::optional<SessionInfo> takeSessionInfo(X11Window *) const { return desk.session; }
    bool checkStartupNotification(uint32_t, KStartupInfoId &id, KStartupInfoData &data) const
    {
        id.time = desk.started;
        data.screen = desk.startedOn;
        return desk.started || desk.startedOn >= 0;
    }
    bool wasUserInteraction() const { return desk.used; }
    Placement *placement() { return &thePlacement; }
    Activities *activities() { return &theActivities; }
    Workspace *rulebook() { return this; }
    void discardUsed(const Window *, bool withdrawn) { note("rules used", {double(withdrawn)}); }
    void updateOnAllDesktopsOfTransients(const Window *) { note("dialogs on all desktops"); }
    void restoreSessionStackingOrder(const Window *) { note("back into the old order"); }
    void restackWindowUnderActive(const Window *) { note("below the active one"); }
    void requestFocus(const Window *) { note("keyboard"); }
    void setActiveWindow(const Window *window) { note("active", {double(window->id)}); }
    void activateWindow(const Window *window, bool force = false) { note("activate", {double(window->id), double(force)}); }
    bool restoreFocus() { note("keyboard back"); return desk.used; }
    UInt32Serial x11FocusSerial() const { return desk.serial; }
    void setX11FocusSerial(UInt32Serial serial) { note("serial", {double(serial.value)}); }
    void raiseOrLowerWindow(const Window *) { note("raise or lower"); }
    void raiseWindowRequest(const Window *, int source, uint32_t time) { note("raise", {double(source), double(time)}); }
    void lowerWindowRequest(const Window *, int source, uint32_t time) { note("lower", {double(source), double(time)}); }
    void stackAbove(const Window *, const Window *other) { note("put above", {double(other->id)}); }
    void stackBelow(const Window *, const Window *other) { note("put below", {double(other->id)}); }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }
Workspace *Workspace::self() { return &theWorkspace; }
bool Window::isActive() const { return theWorkspace.active == this; }

Group::Group(uint32_t leader) : leader_wid(leader), number(++theWorkspace.counted) { theWorkspace.groups.push_back(this); }
void Group::deref()
{
    if (--references == 0 && list.isEmpty()) {
        std::erase(theWorkspace.groups, this);
        delete this;
    }
}
void Group::removeMember(X11Window *window)
{
    ++references;
    list.removeAll(window);
    deref();
}

struct WinInfo : NET
{
    X11Window *m_client;
    void changeState(NET::States state, NET::States mask);
};
struct RootInfo : NET
{
    void changeActiveWindow(xcb_window_t w, NET::RequestSource src, xcb_timestamp_t timestamp, xcb_window_t active_window);
    void restackWindow(xcb_window_t w, RequestSource src, xcb_window_t above, int detail, xcb_timestamp_t timestamp);
};
static void unmanagedRequest(xcb_generic_event_t *e);

static std::deque<X11Window> theWindows;

// How the windows hang together
static void look()
{
    for (const Window *each : std::as_const(theWorkspace.m_windows)) {
        const auto window = static_cast<const X11Window *>(each);
        note("window", {double(window->id), double(window->m_transientForId), double(window->m_transientFor ? window->m_transientFor->id : 0), double(window->in_group->number), double(window->m_userTime)});
        for (const Window *dialog : window->m_transients) {
            note("its dialog", {double(dialog->id)});
        }
    }
    for (const Group *group : theWorkspace.groups) {
        note("group", {double(group->number), double(group->leader_wid), double(group->user_time)});
        for (const X11Window *window : group->list) {
            note("member", {double(window->id)});
        }
    }
}

static void leave()
{
    for (Group *group : theWorkspace.groups) {
        delete group;
    }
    theWorkspace = {};
    theWindows.clear();
}

static X11Window *meet(const Facts &facts)
{
    X11Window *window = &theWindows.emplace_back(facts);
    window->checkGroup();
    Xcb::TransientFor parent{facts.hinted, facts.hint};
    window->readTransientProperty(parent);
    theWorkspace.m_windows << window;
    const auto windows = theWorkspace.m_windows;
    for (Window *other : windows) {
        static_cast<X11Window *>(other)->checkTransient(facts.id);
    }
    return window;
}

static void capabilities(X11Window *window)
{
    note("may", {double(window->isMovable()), double(window->isMovableAcrossScreens()), double(window->isResizable()), double(window->isMaximizable()), double(window->isFullScreenable()), double(window->isMinimizable()),
                 double(window->windowType())});
    window->detectNoBorder();
    note("frame", {double(window->m_wantsNoDecoration), double(window->preferredDecorationMode())});
}

// Whether windows are dialogs of each other in a circle, in which KWin goes round until it crashes
static bool circle()
{
    std::vector<std::pair<const Window *, QList<Window *>>> left;
    for (const Window *window : std::as_const(theWorkspace.m_windows)) {
        left.emplace_back(window, window->mainWindows());
    }
    // Without a circle there is always one that has no dialogs left.
    for (size_t before = 0; before != left.size();) {
        before = left.size();
        for (size_t i = left.size(); i-- > 0;) {
            const Window *window = left[i].first;
            if (std::ranges::none_of(left, [window](const auto &other) { return window->m_transients.contains(other.first) || other.second.contains(window); })) {
                left.erase(left.begin() + i);
            }
        }
    }
    return !left.empty();
}

static void happen(const Step &step)
{
    if (theWorkspace.m_windows.isEmpty()) {
        return;
    }
    const auto pick = [](int number) { return static_cast<X11Window *>(theWorkspace.m_windows[number % theWorkspace.m_windows.size()]); };
    X11Window *window = pick(step.who), *other = pick(step.other);
    RootInfo root;
    switch (step.what) {
    case 0: { // another parent
        Xcb::TransientFor parent{step.yes, step.hint};
        window->readTransientProperty(parent);
        break;
    }
    case 1: // another group
        window->properties.leader = step.hint;
        window->checkGroup();
        break;
    case 2: // closed
        if (theWorkspace.active == window) {
            theWorkspace.active = nullptr;
        }
        window->cleanGrouping();
        theWorkspace.m_windows.removeAll(window);
        break;
    case 3: // a new one, still without KWin's windows knowing it
        window->arrive(step.yes);
        break;
    case 4:
        for (int checks = 0; checks < 4; ++checks) {
            note("same program", {double(X11Window::belongToSameApplication(window, other, X11Window::SameApplicationChecks::fromInt(checks)))});
        }
        note("dialog", {double(window->hasTransient(other, false)), double(window->hasTransient(other, true))});
        break;
    case 5:
        WinInfo{{}, window}.changeState(NET::States::fromInt(step.number), NET::States::fromInt(step.mask));
        break;
    case 6: {
        auto event = step.request;
        window->configureRequestEvent(&event);
        break;
    }
    case 7:
        root.restackWindow(window->id, NET::RequestSource(step.number % 4), step.yes ? other->id : 0, step.mask % 7, step.time);
        break;
    case 8: {
        xcb_generic_event_t event{};
        auto focus = reinterpret_cast<xcb_focus_in_event_t *>(&event);
        focus->detail = step.number % 8;
        focus->mode = step.mask % 5;
        event.full_sequence = step.yes ? desk.serial - 1 + step.mask % 3 : step.time;
        window->focusInEvent(&event);
        break;
    }
    case 9:
        root.changeActiveWindow(window->id, NET::RequestSource(step.number % 4), step.time, step.yes ? other->id : 0);
        break;
    case 10:
        window->NETMoveResize(step.place.x(), step.place.y(), NET::Direction(step.number % 14), step.mask % 7);
        break;
    case 11:
        window->updateUserTime(step.time);
        window->group()->startupIdChanged();
        window->group()->updateUserTime(step.time / 2);
        note("used", {double(window->userTime())});
        break;
    case 12:
        window->updateAllowedActions(step.yes);
        window->updateVisibility();
        capabilities(window);
        break;
    case 13:
        for (int i = 0; i < 8; ++i) {
            window->resized = step.number >> i & 1;
            switch (step.mask >> 2 * i & 3) {
            case 0: window->sendSyncRequest(); break;
            case 1: window->ackSync(); break;
            case 2: window->ackSyncTimeout(); break;
            case 3: window->finishSync(); break;
            }
            const auto &sync = window->m_syncRequest;
            note("counter", {double(sync.value.hi), double(sync.value.lo), double(sync.enabled), double(sync.pending), double(sync.acked), double(sync.interactiveResize), double(window->isWaitingForInteractiveResizeSync())});
        }
        break;
    case 14: {
        auto event = step.request;
        unmanagedRequest(reinterpret_cast<xcb_generic_event_t *>(&event));
        break;
    }
    case 15:
        window->configure(step.rect);
        break;
    case 16: {
        const QPointF inside = window->framePosToClientPos(step.place), outside = window->clientPosToFramePos(step.place);
        const QSizeF size(step.place.x(), step.place.y()), smaller = window->frameSizeToClientSize(size), larger = window->clientSizeToFrameSize(size);
        note("inside and outside", {inside.x(), inside.y(), outside.x(), outside.y(), smaller.width(), smaller.height(), larger.width(), larger.height()});
        break;
    }
    case 17:
        window->NETMoveResizeWindow(step.number, step.place.x(), step.place.y(), 300, 200);
        break;
    case 18: {
        const KStartupInfoId id{step.time};
        const KStartupInfoData data{};
        note("first time", {double(window->readUserTimeMapTimestamp(step.yes ? &id : nullptr, step.yes ? &data : nullptr, step.number & 1))});
        break;
    }
    }
}

// Windows that hang together in ways that no program can bring about, to look for loops
static void tangle(const Knot &knot)
{
    for (size_t i = 0; i < knot.windows.size(); ++i) {
        theWorkspace.m_windows << &theWindows.emplace_back(knot.windows[i]);
    }
    while (theWorkspace.groups.size() < 3) {
        new Group(0);
    }
    for (size_t i = 0; i < knot.windows.size(); ++i) {
        X11Window &window = theWindows[i];
        window.in_group = theWorkspace.groups[knot.groups[i]];
        window.in_group->list << &window;
        window.m_transientForId = knot.parents[i] < 0 ? -1 - knot.parents[i] : 100 + knot.parents[i];
        window.m_transientFor = knot.parents[i] < 0 ? nullptr : &theWindows[knot.parents[i]];
        for (const int dialog : knot.dialogs[i]) {
            window.m_transients << &theWindows[dialog];
        }
    }
}

static void untangle()
{
    const Group *group = theWorkspace.groups.front();
    if (!group->list.isEmpty()) {
        group->list.first()->checkGroupTransients();
    }
}

static void ask()
{
    for (const X11Window &window : theWindows) {
        for (const X11Window &other : theWindows) {
            note("dialog", {double(window.id), double(other.id), double(window.hasTransient(&other, false)), double(window.hasTransient(&other, true))});
        }
    }
}
