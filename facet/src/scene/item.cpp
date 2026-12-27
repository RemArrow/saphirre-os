/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "scene/item.h"
#include "core/outputlayer.h"
#include "core/pixelgrid.h"
#include "core/regionbridge.h"
#include "scene/scene.h"
#include "utils/common.h"
#include "workspace.h"

#include "facet/areas.h"
#include "facet/tree.h"

namespace KWin
{

using Facet::Change;
using Facet::Damage;
using Facet::Destination;
using Facet::tree;

// Only this adapter needs the private caches. Each call back into Qt that can emit signals
// happens after Rust has finished borrowing the lists.
struct ItemAccess
{
    static Facet::Links links()
    {
        return {
            .step = [](const Item *i) { return Facet::Step{i->m_parentItem, i->m_position, !i->m_transform.isIdentity()}; },
            .node = [](const Item *i) {
                return Facet::Node{i->m_boundingRect, i->m_size, i->m_opacity, i->m_effectiveVisible, i->m_explicitVisible, i->hasEffects()};
            },
            .children = [](const Item *i, bool sorted) {
                if (sorted && !i->m_sortedChildItems) {
                    i->sortedChildItems();
                }
                const auto &list = sorted ? *i->m_sortedChildItems : i->m_childItems;
                return Facet::Children{list.constData(), size_t(list.size())};
            },
            .z = [](const Item *i) { return i->m_z; },
            .matrix = [](const Item *i, bool scene) {
                const auto &m = scene ? i->m_itemToSceneTransform : i->m_transform;
                return Facet::Matrix{{m.m11(), m.m12(), m.m13(), m.m21(), m.m22(), m.m23(), m.dx(), m.dy(), m.m33()}};
            },
            .cache = [](Item *i, const Facet::Matrix &matrix) {
                const auto &m = matrix.data;
                i->m_itemToSceneTransform = QTransform(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]);
                i->m_sceneToItemTransform = i->m_itemToSceneTransform.inverted();
            },
            .map = [](const Item *i, Facet::Space space, const RectF &rect, double scale) -> RectF {
                using enum Facet::Space;
                switch (space) {
                case Parent:
                    return i->m_transform.mapRect(rect).translated(i->m_position);
                case Local:
                    return i->m_transform.inverted().mapRect(rect);
                case Pixels:
                    return (QTransform::fromScale(1 / scale, 1 / scale) * i->m_transform * QTransform::fromScale(scale, scale)).mapRect(rect);
                case Scene:
                    return i->m_itemToSceneTransform.mapRect(rect);
                case FromScene:
                    return i->m_sceneToItemTransform.mapRect(rect);
                }
                Q_UNREACHABLE();
            },
        };
    }

    static void repaint(Item *item, Damage damage)
    {
        switch (damage) {
        case Damage::Move:
            item->scheduleMoveRepaint(item);
            break;
        case Damage::Rect:
            item->scheduleRepaint(item->rect());
            break;
        case Damage::Bounds:
            item->scheduleRepaint(item->boundingRect());
            break;
        case Damage::Scene:
            item->scheduleSceneRepaintInternal(item->boundingRect());
            break;
        default:
            break;
        }
    }

    static void change(Item *item, Change change, auto &field, const auto &value)
    {
        const auto update = Facet::facet_item_update(change, item->isVisible());
        repaint(item, update.before);
        field = value;
        if (update.transform) {
            item->updateItemToSceneTransform();
        }
        if (update.parentBounds && item->m_parentItem) {
            item->m_parentItem->updateBoundingRect();
        }
        if (update.bounds) {
            item->updateBoundingRect();
        }
        // A boundingRectChanged handler may have shown the item.
        repaint(item, Facet::facet_item_update(change, item->isVisible()).after);
    }

    static void stack(Item *item, Item *sibling, bool after)
    {
        Item *parent = item->parentItem();
        if (!sibling || !parent || sibling->parentItem() != parent) {
            qCDebug(KWIN_CORE) << Q_FUNC_INFO << "requires items to be siblings";
            return;
        }
        auto &list = parent->m_childItems;
        if (Facet::facet_item_stack(list.data(), list.size(), item, sibling, after)) {
            parent->markSortedChildItemsDirty();
            item->scheduleSceneRepaint(item->boundingRect());
            sibling->scheduleSceneRepaint(sibling->boundingRect());
        }
    }

