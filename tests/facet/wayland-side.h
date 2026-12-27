// One side of the Wayland comparison, behind KWin's own files. See wayland.sh.
#include "wayland-common.h"
#ifdef KWin
#define SIDE original
#else
#define SIDE ours
#include "core/regionbridge.h"
#include "facet/transform.h"
#endif

namespace KWin
{
#include "output.inc"

bool ColorRepresentationSurfaceV1::maybeEmitProtocolErrors() { return false; }
OutputInterface *OutputInterface::get(wl_resource *) { return nullptr; } // no request here names one

class World : public Side
{
public:
    World();
    ~World() override;
    void start() override;
    void send(const std::vector<uint32_t> &requests) override;
    void newBuffer(uint32_t id, const Buffer &buffer) override;
    void setProgramScale(double scale) override { active(), client->setScaleOverride(scale); }
    void setSurfaceScale(uint32_t surface, double scale) override;
    void setColors(uint32_t surface, bool matrix, bool space) override;
    void configure(uint32_t window, double width, double height, uint32_t states) override;
    void allow(uint32_t window, double width, double height, uint32_t capabilities) override;
    void input(const Input &input) override;
    void lookWindow(uint32_t window, double x, double y, double width, double height, std::vector<Note> &notes) override;
    uint32_t offer() override;
    void lookSeat(std::vector<Note> &notes) override;
    void look(uint32_t surface, double x, double y, std::vector<Note> &notes) override;

    void active() { current = this; }
    void drain();
    SurfaceInterface *surface(uint32_t id) { return SurfaceInterface::get(wl_client_get_object(client->client(), id)); }
    void sent(const wl_protocol_logger_message *message);
    void heard(QObject *from, int number, void **values) override;

    std::unique_ptr<Display> display;
    QPointer<ClientConnection> client; // gone by itself after a mistake
    int socket = -1;
    SeatInterface *seat;
    QPointer<DataSourceInterface> source;
};

static uint32_t idOf(SurfaceInterface *surface) { return surface ? surface->id() : 0; }
static uint32_t idOf(SubSurfaceInterface *child) { return child ? idOf(child->surface()) : 0; }

static std::string nameOf(QObject *object)
{
    if (const auto surface = dynamic_cast<SurfaceInterface *>(object)) {
        return surface->tearingDown() ? "a surface" : "surface " + std::to_string(surface->id());
    } else if (const auto child = dynamic_cast<SubSurfaceInterface *>(object)) {
        return "child " + (child->surface() ? std::to_string(child->surface()->id()) : "of nobody");
    } else if (const auto buffer = dynamic_cast<TestBuffer *>(object)) {
        return "buffer " + std::to_string(buffer->it.width) + "x" + std::to_string(buffer->it.height);
    }
    return object ? QByteArray(object->metaObject()->className()).split(':').last().toStdString() : "nobody";
}

void World::sent(const wl_protocol_logger_message *message)
{
    if (!quiet) {
        told += textOf(message);
    }
}

void World::heard(QObject *from, int number, void **values)
{
    if (!quiet) {
        told += textOf(from, number, values, nameOf);
    }
}

World::World()
{
    display = std::make_unique<Display>();
    new CompositorInterface(display.get(), display.get());
    new SubCompositorInterface(display.get(), display.get());
    new ViewporterInterface(display.get(), display.get());
    new XdgShellInterface(display.get(), display.get());
    new XXPipShellV1Interface(display.get(), display.get());
    seat = new SeatInterface(display.get(), QStringLiteral("seat"), display.get());
    seat->setHasPointer(true), seat->setHasKeyboard(true), seat->setHasTouch(true);
    const auto exchange = new DataDeviceManagerInterface(display.get(), display.get());
    QObject::connect(exchange, &DataDeviceManagerInterface::dataSourceCreated, display.get(), [this](DataSourceInterface *made) { source = made; });
    wl_display_add_protocol_logger(*display, [](void *data, wl_protocol_logger_type type, const wl_protocol_logger_message *message) {
        if (type == WL_PROTOCOL_LOGGER_EVENT) {
            static_cast<World *>(data)->sent(message);
        }
    }, this);
}

World::~World()
{
    active();
    quiet = true;
    close(socket);
    current = nullptr;
}

void World::start()
{
    active();
    seat->cancelDrag();
    seat->notifyTouchCancel();
    // No button stays pressed, or a new client would start with it.
    for (uint32_t code = BTN_LEFT; code < BTN_LEFT + 16; ++code) {
        seat->notifyPointerButton(code, PointerButtonState::Released);
    }
    if (client) {
        client->destroy();
    }
    if (socket >= 0) {
        close(socket);
    }
    int ends[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0, ends)) {
        abort();
    }
    client = display->createClient(ends[0]);
    socket = ends[1];
}

