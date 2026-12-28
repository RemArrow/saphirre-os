// The original Item tree, surface, viewport and paint passes next to ours. See tree.sh for the cuts from git.
// We reject a parent cycle instead of recursing forever. We also count the first view's pixels when choosing a
// surface's primary view. Those two cases are checked separately from the random edits.
#include <QtCore>
#include <QtGui>
#include <ranges>
#include <optional>
#include <deque>
#include <unordered_map>
#include "compare.h"
#include "core/pixelgrid.h"
#include "core/regionbridge.h"
#include "scene/itemgeometry.h"
#include "scene/borderradius.h"
#include "facet/areas.h"
#include "facet/paint.h"
#include "facet/surface.h"

using namespace std::chrono_literals;
Q_LOGGING_CATEGORY(KWIN_CORE, "compare")
namespace KWin
{
#include "output-type.inc"
#include "radius.inc"
}
#include "transform.inc"
namespace KWin
{
#include "output.inc"
struct ColorDescription { static inline std::shared_ptr<ColorDescription> sRGB; };
enum class RenderingIntent { Perceptual };
enum class PresentationModeHint { VSync };
struct Workspace {
    std::nullptr_t outputAt(const QPointF &) { return nullptr; }
};
static Workspace *workspace() { static Workspace w; return &w; }
struct RenderTarget
{
    OutputTransform turn;
    QSize size() const { return QSize(2560, 1440); }
    QSize transformedSize() const { return turn.map(size()); }
    OutputTransform transform() const { return turn; }
};
struct FormatInfo
{
    uint32_t bitsPerPixel;
    static std::optional<FormatInfo> get(int bits) { return FormatInfo{uint32_t(bits)}; }
};
struct WindowPrePaintData { int mask = 0; };
struct Effects
{
    bool blocked = false;
    bool blocksDirectScanout() const { return blocked; }
    void prePaintWindow(auto *, int *mask, WindowPrePaintData &data) { data.mask |= *mask; }
};
static Effects instance, *effects = &instance;
static std::chrono::steady_clock::time_point moment{1h};
struct Situation
{
    int bits;
    bool bit(int i) const { return bits >> i & 1; }
    bool readyForPainting() const { return bit(0); }
    bool isScreenLocked() const { return bit(1); }
    bool isLockScreen() const { return bit(2); }
    bool isInputMethod() const { return bit(3); }
    bool isLockScreenOverlay() const { return bit(4); }
    bool isInteractiveResize() const { return bit(5); }
    bool isInteractiveMove() const { return bit(6); }
    bool isOnCurrentDesktop() const { return bit(7); }
    bool isOnCurrentActivity() const { return bit(8); }
    bool isMinimized() const { return bit(9); }
    bool isHidden() const { return bit(10); }
    bool isHiddenByShowDesktop() const { return bit(11); }
};
}
#include "moc_tree-old.cpp"
#include "moc_tree-new.cpp"
#include "tree-old.inc"
#include "tree-new.inc"

using namespace KWin;

static long passes, layered, dirtied, planes, giant;
static bool check(bool same, const char *what)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s\n", what);
    }
    return same;
}

// Everything that can be seen of a tree, as numbers, and where each group of them starts.
struct Seen : std::vector<double>
{
    std::vector<std::tuple<size_t, const char *, int>> marks;
    void mark(const char *what, int item = -1) { marks.push_back({size(), what, item}); }
    void add(double value) { push_back(value); }
    void add(const RectF &r) { insert(end(), {r.left(), r.top(), r.right(), r.bottom()}); }
    void add(const RegionF &region)
    {
        add(region.rects().size());
        for (const RectF &r : region.rects()) {
            add(r);
        }
    }
    void add(const Region &region)
    {
        add(region.rects().size());
        for (const Rect &r : region.rects()) {
            add(RectF(r));
        }
    }
};

static void compare(const Seen &before, const Seen &after, const char *when, int change = -1)
{
    if (check(std::ranges::equal(before, after), when) || differences > 12) {
        return;
    }
    const size_t at = std::ranges::mismatch(before, after).in1 - before.begin();
    std::tuple<size_t, const char *, int> mark{0, "", 0};
    for (const auto &next : before.marks) {
        if (std::get<0>(next) <= at) {
            mark = next;
        }
    }
    printf("  change %d, %s of item %d, number %zu: %.17g, ours %.17g\n", change, std::get<1>(mark), std::get<2>(mark), at - std::get<0>(mark),
           at < before.size() ? before[at] : NAN, at < after.size() ? after[at] : NAN);
}

