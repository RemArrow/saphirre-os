// What the functions in sizes.cpp use of KWin's windows, once for the original and once for ours.
struct Window;
struct Tile
{
    QuickTileMode mode;
    RectF place;
    int number = 0;
    bool custom = false, active = true;
    Tile *beside[9] = {}; // by edge
    QuickTileMode quickTileMode() const { return mode; }
    RectF windowGeometry() const { return place; }
    bool isActive() const { return active; }
    void manage(Window *window);
    void unmanage(Window *window);
};
struct CustomTile : Tile
{
    CustomTile *nextNonLayoutTileAt(Qt::Edge edge) const
    {
        note("asked for a tile", {double(edge)});
        return static_cast<CustomTile *>(beside[edge]);
    }
};
template<typename To, typename From>
static To qobject_cast(From *tile) { return tile->custom ? static_cast<To>(tile) : nullptr; }
struct TileManager
{
    std::array<CustomTile, 11> tiles;
    TileManager(const RectF &area)
    {
        static const int modes[]{1, 2, 4, 8, 5, 6, 9, 10};
        for (int i = 0; i < 11; ++i) {
            CustomTile &tile = tiles[i];
            tile.number = i;
            tile.custom = i >= 8;
            tile.mode = QuickTileMode::fromInt(tile.custom ? 16 : modes[i]);
            const double w = area.width() / 3, h = area.height() / 2;
            tile.place = tile.custom ? RectF(area.left() + (i - 8) * w, area.top(), w, area.height())
                                     : RectF(area.left() + (modes[i] & 2 ? 1.5 * w : 0), area.top() + (modes[i] & 8 ? h : 0), modes[i] & 3 ? 1.5 * w : 3 * w, modes[i] & 12 ? h : 2 * h);
            if (i > 8) {
                tile.beside[Qt::LeftEdge] = &tiles[i - 1];
                tiles[i - 1].beside[Qt::RightEdge] = &tile;
            }
        }
        tiles[9].beside[Qt::TopEdge] = &tiles[10];
        tiles[9].beside[Qt::BottomEdge] = &tiles[8];
    }
    Tile *quickTile(QuickTileMode mode)
    {
        const auto tile = std::ranges::find(tiles, mode, &Tile::mode);
        return tile == tiles.end() || tile->custom ? nullptr : &*tile;
    }
    Tile *pick(const QPointF &at)
    {
        const auto tile = std::ranges::find_if(tiles.begin() + 8, tiles.end(), [&](const Tile &tile) { return tile.place.contains(at); });
        return tile == tiles.end() ? nullptr : &*tile;
    }
    void forgetWindow(Window *window, void *);
};
struct Placement
{
    template<typename AnyWindow>
    std::optional<PlacementCommand> placeSmart(const AnyWindow *window, const RectF &area)
    {
        note("searched", window->size(), area);
        const double left = std::fmod(window->width(), 7);
        return left < 1 ? std::nullopt : std::optional<PlacementCommand>(QPointF(area.left() + 10 * left, area.top() + std::fmod(window->height(), 100)));
    }
};
struct Workspace : World
{
    std::deque<TileManager> managers; // the tiles point to each other, so they must not move
    QList<Window *> others;
    TileManager *tileManager(const LogicalOutput *output) { return &managers[output->number]; }
    TileManager *rootTile(const LogicalOutput *output) { return tileManager(output); }
    void updateFocusMousePosition(const QPointF &) { note("pointer"); }
    void setActiveOutput(const LogicalOutput *output) { note("active", {double(output->number)}); }
    void raiseWindow(const Window *) { note("raised"); }
    const QList<Window *> &windows() const { return others; }
    QList<Window *> ensureStackingOrder(const QList<Window *> &list) const { return list; }
    Placement *placement()
    {
        static Placement all;
        return &all;
    }
};
static Workspace theWorkspace;
static Workspace *workspace() { return &theWorkspace; }

struct Window : Facts
{
    Tile *m_requestedTile = nullptr, *m_tile = nullptr;
    virtual ~Window() = default;

    // Everything that gets announced or passed on
    template<typename... T> int connect(T &&...) { return 0; }
    static void disconnect(int) { }
    void outputChanged(LogicalOutput *) { }
    void maximizedAboutToChange(MaximizeMode mode) { note("about to maximize", {double(mode)}); }
    void maximizedChanged() { note("maximized"); }
    void fullScreenChanged() { note("full screen"); }
    void requestedTileChanged() { note("tile changed"); }
    void doSetQuickTileMode() { note("tiled", {double(m_requestedTile ? m_requestedTile->number : -1)}); }
    void doSetFullScreen() { note("set full screen"); }
    void doSetMaximized() { note("set maximized"); }
    void configureDecoration() { note("frame configured"); }
    void updateLayer() { note("layer"); }
    void updateDecoration(bool, bool) { note("frame updated"); }
    void updateAllowedActions(bool force = false) { note("actions", {double(force)}); }
    void updateWindowRules(Rules::Types types) { note("rules", {double(types.toInt())}); }
    void blockGeometryUpdates(bool block) { note("blocked", {double(block)}); }
    void finishInteractiveOutputChange(LogicalOutput *) { note("output changed"); }
    void markAsPlaced() { note("placed"); }
    void setNoBorder(bool set)
    {
        note("no border", {double(set)});
        decorated = !set && decorated;
        m_nextDecoration = decorated ? &theDecoration : nullptr;
    }