// So that there is always room for more.
void World::drain()
{
    display->flush();
    char answers[4096];
    while (read(socket, answers, sizeof(answers)) > 0) { }
}

void World::send(const std::vector<uint32_t> &requests)
{
    active();
    const size_t size = requests.size() * 4;
    if (write(socket, requests.data(), size) != ssize_t(size)) {
        abort();
    }
    // The end of a client with a mistake is up to start().
    display->dispatchEvents();
    drain();
}

void World::newBuffer(uint32_t id, const Buffer &it)
{
    active();
    auto buffer = new TestBuffer;
    buffer->it = it;
    buffer->attributes.format = it.format;
    buffer->attributes.width = it.width, buffer->attributes.height = it.height;
    buffer->resource = wl_resource_create(client->client(), &wl_buffer_interface, 1, id);
    // As a GraphicsBuffer, which is what comes out of get() in the end.
    wl_resource_set_implementation(buffer->resource, &bufferRequests, static_cast<GraphicsBuffer *>(buffer), [](wl_resource *resource) {
        const auto buffer = static_cast<TestBuffer *>(static_cast<GraphicsBuffer *>(wl_resource_get_user_data(resource)));
        buffer->resource = nullptr;
        buffer->drop();
    });
    QObject::connect(buffer, &GraphicsBuffer::released, buffer, [buffer]() {
        if (buffer->resource) {
            wl_buffer_send_release(buffer->resource);
        }
    });
}

void World::setSurfaceScale(uint32_t id, double scale)
{
    const auto it = SurfaceInterfacePrivate::get(surface(id));
    it->clientToCompositorScale = scale;
    it->compositorToClientScale = 1 / scale;
}

void World::setColors(uint32_t id, bool matrix, bool space)
{
    static char somebody[64];
    const auto it = SurfaceInterfacePrivate::get(surface(id));
    it->colorRepresentation = matrix ? reinterpret_cast<ColorRepresentationSurfaceV1 *>(somebody) : nullptr;
    it->colorSurface = space ? reinterpret_cast<ColorSurfaceV1 *>(somebody) : nullptr;
}

void World::configure(uint32_t id, double width, double height, uint32_t states)
{
    active();
    const auto window = XdgSurfaceInterface::get(wl_client_get_object(client->client(), id));
    if (window->toplevel()) {
        window->toplevel()->sendConfigure({width, height}, XdgToplevelInterface::States::fromInt(states));
    } else if (window->popup()) {
        window->popup()->sendConfigure(RectF(states, 7.5, width, height));
    } else if (const auto pip = XdgSurfaceInterfacePrivate::get(window)->pip) {
        pip->sendConfigureSize({width, height});
    }
    drain();
}

void World::allow(uint32_t id, double width, double height, uint32_t capabilities)
{
    active();
    if (const auto window = XdgSurfaceInterface::get(wl_client_get_object(client->client(), id))->toplevel()) {
        window->sendConfigureBounds({width, height});
        window->sendWmCapabilities(XdgToplevelInterface::Capabilities::fromInt(capabilities));
    }
}

