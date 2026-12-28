// The classes around the functions in tiles.cpp, once for the original and once for ours. No Qt objects: signals are
// plain functions that write down what they say and call what was connected.
class CustomTile;
class RootTile;
class TileManager;

struct TileModel
{
    void beginInsertTile(CustomTile *, int) { }
    void endInsertTile() { }
    void beginRemoveTile(CustomTile *) { }
    void endRemoveTile() { }
};

class Tile
{
public:
    enum class LayoutDirection { Floating = 0, Horizontal = 1, Vertical = 2 };

    Tile(TileManager *tiling, Tile *parent)
        : m_parentTile(parent)
        , m_tiling(tiling)
    {
        if (parent) {
            m_padding = parent->m_padding;
            m_minimumSize = parent->m_minimumSize;
        }
    }
    virtual ~Tile()
    {
        const auto children = m_children;
        goAway();
        qDeleteAll(children);
    }
    void goAway(); // what the real one does when it's destroyed

    bool isActive() const;
    void setGeometryFromWindow(const RectF &geom);
    void setGeometryFromAbsolute(const RectF &geom);
    virtual void setRelativeGeometry(const RectF &geom);
    RectF relativeGeometry() const;
    RectF absoluteGeometry() const;
    RectF absoluteGeometryInScreen() const;
    RectF windowGeometry() const;
    RectF maximizedWindowGeometry() const;
    Qt::Edges anchors() const;
    virtual bool supportsResizeGravity(Gravity gravity);
    void resizeFromGravity(Gravity gravity, int x_root, int y_root);
    void resizeByPixels(qreal delta, Qt::Edge edge);
    void resizeWindows();
    void handWindowsOn();

    bool isRoot() const;
    bool isLayout() const;
    bool canBeRemoved() const;
    QSizeF minimumSize() const;
    void setMinimumSize(const QSizeF &size);
    qreal padding() const;
    void setPadding(qreal padding);
    QuickTileMode quickTileMode() const;
    void setQuickTileMode(QuickTileMode mode);
    Tile *parentTile() const;
    Tile *rootTile() const;
    TileManager *manager() const;
    QList<Tile *> childTiles() const;
    Tile *childTile(int row);
    int childCount() const;
    int row() const;
    Tile *nextSibling() const;
    Tile *previousSibling() const;
    void insertChild(int position, Tile *item);
    void destroyChild(Tile *tile);
    void removeChild(Tile *child);
    void visitDescendants(std::function<void(Tile *child)> callback);
    template<typename T>
    T *createChildAt(const RectF &geometry, int position)
    {
        T *t = new T(m_tiling, this);
        t->setRelativeGeometry(geometry);
        insertChild(position, t);
        return t;
    }
    QList<Tile *> descendants() const;
    QList<Window *> windows() const;
    bool manage(Window *window);
    bool unmanage(Window *window);
    void forget(Window *window);
    void add(Window *window);
    bool remove(Window *window);

    void setParent(Tile *) { }
    void relativeGeometryChanged() { ++changes; if (geometryConnection) geometryConnection(); }
    void absoluteGeometryChanged() { }
    void windowGeometryChanged() { heard += 'g'; }
    void paddingChanged(qreal) { heard += 'p'; }
    void minimumSizeChanged(const QSizeF &) { heard += 'm'; }
    void isLayoutChanged(bool now) { heard += now ? 'L' : 'l'; }
    void childTilesChanged() { heard += 'c'; }
    void rowChanged(int row) { heard += QByteArray::number(row); }
    void windowsChanged() { heard += 'w'; }
    void windowAdded(Window *window) { heard += '+' + QByteArray::number(window->number); }
    void windowRemoved(Window *window) { heard += '-' + QByteArray::number(window->number); if (removedConnection) removedConnection(); }
    void layoutModified() { ++layouts; if (m_parentTile) m_parentTile->layoutModified(); }
    template<typename F>
    static void connect(Tile *tile, void (Tile::*)(), void *, F f) { tile->geometryConnection = f; }
    template<typename C>
    static void connect(Tile *tile, void (Tile::*)(Window *), C *c, void (C::*slot)()) { tile->removedConnection = [c, slot] { (c->*slot)(); }; }

    std::function<void()> geometryConnection, removedConnection;
    int changes = 0, layouts = 0;
    QByteArray heard;
    Tile *m_parentTile;
    TileManager *m_tiling;
    QList<Tile *> m_children;
    QList<Window *> m_windows;
    RectF m_relativeGeometry;
    qreal m_padding = 4.0;
    QSizeF m_minimumSize = QSizeF(0.15, 0.15);
    QuickTileMode m_quickTileMode;
    int m_desktop = 0;
};

class CustomTile : public Tile
{
public:
    CustomTile(TileManager *tiling, CustomTile *parent)
        : Tile(tiling, parent)
    {
        setQuickTileMode(QuickTileFlag::Custom);
        m_geometryLock = true;
    }
    CustomTile *createChildAt(const RectF &geometry, LayoutDirection direction, int position)
    {
        CustomTile *tile = new CustomTile(manager(), this);
        tile->setRelativeGeometry(geometry);
        tile->setLayoutDirection(direction);
        insertChild(position, tile);
        return tile;
    }
    void setRelativeGeometry(const RectF &geom) override;
    bool supportsResizeGravity(Gravity gravity) override;
    QList<CustomTile *> split(LayoutDirection newDirection);
    void moveByPixels(const QPointF &delta);
    void remove();
    using Tile::remove;
    CustomTile *nextTileAt(Qt::Edge edge) const;
    void setLayoutDirection(LayoutDirection direction) { m_layoutDirection = direction; }
    LayoutDirection layoutDirection() const { return m_layoutDirection; }
    void deleteLater() { gone << this; }

    static inline QList<CustomTile *> gone;
    LayoutDirection m_layoutDirection = LayoutDirection::Floating;
    bool m_geometryLock = false;
};

class RootTile : public CustomTile
{
public:
    RootTile(TileManager *tiling)
        : CustomTile(tiling, nullptr)
    {
        setRelativeGeometry({0, 0, 1, 1});
        changes = 0;
    }
    TileModel *model() const { return &m_model; }
    Tile *pick(const QPointF &point) const;
    Tile *tileForWindow(Window *window);
    mutable TileModel m_model;
};

class TileManager
{
public:
    TileManager() { current = this; }
    ::Output *output() const { return &screen; }
    RootTile *rootTile(int) const { return root; }
    Tile *quickRootTile(int) const { return quick; }
    void tileRemoved(CustomTile *) { }
    bool tearingDown() const { return over; }
    static inline TileManager *current;
    RootTile *root = nullptr;
    Tile *quick = nullptr;
    bool active = true, over = false;
};
inline bool Tile::isActive() const { return m_tiling->active; }

// The only screen has the tiles of this side.
struct Workspace
{
    QList<::Output *> outputs() const { return {&screen}; }
    TileManager *tileManager(::Output *) const { return TileManager::current; }
    RectF clientArea(int, ::Output *output) const { return workArea(output); }
};
[[maybe_unused]] static Workspace *workspace()
{
    static Workspace one;
    return &one;
}
// These tiles have no names for their classes.
template<typename T>
static T qobject_cast(Tile *tile) { return dynamic_cast<T>(tile); }