    const WindowRules *rules() const { return &m_rules; }
    bool isDecorated() const { return decorated; }
    const Decoration *decoration() const
    {
        theDecoration.borders = borders;
        return &theDecoration;
    }
    double borderLeft() const { return decorated ? borders.left() : 0; }
    double borderTop() const { return decorated ? borders.top() : 0; }
    double borderRight() const { return decorated ? borders.right() : 0; }
    double borderBottom() const { return decorated ? borders.bottom() : 0; }
    QMargins frameMargins() const { return QMargins(borderLeft(), borderTop(), borderRight(), borderBottom()); }
    QMarginsF nextBorders() const { return QMarginsF(borderLeft(), borderTop(), borderRight(), borderBottom()); }
    virtual QSizeF nextFrameSizeToClientSize(const QSizeF &size) const { return size.shrunkBy(nextBorders()); }
    virtual QSizeF nextClientSizeToFrameSize(const QSizeF &size) const { return size.grownBy(nextBorders()); }

    RectF frameGeometry() const { return m_frameGeometry; }
    RectF clientGeometry() const { return m_clientGeometry; }
    QSizeF clientSize() const { return m_clientGeometry.size(); }
    QPointF pos() const { return m_frameGeometry.topLeft(); }
    QSizeF size() const { return m_frameGeometry.size(); }
    double x() const { return m_frameGeometry.x(); }
    double y() const { return m_frameGeometry.y(); }
    double width() const { return m_frameGeometry.width(); }
    double height() const { return m_frameGeometry.height(); }
    RectF moveResizeGeometry() const { return m_moveResizeGeometry; }
    LogicalOutput *moveResizeOutput() const { return m_moveResizeOutput; }
    LogicalOutput *output() const { return m_output; }
    virtual void moved(const RectF &) { }
    void moveResize(const RectF &rect)
    {
        note("move and resize", rect);
        m_moveResizeGeometry = rect;
        m_moveResizeOutput = workspace()->outputAt(rect.center());
        moved(rect);
    }
    void move(const QPointF &to) { moveResize(RectF(to, m_moveResizeGeometry.size())); }
    void resize(const QSizeF &size) { moveResize(RectF(m_moveResizeGeometry.topLeft(), size)); }
    void place(const PlacementCommand &to)
    {
        move(std::get<QPointF>(to));
        markAsPlaced();
    }
    RectF geometryRestore() const { return m_maximizeGeometryRestore; }
    void setGeometryRestore(const RectF &rect) { note("saved", m_maximizeGeometryRestore = rect); }
    RectF fullscreenGeometryRestore() const { return m_fullscreenGeometryRestore; }
    void setFullscreenGeometryRestore(const RectF &rect) { note("saved for full screen", m_fullscreenGeometryRestore = rect); }

    virtual MaximizeMode requestedMaximizeMode() const = 0;
    virtual bool isRequestedFullScreen() const = 0;
    virtual bool isFullScreen() const { return isRequestedFullScreen(); }
    virtual void maximize(MaximizeMode mode, const RectF &restore = RectF()) = 0;
    void setMaximize(bool vertically, bool horizontally) { maximize(MaximizeMode((vertically ? 1 : 0) | (horizontally ? 2 : 0))); }
    QuickTileMode requestedQuickTileMode() const { return m_requestedTile ? m_requestedTile->mode : QuickTileMode(); }
    Tile *requestedTile() const { return m_requestedTile; }
    void forgetTile(Tile *tile)
    {
        note("forgot", {double(tile->number)});
        m_requestedTile = nullptr;
    }
    void exitQuickTileMode()
    {
        note("left its tile");
        if (m_requestedTile) {
            forgetTile(m_requestedTile);
        }
    }
    QList<Window *> transients() const { return {}; }