template<typename S>
struct World
{
    using Item = S::Base;
    // The scene still writes to these at the end.
    std::vector<int> events;
    S::View screens[2];
    S scene;
    QList<Item *> items;

    World()
    {
        for (auto &screen : screens) {
            scene.screens.append(&screen);
        }
        scene.painted_delegate = &screens[0];
        items = {scene.containerItem(), scene.overlayItem(), scene.cursorItem()};
        for (auto *item : items) {
            listen(item);
        }
    }
    ~World()
    {
        for (int i = items.size() - 1; i > 2; --i) {
            remove(i);
        }
    }
    int index(const Item *item) const { return items.indexOf(item); }
    void listen(Item *item)
    {
        const int i = items.indexOf(item) * 10;
        auto note = [this, i](int what) { return [this, i, what] { events.push_back(i + what); }; };
        QObject::connect(item, &Item::boundingRectChanged, note(0));
        QObject::connect(item, &Item::positionChanged, note(1));
        QObject::connect(item, &Item::sizeChanged, note(2));
        QObject::connect(item, &Item::visibleChanged, note(3));
        QObject::connect(item, &Item::childAdded, note(4));
        QObject::connect(item, &Item::childRemoved, note(5));
    }
    void add(int kind, int parent)
    {
        Item *item;
        if (kind == 0) {
            auto window = new S::WindowType(items[0]);
            scene.stacking_order.append(window);
            item = window;
        } else if (kind == 1) {
            item = new S::Background(items[parent]);
        } else if (kind == 2) {
            item = new Item(items[parent]);
        } else {
            item = new S::Surface(items[parent]);
        }
        items.append(item);
        listen(item);
    }
    void remove(int i)
    {
        scene.stacking_order.removeIf([&](auto *window) { return window == items[i]; });
        for (auto &screen : screens) {
            for (auto **special : {&screen.excluded, &screen.hole, &screen.moves}) {
                if (*special == items[i]) {
                    *special = nullptr;
                }
            }
        }
        delete std::exchange(items[i], nullptr);
    }
    S::Surface *surface(int i) { return dynamic_cast<S::Surface *>(items[i]); }

    Seen look(const RectF &r, const Region &region)
    {
        Seen s;
        for (int i = 0; i < items.size(); ++i) {
            auto *item = items[i];
            if (!item) {
                continue;
            }
            s.mark("bounds", i);
            s.add(item->boundingRect());
            s.add(item->rect());
            s.mark("flags", i);
            s.add(item->isVisible() + 2 * item->hasVisibleContents() + 4 * item->isAncestorOf(items.back()));
            s.mark("scene", i);
            s.add(item->mapToScene(r));
            s.add(item->mapFromScene(r));
            for (auto &screen : screens) {
                s.mark("place in the view", i);
                s.add(item->mapToView(r, &screen));
                s.mark("painted area", i);
                s.add(RectF(item->paintedDeviceArea(&screen, r)));
                s.mark("repaints", i);
                s.add(scene.pending(item, &screen));
            }
            s.mark("children", i);
            for (const auto &list : {item->childItems(), item->sortedChildItems()}) {
                s.add(list.size());
                for (auto *child : list) {
                    s.add(index(child));
                }
            }
            if (auto it = surface(i)) {
                s.mark("surface", i);
                s.add(it->mapFromBuffer(region));
                for (const WindowQuad &quad : it->buildQuads(nullptr)) {
                    for (int corner = 0; corner < 4; ++corner) {
                        s.insert(s.end(), {quad[corner].x(), quad[corner].y(), quad[corner].u(), quad[corner].v()});
                    }
                }
                s.add(typename S::Layer{{it}}.scanoutCandidate() == it);
                s.add(it->frameTimeEstimation().value_or(-1ns).count());
            }
        }
        for (auto &screen : screens) {
            s.mark("damage");
            s.add(screen.damage);
            s.mark("schedule");
            s.add(screen.scheduled.size());
            for (auto *item : std::exchange(screen.scheduled, {})) {
                s.add(index(item));
            }
        }
        s.mark("signals");
        s.add(events.size());
        s.insert(s.end(), events.begin(), events.end());
        events.clear();
        return s;
    }