    static void schedule(Item *item, RenderView *view, Damage damage, const RegionF &region, Item *moved = nullptr,
                         std::optional<std::chrono::steady_clock::time_point> target = std::nullopt)
    {
        const bool draws = view->shouldRenderItem(item);
        const bool hole = !draws && damage == Damage::Scene && view->shouldRenderHole(item);
        if (!draws && !hole) {
            return;
        }
        const Region dirty = moved || damage == Damage::Frame ? Region(item->paintedDeviceArea(view, item->rect())) : item->paintedDeviceArea(view, region);
        if (dirty.isEmpty()) {
            return;
        }
        switch (Facet::facet_item_destination(damage, draws, hole, moved && view->canSkipMoveRepaint(moved))) {
        case Destination::Item:
            item->m_deviceRepaints[view] += dirty;
            [[fallthrough]];
        case Destination::Schedule:
            view->scheduleRepaint(item, target);
            break;
        case Destination::Scene:
            item->m_scene->addDeviceRepaint(view, dirty);
            break;
        case Destination::Skip:
            break;
        }
    }
};

const Facet::Links Facet::tree = ItemAccess::links();

ItemEffect::ItemEffect(Item *item)
    : m_item(item)
{
    item->addEffect();
}

ItemEffect::ItemEffect(ItemEffect &&move)
    : m_item(std::exchange(move.m_item, nullptr))
{
}

ItemEffect::ItemEffect()
{
}

ItemEffect::~ItemEffect()
{
    if (m_item) {
        m_item->removeEffect();
    }
}

ItemEffect &ItemEffect::operator=(ItemEffect &&move)
{
    std::swap(m_item, move.m_item);
    return *this;
}

Item::Item(Item *parent)
{
    setParentItem(parent);
}

Item::~Item()
{
    setParentItem(nullptr);
}

Scene *Item::scene() const
{
    return m_scene;
}

qreal Item::opacity() const
{
    return m_opacity;
}

void Item::setOpacity(qreal opacity)
{
    if (m_opacity != opacity) {
        ItemAccess::change(this, Change::Opacity, m_opacity, opacity);
    }
}

int Item::z() const
{
    return m_z;
}

void Item::setZ(int z)
{
    if (m_z == z) {
        return;
    }
    m_z = z;
    if (m_parentItem) {
        m_parentItem->markSortedChildItemsDirty();
    }
    ItemAccess::repaint(this, Facet::facet_item_update(Change::Order, isVisible()).after);
}

Item *Item::parentItem() const
{
    return m_parentItem;
}

void Item::setParentItem(Item *item)
{
    if (m_parentItem == item || item == this || (item && isAncestorOf(item))) {
        return;
    }
    if (m_parentItem) {
        m_parentItem->removeChild(this);
    }
    m_parentItem = item;
    setScene(item ? item->scene() : nullptr);

    if (m_parentItem) {
        m_parentItem->addChild(this);
    }
    updateItemToSceneTransform();
    updateEffectiveVisibility();
}

void Item::addChild(Item *item)
{
    Q_ASSERT(!m_childItems.contains(item));

    m_childItems.append(item);
    markSortedChildItemsDirty();

    updateBoundingRect();
    scheduleRepaint(Facet::facet_item_parent_bounds(tree, item));

    Q_EMIT childAdded(item);
}

void Item::removeChild(Item *item)
{
    Q_ASSERT(m_childItems.contains(item));
    scheduleRepaint(Facet::facet_item_parent_bounds(tree, item));

    m_childItems.removeOne(item);
    markSortedChildItemsDirty();

    updateBoundingRect();

    Q_EMIT childRemoved(item);
}

QList<Item *> Item::childItems() const
{
    return m_childItems;
}

