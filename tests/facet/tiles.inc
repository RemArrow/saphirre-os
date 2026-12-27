// The classes around the functions in tiles.cpp, once for the original and once for ours. No Qt objects: signals are
// plain functions that call what was connected.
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
    virtual ~Tile() { qDeleteAll(m_children); }

    void setGeometryFromWindow(const RectF &geom);
    void setGeometryFromAbsolute(const RectF &geom);
    virtual void setRelativeGeometry(const RectF &geom);
    RectF relativeGeometry() const { return m_relativeGeometry; }
    RectF absoluteGeometry() const;
    RectF absoluteGeometryInScreen() const;
    RectF windowGeometry() const;
    Qt::Edges anchors() const;
    virtual bool supportsResizeGravity(Gravity gravity);
    void resizeFromGravity(Gravity gravity, int x_root, int y_root);
    void resizeByPixels(qreal delta, Qt::Edge edge);

    bool isRoot() const { return !m_parentTile; }
    bool isLayout() const { return m_children.count() > 0 || !m_parentTile; }
    bool isActive() const { return true; }
    QSizeF minimumSize() const { return m_minimumSize; }
    void setMinimumSize(const QSizeF &size) { m_minimumSize = size; setRelativeGeometry(m_relativeGeometry); }
    qreal padding() const { return m_padding; }
    void setPadding(qreal padding) { m_padding = padding; for (Tile *t : std::as_const(m_children)) t->setPadding(padding); }
    void setQuickTileMode(QuickTileMode mode) { m_quickTileMode = mode; }
    Tile *parentTile() const { return m_parentTile; }
    Tile *rootTile() { return m_parentTile ? m_parentTile->rootTile() : this; }
    TileManager *manager() const { return m_tiling; }
    QList<Tile *> childTiles() const { return m_children; }
    Tile *childTile(int row) { return row < 0 || row >= m_children.count() ? nullptr : m_children[row]; }
    int childCount() const { return m_children.count(); }
    int row() const { return m_parentTile ? m_parentTile->m_children.indexOf(this) : -1; }
    Tile *nextSibling() const { return !m_parentTile || row() == m_parentTile->childCount() - 1 ? nullptr : m_parentTile->m_children[row() + 1]; }
    Tile *previousSibling() const { return !m_parentTile || row() == 0 ? nullptr : m_parentTile->m_children[row() - 1]; }
    void insertChild(int position, Tile *item) { m_children.insert(std::clamp<qsizetype>(position, 0, m_children.length()), item); }
    void removeChild(Tile *child) { m_children.removeOne(child); }
    template<typename T>
    T *createChildAt(const RectF &geometry, int position)
    {
        T *t = new T(m_tiling, this);
        t->setRelativeGeometry(geometry);
        insertChild(position, t);
        return t;
    }
    QList<Tile *> descendants() const
    {
        QList<Tile *> all;
        for (Tile *t : m_children) {
            all << t << t->descendants();
        }
        return all;
    }
    QList<Window *> windows() const { return m_windows; }
    bool manage(Window *window) { m_windows.append(window); return true; }
    void remove(Window *window) { if (m_windows.removeOne(window)) windowRemoved(window); }

    void relativeGeometryChanged() { ++changes; if (geometryConnection) geometryConnection(); }
    void absoluteGeometryChanged() { }
    void windowGeometryChanged() { }
    void layoutModified() { ++layouts; if (m_parentTile) m_parentTile->layoutModified(); }
    void windowRemoved(Window *) { if (removedConnection) removedConnection(); }
    template<typename F>
    static void connect(Tile *tile, void (Tile::*)(), void *, F f) { tile->geometryConnection = f; }
    template<typename C>
    static void connect(Tile *tile, void (Tile::*)(Window *), C *c, void (C::*slot)()) { tile->removedConnection = [c, slot] { (c->*slot)(); }; }

    std::function<void()> geometryConnection, removedConnection;
    int changes = 0, layouts = 0;
    Tile *m_parentTile;
    TileManager *m_tiling;
    QList<Tile *> m_children;
    QList<Window *> m_windows;
    RectF m_relativeGeometry = RectF(0, 0, 1, 1);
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
    }
    TileModel *model() { return &m_model; }
    Tile *pick(const QPointF &point) const;
    TileModel m_model;
};

class TileManager
{
public:
    ::Output *output() const { return &screen; }
    RootTile *rootTile(int) const { return root; }
    void tileRemoved(CustomTile *) { }
    RootTile *root = nullptr;
};