    // One frame: what has to be painted, and what gets layers of its own.
    Seen paint(int mask, const Region &damage, const RenderTarget &target, int limit)
    {
        Seen s;
        auto &context = scene.m_paintContext;
        context.mask = mask;
        scene.preparePaintSimpleScreen();
        auto note = [&] {
            for (const auto &data : context.phase2Data) {
                s.mark("window", index(data.item));
                s.add(data.deviceRegion);
                s.add(data.deviceOpaque);
            }
        };
        note();
        const Region dirty = scene.collectDamage();
        s.mark("damage");
        s.add(dirty);
        s.add(context.deviceDamage);
        note();
        const auto &screen = screens[0];
        s.mark("background");
        s.add(scene.cull(typename S::Viewport(screen.viewport(), screen.scale(), target, screen.m_renderOffset), damage | dirty));
        note();
        const auto layers = scene.layerCandidates(limit);
        s.mark("layers", limit * 100 + 10 * s_forceSoftwareCursor + effects->blocked);
        for (auto *item : layers) {
            s.add(index(item));
        }
        dirtied += !dirty.isEmpty();
        layered += layers.size() > 1;
        planes += layers.size();
        ++passes;
        context.phase2Data.clear();
        context.deviceDamage = Region();
        for (auto &screen : screens) {
            screen.damage = Region();
        }
        return s;
    }
};

static double number(double from, double to) { return roll(3) ? std::round(roll(from, to)) : roll(from, to); }
static RectF rect(double size) { return RectF(number(-size, size), number(-size, size), number(0, size), number(0, size)); }
// Each side has its own class for round corners.
static void roundOff(auto *item, double topLeft, double topRight, double bottomRight, double bottomLeft)
{
    item->setBorderRadius(decltype(item->borderRadius())(topLeft, topRight, bottomRight, bottomLeft));
}
static QTransform turn()
{
    switch (roll(6)) {
    case 0:
        return QTransform::fromScale(roll(0.1, 3.0), roll(0.1, 3.0));
    case 1:
        return QTransform().translate(number(-50, 50), number(-50, 50)).rotate(roll(-180.0, 180.0));
    case 2:
        return QTransform().rotate(roll(-80.0, 80.0), Qt::YAxis);
    case 3:
        return QTransform::fromTranslate(number(-50, 50), number(-50, 50));
    default:
        return QTransform();
    }
}