void Item::setScene(Scene *scene)
{
    if (m_scene == scene) {
        return;
    }
    if (m_scene) {
        for (auto it = m_deviceRepaints.constBegin(); it != m_deviceRepaints.constEnd(); ++it) {
            RenderView *view = it.key();
            const Region &dirty = it.value();
            if (!dirty.isEmpty()) {
                m_scene->addDeviceRepaint(view, dirty);
            }
        }
        m_deviceRepaints.clear();
        disconnect(m_scene, &Scene::viewRemoved, this, &Item::removeRepaints);
    }
    if (scene) {
        connect(scene, &Scene::viewRemoved, this, &Item::removeRepaints);
    }

    m_scene = scene;

    for (Item *childItem : std::as_const(m_childItems)) {
        childItem->setScene(scene);
    }
}

QPointF Item::position() const
{
    return m_position;
}

void Item::setPosition(const QPointF &point)
{
    if (m_position != point) {
        ItemAccess::change(this, Change::Position, m_position, point);
        Q_EMIT positionChanged();
    }
}

QSizeF Item::size() const
{
    return m_size;
}

void Item::setSize(const QSizeF &size)
{
    if (m_size != size) {
        ItemAccess::change(this, Change::Size, m_size, size);
        discardQuads();
        Q_EMIT sizeChanged();
    }
}

void Item::setGeometry(const RectF &rect)
{
    setPosition(rect.topLeft());
    setSize(rect.size());
}

RectF Item::rect() const
{
    return RectF(QPoint(0, 0), size());
}

RectF Item::boundingRect() const
{
    return m_boundingRect;
}

void Item::updateBoundingRect()
{
    const RectF boundingRect = Facet::facet_item_bounds(tree, this);
    if (m_boundingRect != boundingRect) {
        m_boundingRect = boundingRect;
        Q_EMIT boundingRectChanged();
        if (m_parentItem) {
            m_parentItem->updateBoundingRect();
        }
    }
}

RegionF Item::shape() const
{
    return RegionF();
}

RegionF Item::opaque() const
{
    return RegionF();
}

QTransform Item::transform() const
{
    return m_transform;
}

void Item::setTransform(const QTransform &transform)
{
    if (m_transform != transform) {
        ItemAccess::change(this, Change::Transform, m_transform, transform);
    }
}

void Item::updateItemToSceneTransform()
{
    Facet::facet_item_transforms(tree, this);
}

Region Item::mapToView(const Region &region, const RenderView *view) const
{
    Region ret;
    for (RectF rect : region.rects()) {
        ret |= mapToView(rect, view).toAlignedRect();
    }
    return ret;
}

RegionF Item::mapToView(const RegionF &region, const RenderView *view) const
{
    RegionF ret;
    for (const RectF &rect : region.rects()) {
        ret |= mapToView(rect, view);
    }
    return ret;
}

RectF Item::mapToView(const RectF &rect, const RenderView *view) const
{
    return Facet::facet_item_view(tree, this, rect, view->scale());
}

Region Item::mapToScene(const Region &region) const
{
    if (region.isEmpty()) {
        return Region();
    }
    Region ret;
    for (const Rect &rect : region.rects()) {
        ret |= m_itemToSceneTransform.mapRect(rect);
    }
    return ret;
}

RegionF Item::mapToScene(const RegionF &region) const
{
    RegionF ret;
    for (const RectF &rect : region.rects()) {
        ret |= m_itemToSceneTransform.mapRect(rect);
    }
    return ret;
}

RectF Item::mapToScene(const RectF &rect) const
{
    return Facet::facet_item_scene(tree, this, rect, false);
}

RectF Item::mapFromScene(const RectF &rect) const
{
    return Facet::facet_item_scene(tree, this, rect, true);
}

Rect Item::paintedDeviceArea(RenderView *view, const RectF &rect) const
{
    return Facet::facet_item_painted(tree, this, rect, {view->viewport(), view->scale(), view->renderOffset()});
}

Region Item::paintedDeviceArea(RenderView *view, const RegionF &region) const
{
    return RegionBridge::take<Region>(Facet::facet_item_painted_region(tree, this, RegionBridge::view(region), {view->viewport(), view->scale(), view->renderOffset()}));
}