void World::lookWindow(uint32_t id, double x, double y, double width, double height, std::vector<Note> &notes)
{
    active();
    const auto note = [&](const char *what, double value) { notes.push_back({what, id, value}); };
    const auto rect = [&](const char *what, const RectF &r) { note(what, r.left()), note(what, r.top()), note(what, r.right()), note(what, r.bottom()); };
    const auto window = XdgSurfaceInterface::get(wl_client_get_object(client->client(), id));
    rect("window geometry", window->windowGeometry());
    note("configured", window->isConfigured());
    if (const auto toplevel = window->toplevel()) {
        note("title", toplevel->title().size()), note("program", toplevel->appId().size());
        note("minimum", toplevel->minimumSize().width()), note("minimum", toplevel->minimumSize().height());
        note("maximum", toplevel->maximumSize().width()), note("maximum", toplevel->maximumSize().height());
        note("parent", idOf(toplevel->parentXdgToplevel() ? toplevel->parentXdgToplevel()->surface() : nullptr));
    }
    if (const auto popup = window->popup()) {
        const XdgPositioner positioner = popup->positioner();
        note("reactive", positioner.isReactive()), note("popup width", positioner.size().width()), note("popup height", positioner.size().height());
        const auto data = positioner.d.constData();
        note("anchor", data->anchorEdges.toInt()), note("gravity", data->gravityEdges.toInt());
        note("slide", data->slideConstraintAdjustments.toInt()), note("flip", data->flipConstraintAdjustments.toInt()), note("resize", data->resizeConstraintAdjustments.toInt());
        rect("popup", positioner.placement(RectF(x, y, width, height)));
        note("popup of", idOf(popup->parentSurface()));
    }
    if (const auto pip = XdgSurfaceInterfacePrivate::get(window)->pip) {
        note("program", pip->applicationId().size());
    }
}

void World::input(const Input &it)
{
    active();
    const QPointF at(it.x, it.y);
    SurfaceInterface *target = it.surface ? surface(it.surface) : nullptr;
    switch (it.kind) {
    case Input::Enter: seat->notifyPointerEnter(target, at, QPointF(it.a, it.b)); break;
    case Input::Leave: seat->notifyPointerLeave(); break;
    case Input::Motion: seat->notifyPointerMotion(at); break;
    case Input::Warp: seat->notifyPointerWarp(at); break;
    case Input::Button: seat->notifyPointerButton(uint32_t(it.a), it.on ? PointerButtonState::Pressed : PointerButtonState::Released); break;
    case Input::QtButton: seat->notifyPointerButton(Qt::MouseButton(it.a), it.on ? PointerButtonState::Pressed : PointerButtonState::Released); break;
    case Input::Axis: seat->notifyPointerAxis(it.b & 1 ? Qt::Vertical : Qt::Horizontal, it.x, it.a, PointerAxisSource(it.c), it.on); break;
    case Input::Frame: seat->notifyPointerFrame(); break;
    case Input::Time: seat->setTimestamp(std::chrono::milliseconds(it.a)); break;
    case Input::Focus: seat->setFocusedKeyboardSurface(target, {uint32_t(it.a), uint32_t(it.b)}); break;
    case Input::Key: seat->notifyKeyboardKey(it.a, KeyboardKeyState(it.b), display->nextSerial()); break;
    case Input::Modifiers: seat->notifyKeyboardModifiers(it.a, it.b, it.c, it.on); break;
    case Input::Down: seat->notifyTouchDown(target, QPointF(it.b, it.c), it.a, at); break;
    case Input::Move: seat->notifyTouchMotion(it.a, at); break;
    case Input::Up: seat->notifyTouchUp(it.a); break;
    case Input::TouchFrame: seat->notifyTouchFrame(); break;
    case Input::Cancel: seat->notifyTouchCancel(); break;
    case Input::Drag:
        if (it.b == 2) {
            seat->startTouchDrag(it.on ? source.get() : nullptr, target, at, {}, it.a);
        } else {
            seat->startPointerDrag(it.on ? source.get() : nullptr, target, at, {}, seat->pointerButtonSerial(uint32_t(it.a)));
        }
        break;
    // Only while there is something to drag, as in the compositor
    case Input::Target:
        if (seat->isDrag()) {
            seat->setDragTarget(nullptr, target, at, {});
        }
        break;
    case Input::DragMotion:
        if (seat->isDrag()) {
            seat->notifyDragMotion(at);
        }
        break;
    case Input::Wish:
        if (source) {
            source->setKeyboardModifiers(Qt::KeyboardModifiers(it.a << 25)); // shift and control
            if (it.b >= 0) {
                source->setExclusiveAction(DnDAction(it.b));
            }
        }
        break;
    case Input::CancelDrag: seat->cancelDrag(); break;
    }
    drain();
}