static void trees(int rounds)
{
    const double scales[] = {1, 1.25, 1.5, 2, 1.7};
    for (int round = 0; round < rounds; ++round) {
        World<Before::WorkspaceScene> before;
        World<WorkspaceScene> after;
        auto both = [&](auto &&work) {
            work(before);
            work(after);
        };
        for (int i = 0; i < 2; ++i) {
            const RectF box(roll(3) ? 0 : number(-900, 900), roll(3) ? 0 : number(-900, 900), 1 + number(100, 1500), 1 + number(100, 1000));
            const double scale = scales[roll(5)];
            const QPoint offset = roll(3) ? QPoint() : QPoint(roll(30), roll(30));
            both([&](auto &w) {
                w.screens[i].box = box;
                w.screens[i].factor = scale;
                w.screens[i].m_renderOffset = offset;
            });
        }
        const bool plain = roll(2); // without what forbids layers
        for (int step = 0; step < 45; ++step) {
            const int count = before.items.size();
            const auto any = [&] {
                int i;
                do {
                    i = roll(count);
                } while (!before.items[i]);
                return i;
            };
            const int i = any(), j = any();
            const int change = step < 12 ? 0 : roll(plain ? 17 : 21);
            switch (change) {
            case 0: {
                if (count > 25) {
                    break;
                }
                if (plain && roll(6) == 0) {
                    // A video player: a film on black that fills the screen, or a window with round corners.
                    const bool full = roll(2), round = roll(2), inside = roll(3), title = roll(3) == 0;
                    const RectF window = full ? RectF(-1000, -1000, 5000, 4000) : RectF(number(-50, 200), number(-50, 200), 800, 600);
                    const RectF film = inside ? RectF(window.width() / 4, window.height() / 4, window.width() / 2, window.height() / 2) : RectF(QPointF(), window.size());
                    const double radius = 1 + roll(30);
                    const auto start = moment;
                    both([&](auto &w) {
                        moment = start;
                        w.add(0, 0);
                        w.add(3, count);
                        w.add(3, count);
                        w.items[count]->setPosition(window.topLeft());
                        w.items[count]->setSize(window.size());
                        if (round) {
                            roundOff(w.items[count], radius, radius, radius, radius);
                        }
                        w.items[count + 1]->setObjectName(u"black");
                        w.items[count + 1]->setSize(window.size());
                        w.items[count + 2]->setPosition(film.topLeft());
                        w.items[count + 2]->setSize(film.size());
                        for (int n = 1; n < 3; ++n) {
                            auto surface = w.surface(count + n);
                            surface->solid = true;
                            surface->dma = n == 2;
                            surface->m_bufferSourceBox = RectF(0, 0, 1920, 1080);
                            surface->m_bufferSize = QSize(1920, 1080);
                            surface->m_destinationSize = surface->size();
                        }
                        // Smooth enough for a layer of its own.
                        for (int n = 0; n < 130; ++n) {
                            moment += 16ms;
                            w.surface(count + 2)->addDamage(Region(Rect(0, 0, 1920, 1080)));
                        }
                        if (title) {
                            w.add(3, count);
                            w.items[count + 3]->setSize(QSizeF(window.width(), 30));
                            w.surface(count + 3)->solid = false;
                        }
                    });
                    break;
                }
                const int kind = roll(5);
                const QPointF position(number(-200, 900), number(-200, 700));
                const QSizeF size = roll(9) ? QSizeF(number(0, 1200), number(0, 900)) : QSizeF(3000, 2000);
                const bool solid = roll(3), dma = roll(3), black = roll(4) == 0;
                const RectF source = RectF(0, 0, 1 + roll(1000), 1 + roll(1000));
                const QSize buffer(source.width() + roll(2) * roll(100), source.height() + roll(2) * roll(100));
                const auto turned = OutputTransform::Kind(roll(3) ? 0 : roll(8));
                both([&](auto &w) {
                    w.add(kind, i);
                    auto *item = w.items.back();
                    item->setSize(size);
                    item->setPosition(position);
                    if (black) {
                        item->setObjectName(u"black");
                    }
                    if (auto surface = w.surface(count)) {
                        surface->solid = solid;
                        surface->dma = dma;
                        surface->m_bufferSourceBox = source;
                        surface->m_bufferSize = buffer;
                        surface->m_destinationSize = size.isEmpty() ? QSizeF(7, 5) : size;
                        surface->m_surfaceToBufferTransform = turned;
                        surface->m_bufferToSurfaceTransform = OutputTransform(turned).inverted();
                    }
                });
                break;
            }
            case 1:
            case 2: {
                const QPointF position(number(-200, 900), number(-200, 700));
                both([&](auto &w) { w.items[i]->setPosition(position); });
                break;
            }
            case 3: {
                const QSizeF size(number(0, 1200), number(0, 900));
                both([&](auto &w) { w.items[i]->setSize(size); });
                break;
            }
            case 4: {
                const int z = roll(7) - 3;
                both([&](auto &w) { w.items[i]->setZ(z); });
                break;
            }
            case 5: {
                const bool on = roll(3);
                both([&](auto &w) { w.items[i]->setVisible(on); });
                break;
            }
            case 6:
                // The first three belong to the scene, and KWin never returns from a circle.
                if (i > 2 && i != j && !before.items[i]->isAncestorOf(before.items[j]) && !before.scene.stacking_order.contains(before.items[i])) {
                    const bool away = roll(4) == 0;
                    both([&](auto &w) { w.items[i]->setParentItem(away ? nullptr : w.items[j]); });
                }
                break;
            case 7:
            case 8: {
                const bool above = roll(2);
                const auto siblings = before.items[i]->parentItem() ? before.items[i]->parentItem()->childItems() : decltype(before.items){};
                const int other = siblings.isEmpty() || roll(9) == 0 ? j : before.index(siblings[roll(siblings.size())]);
                both([&](auto &w) { above ? w.items[i]->stackAfter(w.items[other]) : w.items[i]->stackBefore(w.items[other]); });
                break;
            }
            case 9:
            case 10: {
                RegionF area(rect(500));
                area += roll(2) ? RegionF(rect(500)) : RegionF();
                const int where = roll(4);
                both([&](auto &w) {
                    auto *item = w.items[i];
                    where == 0 ? item->scheduleSceneRepaint(area) : where == 1 ? item->scheduleRepaint(&w.screens[1], area) : where == 2 ? item->scheduleFrame() : item->scheduleRepaint(area);
                });
                break;
            }
            case 11:
            case 12: {
                Region area(Rect(roll(500), roll(500), 1 + roll(500), 1 + roll(500)));
                const int often = roll(3) ? 1 : 1 + roll(130);
                const auto pause = std::chrono::milliseconds(roll(120)) + std::chrono::nanoseconds(roll(1000));
                const auto start = moment;
                both([&](auto &w) {
                    moment = start;
                    if (auto surface = w.surface(i); surface && surface->scene()) {
                        for (int n = 0; n < often; ++n) {
                            moment += pause;
                            surface->addDamage(area);
                        }
                        moment += pause / 2;
                    }
                });
                break;
            }
            case 13: {
                const int which = roll(3);
                const bool none = roll(2);
                both([&](auto &w) {
                    auto &screen = w.screens[0];
                    (which == 0 ? screen.excluded : which == 1 ? screen.hole : screen.moves) = none ? nullptr : w.items[i];
                });
                break;
            }
            case 14:
                if (i > 2) {
                    both([&](auto &w) { w.remove(i); });
                }
                break;
            case 15: {
                const bool even = roll(3);
                const std::array<double, 4> r{double(roll(9)), double(roll(9)), double(roll(9)), double(roll(9))};
                const double all = roll(30);
                both([&](auto &w) { even ? roundOff(w.items[i], all, all, all, all) : roundOff(w.items[i], r[0], r[1], r[2], r[3]); });
                break;
            }
            case 16:
                both([&](auto &w) { roundOff(w.items[i], 0, 0, 0, 0); });
                break;
            case 17:
            case 18: {
                const double opacity = roll(3) ? 1 : roll(3) ? roll(0.0, 1.0) : 0;
                both([&](auto &w) { w.items[i]->setOpacity(opacity); });
                break;
            }
            case 19: {
                const QTransform by = turn();
                both([&](auto &w) { w.items[i]->setTransform(by); });
                break;
            }
            case 20: {
                const bool more = roll(2);
                both([&](auto &w) { more || !w.items[i]->hasEffects() ? w.items[i]->addEffect() : w.items[i]->removeEffect(); });
                break;
            }
            }
            // Perspective can stretch windows beyond what 32 bits hold. Then KWin redraws too little.
            const auto far = [&](int root) {
                const RectF all = before.items[root]->transform().mapRect(before.items[root]->boundingRect());
                return std::max({-all.left(), -all.top(), all.right(), all.bottom()}) > 4e8;
            };
            if (far(0) || far(1)) {
                ++giant;
                break;
            }
            const RectF r = roll(6) ? rect(700) : RectF();
            const Region part = Region(Rect(roll(300), roll(300), roll(300), roll(300))) + Region(Rect(roll(300), roll(300), roll(300), roll(300)));
            compare(before.look(r, part), after.look(r, part), "tree", change);
            if (step % 5 == 4) {
                std::vector<int> masks;
                for (int n = before.scene.stacking_order.size(); n > 0; --n) {
                    masks.push_back(plain || roll(3) ? 0 : 2 * roll(4));
                }
                both([&](auto &w) {
                    for (size_t n = 0; n < masks.size(); ++n) {
                        w.scene.stacking_order[n]->mask = masks[n];
                    }
                });
                const int mask = roll(12) ? 0 : 16 << roll(2), limit = roll(6);
                effects->blocked = roll(20) == 0;
                s_forceSoftwareCursor = Before::s_forceSoftwareCursor = roll(8) == 0;
                const RenderTarget target{OutputTransform::Kind(roll(8))};
                compare(before.paint(mask, part, target, limit), after.paint(mask, part, target, limit), "painting");
                compare(before.look(r, part), after.look(r, part), "tree after painting");
            }
        }
        // The two cases that differ on purpose. A circle leaves everything as it was.
        auto *parent = new Item(after.items[0]);
        auto *child = new Item(parent);
        parent->setParentItem(child);
        parent->setParentItem(parent);
        check(parent->parentItem() == after.items[0] && child->parentItem() == parent, "circle");
        // The best screen for a surface is where most of its pixels are, then the fastest, then the first.
        std::vector<Facet::Display> displays;
        size_t best = 0;
        std::tuple<qint64, uint> most{};
        parent->setPosition(QPointF(number(-300, 300), number(-300, 300)));
        const RectF place = rect(900);
        for (int n = roll(4); n >= 0; --n) {
            Before::RenderView view{RectF(number(-900, 900), number(-900, 900), number(1, 1500), number(1, 1000)), scales[roll(5)], QPoint(roll(2) * roll(9), 0)};
            if (roll(3) == 0 && !displays.empty()) {
                view.box = displays.back().view.rect;
                view.factor = displays.back().view.scale;
            }
            displays.push_back({{view.box, view.factor, view.m_renderOffset}, uint(roll(3) * 60)});
        }
        best = displays.size();
        for (size_t n = 0; n < displays.size(); ++n) {
            Before::RenderView view{displays[n].view.rect, displays[n].view.scale, displays[n].view.offset};
            RenderView ours{view.box, view.factor, view.m_renderOffset};
            const Rect local = view.mapToDeviceCoordinates(child->mapToView(place, &ours)).rounded() & view.deviceRect();
            const std::tuple mine(qint64(local.width()) * local.height(), displays[n].refresh);
            if (!local.isEmpty() && (best == displays.size() || mine > most)) {
                best = n;
                most = mine;
            }
        }
        check(best == Facet::facet_item_primary(Facet::tree, child, place, displays.data(), displays.size()), "primary view");
        delete child;
        delete parent;
    }
}