    virtual QSizeF minSize() const = 0;
    virtual QSizeF maxSize() const = 0;
    virtual QSizeF constrainClientSize(const QSizeF &size) const;
    QSizeF constrainFrameSize(const QSizeF &size) const;
    virtual RectF resizeWithChecks(const RectF &geometry, const QSizeF &size) const = 0;
    RectF keepInArea(RectF geometry, RectF area, bool partial = false) const;
    RectF moveToArea(const RectF &geometry, const RectF &oldArea, const RectF &newArea);
    RectF ensureSpecialStateGeometry(const RectF &geometry);
    void checkWorkspacePosition(RectF oldGeometry = RectF(), LogicalOutput *oldOutput = nullptr);
    void checkOffscreenPosition(RectF *geom, const RectF &screenArea);
    void setVirtualKeyboardGeometry(const RectF &geo);
    void updateElectricGeometryRestore();
    RectF quickTileGeometryRestore() const;
    RectF nextInteractiveMoveGeometry(const RectF &rect) const;
    void handleQuickTileShortcut(QuickTileMode mode);
    void handleCustomQuickTileShortcut(QuickTileMode mode);
    void setQuickTileMode(QuickTileMode mode, const QPointF &tileAtPoint);
    void requestTile(Tile *tile);
    void sendToOutput(LogicalOutput *newOutput);
};
void Tile::manage(Window *window) { window->requestTile(this); }
void Tile::unmanage(Window *window) { window->requestTile(nullptr); }
void TileManager::forgetWindow(Window *window, void *)
{
    if (window->m_requestedTile >= &tiles.front() && window->m_requestedTile <= &tiles.back()) {
        window->forgetTile(window->m_requestedTile);
    }
}

struct X11Window : Window
{
    using FullScreenMode = Facts::FullScreenMode;
    MaximizeMode max_mode = MaximizeRestore;
    NetInfo net, *info = &net;
    MaximizeMode requestedMaximizeMode() const override { return max_mode; }
    bool isRequestedFullScreen() const override { return isFullScreen(); }
    bool isFullScreen() const override { return m_fullscreenMode != FullScreenNone; }
    void moved(const RectF &rect) override
    {
        m_frameGeometry = Xcb::fromXNative(Xcb::toXNative(rect));
        m_clientGeometry = RectF(framePosToClientPos(m_frameGeometry.topLeft()), frameSizeToClientSize(m_frameGeometry.size()));
        m_output = workspace()->outputAt(m_frameGeometry.center());
    }
    QPointF framePosToClientPos(const QPointF &point) const;
    QPointF nextFramePosToClientPos(const QPointF &point) const;
    QPointF clientPosToFramePos(const QPointF &point) const;
    QPointF nextClientPosToFramePos(const QPointF &point) const;
    QSizeF frameSizeToClientSize(const QSizeF &size) const;
    QSizeF clientSizeToFrameSize(const QSizeF &size) const;
    QSizeF nextFrameSizeToClientSize(const QSizeF &size) const override;
    QSizeF nextClientSizeToFrameSize(const QSizeF &size) const override;
    QSizeF minSize() const override;
    QSizeF maxSize() const override;
    QSizeF constrainClientSize(const QSizeF &size) const override;
    RectF resizeWithChecks(const RectF &geometry, const QSizeF &size) const override { return resizeWithChecks(geometry, size.width(), size.height(), XCB_GRAVITY_BIT_FORGET); }
    RectF resizeWithChecks(const RectF &geometry, const QSizeF &size, xcb_gravity_t gravity) const { return resizeWithChecks(geometry, size.width(), size.height(), gravity); }
    RectF resizeWithChecks(const RectF &geometry, qreal w, qreal h, xcb_gravity_t gravity) const;
    const QPointF calculateGravitation(bool invert) const;
    void getWmNormalHints();
    void configureRequest(int value_mask, qreal rx, qreal ry, qreal rw, qreal rh, int gravity, bool from_tool);
    void maximize(MaximizeMode mode, const RectF &restore = RectF()) override;
    void setFullScreen(bool set);
    void updateFullscreenMonitors(NETFullscreenMonitors topology);
    Rect fullscreenMonitorsArea(NETFullscreenMonitors topology) const;
    void firstSize(const RectF &geom, RectF area, bool session, bool partial_keep_in_area, bool dontKeepInArea);
};
struct StackingUpdatesBlocker
{
    StackingUpdatesBlocker(Workspace *) { note("stacking blocked"); }
    ~StackingUpdatesBlocker() { note("stacking free"); }
};
struct X11GeometryUpdatesBlocker
{
    X11Window *window;
    X11GeometryUpdatesBlocker(X11Window *window) : window(window) { window->blockGeometryUpdates(true); }
    ~X11GeometryUpdatesBlocker() { window->blockGeometryUpdates(false); }
};

struct XdgToplevelWindow : Window
{
    struct
    {
        LogicalOutput *output = nullptr;
        operator bool() const { return output; }
        LogicalOutput *data() const { return output; }
        void clear() { output = nullptr; }
    } m_fullScreenRequestedOutput;
    MaximizeMode m_requestedMaximizeMode = MaximizeRestore;
    bool m_isRequestedFullScreen = false;
    MaximizeMode requestedMaximizeMode() const override { return m_requestedMaximizeMode; }
    bool isRequestedFullScreen() const override { return m_isRequestedFullScreen; }
    QSizeF minSize() const override;
    QSizeF maxSize() const override;
    RectF resizeWithChecks(const RectF &geometry, const QSizeF &size) const override;
    void maximize(MaximizeMode mode, const RectF &restore = RectF()) override;
    void setFullScreen(bool set);
};