void Item::stackBefore(Item *sibling)
{
    ItemAccess::stack(this, sibling, false);
}

void Item::stackAfter(Item *sibling)
{
    ItemAccess::stack(this, sibling, true);
}

void Item::scheduleRepaint(const RegionF &region)
{
    if (isVisible()) {
        scheduleRepaintInternal(region);
    }
}

void Item::scheduleRepaint(RenderView *view, const RegionF &region)
{
    if (isVisible()) {
        scheduleRepaintInternal(view, region);
    }
}

void Item::scheduleRepaintInternal(const RegionF &region)
{
    if (!m_scene) {
        return;
    }
    const auto views = m_scene->views();
    for (RenderView *view : views) {
        ItemAccess::schedule(this, view, Damage::Bounds, region);
    }
}

void Item::scheduleMoveRepaint(Item *originallyMovedItem)
{
    if (!m_scene || !isVisible()) {
        return;
    }
    const auto views = m_scene->views();
    for (RenderView *view : views) {
        ItemAccess::schedule(this, view, Damage::Move, {}, originallyMovedItem);
    }
    for (Item *child : std::as_const(m_childItems)) {
        child->scheduleMoveRepaint(originallyMovedItem);
    }
}

void Item::scheduleRepaintInternal(RenderView *view, const RegionF &region)
{
    if (m_scene) {
        ItemAccess::schedule(this, view, Damage::Bounds, region);
    }
}

void Item::scheduleFrame(std::optional<std::chrono::steady_clock::time_point> targetTime)
{
    if (!m_scene || !isVisible()) {
        return;
    }
    const auto views = m_scene->views();
    for (RenderView *view : views) {
        ItemAccess::schedule(this, view, Damage::Frame, {}, nullptr, targetTime);
    }
}

void Item::scheduleSceneRepaintInternal(const RegionF &region)
{
    if (!m_scene) {
        return;
    }
    const auto views = m_scene->views();
    for (RenderView *view : views) {
        ItemAccess::schedule(this, view, Damage::Scene, region);
    }
}

void Item::preprocess(ItemRenderer *renderer)
{
}

WindowQuadList Item::buildQuads(ItemRenderer *renderer) const
{
    return WindowQuadList();
}

void Item::discardQuads()
{
    m_quads.reset();
}

WindowQuadList Item::quads(ItemRenderer *renderer) const
{
    if (!m_quads.has_value()) {
        m_quads = buildQuads(renderer);
    }
    return m_quads.value();
}

bool Item::hasRepaints(RenderView *view) const
{
    const auto it = m_deviceRepaints.find(view);
    return it != m_deviceRepaints.end() && !it->isEmpty();
}

Region Item::takeDeviceRepaints(RenderView *view)
{
    auto &repaints = m_deviceRepaints[view];
    Region reg;
    std::swap(reg, repaints);
    return reg;
}

void Item::resetRepaints(RenderView *view)
{
    m_deviceRepaints.insert(view, Region());
}

void Item::removeRepaints(RenderView *view)
{
    m_deviceRepaints.remove(view);
}

bool Item::explicitVisible() const
{
    return m_explicitVisible;
}

bool Item::isVisible() const
{
    return m_effectiveVisible;
}

void Item::setVisible(bool visible)
{
    if (m_explicitVisible != visible) {
        m_explicitVisible = visible;
        updateEffectiveVisibility();
    }
}

BorderRadius Item::borderRadius() const
{
    return m_borderRadius;
}

void Item::setBorderRadius(const BorderRadius &radius)
{
    if (m_borderRadius != radius) {
        ItemAccess::change(this, Change::Border, m_borderRadius, radius);
    }
}

void Item::scheduleRepaint(const RectF &region)
{
    scheduleRepaint(RegionF(region));
}

void Item::scheduleSceneRepaint(const RectF &region)
{
    scheduleSceneRepaint(RegionF(region));
}

void Item::scheduleSceneRepaint(const RegionF &region)
{
    if (isVisible()) {
        scheduleSceneRepaintInternal(region);
    }
}