static void views(int rounds)
{
    for (int i = 0; i < rounds; ++i) {
        const RectF box = rect(3000);
        const double scale = roll(4) ? 1 + 0.25 * roll(9) : roll(0.3, 4.0);
        const QPoint offset = roll(2) ? QPoint() : QPoint(roll(60) - 20, roll(60) - 20);
        const RenderTarget target{OutputTransform::Kind(roll(8))};
        const RectF r = rect(2500);
        const Rect whole(roll(4000) - 2000, roll(4000) - 2000, roll(3000), roll(3000));
        Region both = Region(whole) + Region(whole.translated(roll(500), roll(500)));
        for (int n = roll(3) ? 0 : roll(12); n > 0; --n) {
            both += Rect(roll(4000) - 2000, roll(4000) - 2000, 1 + roll(300), 1 + roll(40));
        }
        if (!roll(50)) {
            both = Region();
        }
        QList<QSize> sizes;
        for (int n = roll(5); n > 0; --n) {
            sizes.append(roll(4) ? QSize(64 << roll(3), 64 << roll(3)) : QSize(1 + roll(300), 1 + roll(300)));
        }
        const RectF small(number(-50, 50), number(-50, 50), number(0, 200), number(0, 200));
        Before::ItemView one{{box, scale, offset}, sizes};
        ItemView two{{box, scale, offset}, sizes};
        one.m_layer = roll(5) ? &one : nullptr;
        two.m_layer = one.m_layer ? &two : nullptr;
        check(one.calculateViewport(small) == two.calculateViewport(small), "size of a layer");
        auto look = [&](const auto &view, const auto &port) {
            Seen s;
            s.mark("view.deviceRect()))");
            s.add(RectF(view.deviceRect()));
            s.mark("view.mapToDeviceCoordinates(r))");
            s.add(view.mapToDeviceCoordinates(r));
            s.mark("view.mapToDeviceCoordinatesAligned(r)))");
            s.add(RectF(view.mapToDeviceCoordinatesAligned(r)));
            s.mark("view.mapToDeviceCoordinatesAligned(whole)))");
            s.add(RectF(view.mapToDeviceCoordinatesAligned(whole)));
            s.mark("view.mapToDeviceCoordinatesContained(whole)))");
            s.add(RectF(view.mapToDeviceCoordinatesContained(whole)));
            s.mark("view.mapToDeviceCoordinatesAligned(both))");
            s.add(view.mapToDeviceCoordinatesAligned(both));
            s.mark("view.mapToDeviceCoordinatesContained(both))");
            s.add(view.mapToDeviceCoordinatesContained(both));
            s.mark("view.mapFromDeviceCoordinates(r))");
            s.add(view.mapFromDeviceCoordinates(r));
            s.mark("view.mapFromDeviceCoordinatesAligned(whole)))");
            s.add(RectF(view.mapFromDeviceCoordinatesAligned(whole)));
            s.mark("view.mapFromDeviceCoordinatesAligned(both))");
            s.add(view.mapFromDeviceCoordinatesAligned(both));
            const QMatrix4x4 matrix = port.projectionMatrix();
            s.mark("projection");
            s.insert(s.end(), matrix.constData(), matrix.constData() + 16);
            s.mark("port.deviceRect()))");
            s.add(RectF(port.deviceRect()));
            s.mark("port.scaledRenderRect()))");
            s.add(RectF(port.scaledRenderRect()));
            s.mark("port.mapToDeviceCoordinates(r))");
            s.add(port.mapToDeviceCoordinates(r));
            s.mark("port.mapToDeviceCoordinatesAligned(r)))");
            s.add(RectF(port.mapToDeviceCoordinatesAligned(r)));
            s.mark("port.mapToDeviceCoordinatesAligned(whole)))");
            s.add(RectF(port.mapToDeviceCoordinatesAligned(whole)));
            s.mark("port.mapToDeviceCoordinatesAligned(both))");
            s.add(port.mapToDeviceCoordinatesAligned(both));
            s.mark("port.mapFromDeviceCoordinates(r))");
            s.add(port.mapFromDeviceCoordinates(r));
            s.mark("port.mapFromDeviceCoordinatesAligned(whole)))");
            s.add(RectF(port.mapFromDeviceCoordinatesAligned(whole)));
            s.mark("port.mapFromDeviceCoordinatesContained(whole)))");
            s.add(RectF(port.mapFromDeviceCoordinatesContained(whole)));
            s.mark("port.mapFromDeviceCoordinatesAligned(both))");
            s.add(port.mapFromDeviceCoordinatesAligned(both));
            s.mark("port.mapFromDeviceCoordinatesContained(both))");
            s.add(port.mapFromDeviceCoordinatesContained(both));
            s.mark("port.mapToRenderTarget(r))");
            s.add(port.mapToRenderTarget(r));
            s.mark("port.mapToRenderTarget(whole)))");
            s.add(RectF(port.mapToRenderTarget(whole)));
            s.mark("port.mapToRenderTarget(both))");
            s.add(port.mapToRenderTarget(both));
            s.mark("port.mapToRenderTargetTexture(r))");
            s.add(port.mapToRenderTargetTexture(r));
            s.mark("port.mapToRenderTargetTexture(whole)))");
            s.add(RectF(port.mapToRenderTargetTexture(whole)));
            s.mark("port.mapToRenderTargetTexture(both))");
            s.add(port.mapToRenderTargetTexture(both));
            s.mark("points");
            for (const QPointF &p : {port.mapToRenderTarget(r.topLeft()), QPointF(port.mapToRenderTarget(whole.topLeft())), port.mapToRenderTargetTexture(r.topLeft()), QPointF(port.mapToRenderTargetTexture(whole.topLeft()))}) {
                s.insert(s.end(), {p.x(), p.y()});
            }
            return s;
        };
        compare(look(Before::RenderView{box, scale, offset}, Before::RenderViewport(box, scale, target, offset)),
                look(RenderView{box, scale, offset}, RenderViewport(box, scale, target, offset)), "coordinates");
    }
}