uint32_t World::offer()
{
    for (const auto device : SeatInterfacePrivate::get(seat)->dataDevices) {
        if (const auto offer = DataDeviceInterfacePrivate::get(device)->drag.offer) {
            return wl_resource_get_id(offer->resource());
        }
    }
    return 0;
}

void World::lookSeat(std::vector<Note> &notes)
{
    active();
    const auto note = [&](const char *what, uint32_t id, double value) { notes.push_back({what, id, value}); };
    for (uint32_t code = BTN_LEFT; code < BTN_LEFT + 17; ++code) {
        const uint32_t serial = seat->pointerButtonSerial(code);
        note("serial of a button", code, serial), note("pressed", code, seat->isPointerButtonPressed(code));
        note("grab", code, seat->hasImplicitPointerGrab(serial)), note("grab before", code, seat->hasImplicitPointerGrab(serial - 1));
    }
    for (int bit = 0; bit < 32; ++bit) {
        note("serial of a button of Qt", bit, seat->pointerButtonSerial(Qt::MouseButton(1u << bit)));
    }
    note("no button of Qt", 0, seat->pointerButtonSerial(Qt::NoButton)), note("two buttons of Qt", 0, seat->pointerButtonSerial(Qt::MouseButton(3)));
    note("pointer is on", 0, idOf(seat->focusedPointerSurface())), note("pointer is heard by", 0, idOf(seat->pointer()->focusedSurface()));
    note("keyboard is on", 0, idOf(seat->focusedKeyboardSurface()));
    note("drag", 0, seat->isDragPointer() + 2 * seat->isDragTouch()), note("drag is on", 0, idOf(seat->dragSurface()));
    note("touched", 0, seat->isTouchSequence());
}

void World::look(uint32_t id, double x, double y, std::vector<Note> &notes)
{
    active();
    SurfaceInterface *it = surface(id);
    const auto note = [&](const char *what, double value) { notes.push_back({what, id, value}); };
    const auto rect = [&](const char *what, const auto &r) { note(what, r.left()), note(what, r.top()), note(what, r.right()), note(what, r.bottom()); };
    const auto region = [&](const char *what, const auto &all) {
        rect(what, all.boundingRect());
        for (const auto &r : all.rects()) {
            rect(what, r);
        }
    };
    note("width", it->size().width()), note("height", it->size().height());
    rect("part of the buffer", it->bufferSourceBox());
    region("damage", it->bufferDamage());
    region("input", it->input());
    region("opaque", it->opaque());
    note("shown", it->isMapped());
    rect("all together", it->boundingRect());
    note("offset", it->offset().x()), note("offset", it->offset().y());
    note("buffer", it->buffer() ? it->buffer()->size().width() : -1);
    for (SubSurfaceInterface *child : it->below()) {
        note("below", idOf(child));
    }
    for (SubSurfaceInterface *child : it->above()) {
        note("above", idOf(child));
    }
    if (const auto child = it->subSurface()) {
        note("x", child->position().x()), note("y", child->position().y());
        note("synchronized", child->isSynchronized());
    }
    const auto &colors = it->colorDescription();
    note("matrix", int(colors->yuvCoefficients())), note("range", int(colors->range()));
    note("curve", colors->transferFunction().type);
    const auto pending = SurfaceInterfacePrivate::get(it)->pending.get();
    for (SubSurfaceInterface *child : pending->subsurface.below) {
        note("soon below", idOf(child));
    }
    for (SubSurfaceInterface *child : pending->subsurface.above) {
        note("soon above", idOf(child));
    }
    note("waiting", pending->committed.toInt());
    note("found", idOf(it->surfaceAt({x, y}))), note("input found", idOf(it->inputSurfaceAt({x, y})));
    const auto [target, at] = it->mapToInputSurface({x, y});
    note("input goes to", idOf(target)), note("input at", at.x()), note("input at", at.y());
}

}

std::unique_ptr<Side> SIDE() { return std::make_unique<KWin::World>(); }