bool Item::computeEffectiveVisibility() const
{
    return Facet::facet_item_visible(tree, this);
}

void Item::updateEffectiveVisibility()
{
    const bool effectiveVisible = computeEffectiveVisibility();
    if (m_effectiveVisible == effectiveVisible) {
        return;
    }

    m_effectiveVisible = effectiveVisible;
    ItemAccess::repaint(this, Facet::facet_item_update(Change::Visibility, effectiveVisible).after);

    for (Item *childItem : std::as_const(m_childItems)) {
        childItem->updateEffectiveVisibility();
    }
    Q_EMIT visibleChanged();
}

QList<Item *> Item::sortedChildItems() const
{
    if (!m_sortedChildItems.has_value()) {
        QList<Item *> items = m_childItems;
        Facet::facet_item_sort(tree, items.data(), items.size());
        m_sortedChildItems = items;
    }
    return m_sortedChildItems.value();
}

void Item::markSortedChildItemsDirty()
{
    m_sortedChildItems.reset();
}

const std::shared_ptr<ColorDescription> &Item::colorDescription() const
{
    return m_colorDescription;
}

RenderingIntent Item::renderingIntent() const
{
    return m_renderingIntent;
}

void Item::setColorDescription(const std::shared_ptr<ColorDescription> &description)
{
    m_colorDescription = description;
}

void Item::setRenderingIntent(RenderingIntent intent)
{
    m_renderingIntent = intent;
}

PresentationModeHint Item::presentationHint() const
{
    return m_presentationHint;
}

void Item::setPresentationHint(PresentationModeHint hint)
{
    m_presentationHint = hint;
}

bool Item::hasEffects() const
{
    return m_effectCount != 0;
}

void Item::addEffect()
{
    m_effectCount++;
}

void Item::removeEffect()
{
    Q_ASSERT(m_effectCount > 0);
    m_effectCount--;
}

void Item::collectItems(QList<QPointer<Item>> &list, LogicalOutput *filter, SceneView *viewFilter)
{
    // The visibility of the item itself is not checked here to be able to paint hidden items for
    // things like screncasts or thumbnails
    list.push_back(this);
    for (const auto child : std::as_const(m_childItems)) {
        if (!child->explicitVisible()) {
            continue;
        }
        if (viewFilter && viewFilter->shouldHideItem(child)) {
            continue;
        }
        if (workspace()->outputAt(child->mapToScene(child->boundingRect()).center()) == filter) {
            child->collectItems(list, filter, viewFilter);
        }
    }
}

void Item::framePainted(SceneView *view, LogicalOutput *output, OutputFrame *frame, std::chrono::milliseconds timestamp)
{
    // this temporary list + the nullptr checks are required
    // because items may apply changes in framePainted that
    // can delete other items in the list, for example unmapping
    // of a window, applying blur changes or similar
    QList<QPointer<Item>> list;
    list.reserve(100);
    collectItems(list, output, view);
    for (QPointer<Item> item : list) {
        if (item) {
            item->handleFramePainted(view, output, frame, timestamp);
        }
    }
}

void Item::prepareFrame(SceneView *view, LogicalOutput *output, std::chrono::nanoseconds timestamp)
{
    QList<QPointer<Item>> list;
    list.reserve(100);
    collectItems(list, output, view);
    for (QPointer<Item> item : list) {
        if (item) {
            item->handlePrepareFrame(view, timestamp);
        }
    }
}

void Item::handlePrepareFrame(SceneView *view, std::chrono::nanoseconds timestamp)
{
}

bool Item::isAncestorOf(const Item *item) const
{
    return Facet::facet_item_ancestor(tree, this, item);
}

void Item::handleFramePainted(SceneView *view, LogicalOutput *output, OutputFrame *frame, std::chrono::milliseconds timestamp)
{
}

void Item::releaseResources(RenderDevice *device)
{
}

bool Item::hasVisibleContents() const
{
    return Facet::facet_item_contents(tree, this);
}

} // namespace KWin

#include "moc_item.cpp"