static long inside = 0;
static void corners(int rounds)
{
    for (int i = 0; i < rounds; ++i) {
        std::array<double, 4> r;
        for (double &radius : r) {
            radius = roll(3) == 0 ? 0 : roll(20) == 0 ? 1e-13 : roll(20) == 0 ? -number(0, 5) : number(0, 40);
        }
        if (roll(3) == 0) {
            r[3] = r[0]; // the left and the right side
            r[2] = r[1];
        }
        const Before::BorderRadius before(r[0], r[1], r[2], r[3]);
        const BorderRadius after(r[0], r[1], r[2], r[3]);
        const RectF bounds = roll(30) ? RectF(number(-90, 90), number(-90, 90), number(0, 300), number(0, 300)) : RectF();
        // Close to the edges, or somewhere.
        const auto beside = [&](double edge, double radius) { return edge + (roll(3) ? roll(3) * radius : number(-20, 20)); };
        const RectF part = roll(4) ? RectF(QPointF(beside(bounds.left(), r[0]), beside(bounds.top(), 0)), QPointF(beside(bounds.right(), -r[1]), beside(bounds.bottom(), 0))) : rect(200);
        inside += !before.clips(part, bounds);
        check(before.isNull() == after.isNull() && before.clips(part, bounds) == after.clips(part, bounds), "inside of round corners");
        RegionF region = roll(20) ? RegionF(roll(2) ? part : bounds) : RegionF();
        for (int n = roll(3) ? 0 : roll(9); n > 0; --n) {
            region += rect(200);
        }
        const RegionF cut = before.clip(region, bounds), mine = after.clip(region, bounds);
        check(cut == mine && cut.boundingRect() == mine.boundingRect() && std::ranges::equal(cut.rects(), mine.rects()), "cut by round corners");
    }
}

static void windows()
{
    for (int bits = 0; bits < 1 << 12; ++bits) {
        for (int reasons = 0; reasons < 16; ++reasons) {
            Before::Shown before{{bits}};
            Shown after{{bits}};
            for (int n = 0; n < 3; ++n) {
                const int more = n ? roll(16) : reasons;
                before.refVisible(more);
                after.refVisible(more);
                check(before.computeVisibility() == after.computeVisibility(), "visible");
            }
            // Only as often as before, KWin stops otherwise.
            before.unrefVisible(reasons);
            after.unrefVisible(reasons);
            check(before.computeVisibility() == after.computeVisibility(), "visible again");
        }
    }
}

template<typename S>
static std::array<double, 7> time()
{
    World<S> w;
    const RenderTarget target{OutputTransform::Normal};
    for (auto &screen : w.screens) {
        screen.box = RectF(0, 0, 1920, 1080);
        screen.factor = 1.25;
    }
    // Twenty windows with a shadow, a title bar, and an application of three surfaces.
    for (int i = 0; i < 20; ++i) {
        const int window = w.items.size();
        w.add(0, 0);
        w.items.back()->setPosition(QPointF(40 * i, 25 * i));
        for (int part = 0; part < 3; ++part) {
            w.add(2 + part, window);
            w.items.back()->setSize(QSizeF(700, 40 + 400 * part));
        }
        w.surface(window + 2)->solid = true;
        w.add(3, window + 2);
        w.items.back()->setSize(QSizeF(300, 200));
        w.surface(window + 4)->m_bufferSourceBox = RectF(0, 0, 300, 200);
        w.surface(window + 4)->m_bufferSize = QSize(300, 200);
        w.surface(window + 4)->m_destinationSize = QSizeF(300, 200);
    }
    auto *window = w.items[3 + 5 * 10];
    auto *leaf = w.surface(3 + 5 * 10 + 4);
    int x = 0;
    auto forget = [&] {
        for (auto &screen : w.screens) {
            screen.scheduled.clear();
            screen.damage = Region();
        }
    };
    const double move = nanoseconds([&] { window->setPosition(QPointF(++x % 100, 10)); forget(); });
    const double damage = nanoseconds([&] { leaf->scheduleRepaint(RectF(10, 10, 50, 20)); forget(); });
    const double map = nanoseconds([&] { keep(leaf->mapToView(RectF(0, 0, 10, 10), &w.screens[0])); });
    const auto paint = [&] {
        leaf->scheduleRepaint(RectF(10, 10, 50, 20));
        keep(w.paint(0, Region(), target, 3));
        forget();
    };
    const double frame = nanoseconds(paint);
    for (int i = 0; i < 20; ++i) {
        w.items[3 + 5 * i]->setSize(QSizeF(700, 840));
        roundOff(w.items[3 + 5 * i], 12, 12, 12, 12);
    }
    forget();
    const double round = nanoseconds(paint);
    const std::conditional_t<std::is_same_v<S, WorkspaceScene>, RenderViewport, Before::RenderViewport> port(RectF(0, 0, 1920, 1080), 1.25, target, QPoint());
    Region stairs;
    for (int i = 0; i < 10; ++i) {
        stairs += Rect(20 * i, 30 * i, 100, 40);
    }
    const double one = nanoseconds([&] { keep(port.mapFromDeviceCoordinatesAligned(Region(10, 10, 50, 20))); });
    const double many = nanoseconds([&] { keep(port.mapFromDeviceCoordinatesAligned(stairs)); });
    return {move, damage, map, frame, one, many, round};
}

int main()
{
    trees(4000);
    views(200000);
    windows();
    corners(1000000);
    printf("%ld frames, %ld with something to paint, %ld with several layers (%ld in all), %ld giants, 200000 views, 1000000 round corners (%ld times nothing is cut off): %d differ\n", passes, dirtied, layered, planes, giant, inside, differences);
    printTimesHeader();
    const auto before = time<Before::WorkspaceScene>(), after = time<WorkspaceScene>();
    int i = 0;
    for (const char *name : {"move a window", "damage of a surface", "place on the screen", "frame with 20 windows", "region of 1 on the screen", "region of 10 on the screen", "frame with 20 round windows"}) {
        printTimes(name, before[i], after[i]);
        ++i;
    }
    return differences != 0 || !layered;
}
