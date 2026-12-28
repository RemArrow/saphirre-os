// One side of the comparison of requests, behind KWin's own files. See requests.sh.
#define REAL_PICTURES // see requests-cards.h and World::send
#include <sys/eventfd.h>
#include <sys/mman.h>
#include "wayland-common.h"
#ifdef KWin
#define SIDE original
#define NAME "requests-original"
#else
#define SIDE ours
#define NAME "requests-ours"
#include "core/regionbridge.h"
#include "facet/transform.h"
#endif

namespace KWin
{
}
#include "requests-screens.h"
namespace KWin
{

}
#include "requests-cards.h"
namespace KWin
{
struct Tablet;
struct TestPen;
struct Shown;

class World : public Side
{
public:
    World();
    ~World() override;
    void start(int program) override;
    void send(int program, const std::vector<uint32_t> &requests, int files) override;
    std::vector<Object> objects(int program) override;
    void newBuffer(int program, uint32_t id, const Buffer &buffer) override;
    void act(Act what, const double (&numbers)[6]) override;
    std::string look() override;
    uint32_t serial() override { return display->serial(); }
    void heard(QObject *from, int number, void **values) override;
    void sent(const wl_protocol_logger_message *message);

    void active() { current = this; }
    // So that there is always room for more.
    void drain();
    int programOf(wl_client *client);
    void write(const double (&numbers)[6]);
    void assist(const double (&numbers)[6]);
    std::string lookAtField();
    std::string lookAtSurfaces();
    LayerSurfaceV1Interface *panel(double number);
    SurfaceInterface *surface(double program, double id);
    // See requests-input.h and requests-windows.h
    void makeInput();
    bool input(Act what, const double (&numbers)[6]);
    std::string lookAtInput();
    void makeWindows();
    bool window(Act what, const double (&numbers)[6]);
    std::string lookAtWindows();
    void makeOutputs();
    bool output(Act what, const double (&numbers)[6]);
    void makeDesktop();
    bool desktop(Act what, const double (&numbers)[6]);
    std::string lookAtDesktop();
    void makeColors();
    bool color(Act what, const double (&numbers)[6]);
    std::string lookAtColors();

    struct Program
    {
        QPointer<ClientConnection> client; // gone by itself after a mistake
        int socket = -1;
    } running[programs];
    std::unique_ptr<Display> display;
    SeatInterface *seat;
    InputMethodV1Interface *method;
    std::unique_ptr<AbstractDataSource> foreign[2]; // from Xwayland
    TestCard card;
    LinuxDmaBufV1ClientBufferIntegration *cardPictures;
    TestScreens backend;
    OutputDeviceRegistryV2 *registry;
    std::vector<QPointer<LayerSurfaceV1Interface>> panels;
    TabletSeatV2Interface *tablets;
    std::unique_ptr<Tablet> tablet, pad;
    std::vector<std::unique_ptr<TestPen>> pens;
    XdgOutputManagerV1Interface *places;
    OutputOrderV1Interface *order;
    std::unique_ptr<Shown> shown[2];
    bool moved = false;
    int64_t moment = 0;
    std::vector<QPointer<XdgToplevelInterface>> windows;
    std::vector<QPointer<XdgPopupInterface>> popups;
    std::vector<QPointer<XXPipV1Interface>> pips;
    KeyboardShortcutsInhibitManagerV1Interface *inhibitors;
    XdgForeignV2Interface *foreigners;
    XdgDialogWmV1Interface *dialogs;
    PlasmaWindowManagementInterface *tasks;
    PlasmaWindowActivationFeedbackInterface *starting;
    std::vector<std::unique_ptr<PlasmaWindowActivationInterface>> startings;
    PlasmaVirtualDesktopManagementInterface *desktops;
    ServerSideDecorationManagerInterface *decorations;
    ServerSideDecorationPaletteManagerInterface *palettes;
    AppMenuManagerInterface *menus;
    ScreencastV1Interface *recorder;
};
static World *world() { return static_cast<World *>(current); }

static std::string placeOf(wl_resource *resource)
{
    return resource ? std::to_string(world()->programOf(wl_resource_get_client(resource))) + "/" + numberOf(resource) : "nowhere";
}

// As the bridge to Xwayland has them: they belong to no program that Wayland knows.
struct ForeignSource : AbstractDataSource
{
    ForeignSource(const QStringList &types) : types(types) { }
    ~ForeignSource() override { Q_EMIT aboutToBeDestroyed(); }
    QStringList types;
    void requestData(const QString &type, FileDescriptor fd) override { current->told += "Xwayland gives '" + type.toStdString() + "'\n"; }
    void cancel() override { current->told += "Xwayland's is over\n"; }
    QStringList mimeTypes() const override { return types; }
};

static std::string nameOf(QObject *object)
{
    if (const auto surface = dynamic_cast<SurfaceInterface *>(object)) {
        return surface->tearingDown() ? "a surface" : "surface " + placeOf(surface->resource());
    } else if (const auto source = dynamic_cast<DataSourceInterface *>(object)) {
        return "source " + placeOf(source->resource());
    } else if (const auto source = dynamic_cast<DataControlSourceV1Interface *>(object)) {
        return "manager's source " + placeOf(source->d->resource()->handle);
    } else if (const auto source = dynamic_cast<PrimarySelectionSourceV1Interface *>(object)) {
        return "marked source " + placeOf(source->d->resource()->handle);
    } else if (const auto panel = dynamic_cast<LayerSurfaceV1Interface *>(object)) {
        return "panel " + placeOf(panel->d->resource()->handle);
    } else if (const auto window = dynamic_cast<XdgToplevelInterface *>(object)) {
        return "Xdg window " + (window->d->resource() ? placeOf(window->resource()) : "");
    } else if (const auto popup = dynamic_cast<XdgPopupInterface *>(object)) {
        return "Xdg popup " + (popup->d->resource() ? placeOf(popup->d->resource()->handle) : "");
    } else if (const auto pip = dynamic_cast<XXPipV1Interface *>(object)) {
        return "Xdg pip " + (pip->d->resource() ? placeOf(pip->d->resource()->handle) : "");
    } else if (const auto surface = dynamic_cast<XdgSurfaceInterface *>(object)) {
        return "Xdg surface " + (surface->d->resource() ? placeOf(surface->d->resource()->handle) : "");
    } else if (const auto client = dynamic_cast<ClientConnection *>(object)) {
        return "program " + std::to_string(world()->programOf(client->client()));
    } else if (const auto output = dynamic_cast<OutputInterface *>(object)) {
        return output->handle() ? "output " + output->handle()->name().toStdString() : "an output that is gone";
    } else if (const auto buffer = dynamic_cast<TestBuffer *>(object)) {
        return "buffer " + std::to_string(buffer->it.width) + "x" + std::to_string(buffer->it.height);
    }
    return object ? QByteArray(object->metaObject()->className()).split(':').last().toStdString() : "nobody";
}

int World::programOf(wl_client *client)
{
    const auto found = std::ranges::find_if(running, [&](const Program &it) { return it.client && it.client->client() == client; });
    return found == std::end(running) ? -1 : found - running;
}

static QString wordsFor(int number) { return QStringList{QString(), QStringLiteral("a"), QStringLiteral("ä€😀"), QStringLiteral("de_DE"), QStringLiteral("two words")}.value(number % 5); }
// Mostly one with a size. Another one can't tell its size, and one is small and can't get smaller.
static int pictureFile(int number)
{
    static const auto all = [] {
        const std::array files{memfd_create("picture", MFD_CLOEXEC), eventfd(1, EFD_CLOEXEC), memfd_create("sealed", MFD_CLOEXEC | MFD_ALLOW_SEALING)};
        std::vector<uint32_t> colors(25000);
        std::ranges::generate(colors, [color = 1u]() mutable { return color *= 0x9e3779b1; });
        if (write(files[0], colors.data(), 100000) != 100000 || write(files[2], colors.data(), 4096) != 4096 || fcntl(files[2], F_ADD_SEALS, F_SEAL_SHRINK)) {
            abort();
        }
        return files;
    }();
    return all[number];
}

}
#include "requests-input.h"
#include "requests-windows.h"
#include "requests-desktop.h"
#include "requests-outputs.h"
#include "requests-colors.h"
namespace KWin
{

void World::sent(const wl_protocol_logger_message *message)
{
    if (!strcmp(wl_resource_get_class(message->resource), "wl_registry")) {
        if (!strcmp(message->message->name, "global")) {
            globals.push_back({message->arguments[0].u, message->arguments[1].s, int(message->arguments[2].u)});
        }
    } else if (!quiet) {
        told += std::to_string(programOf(wl_resource_get_client(message->resource))) + " hears " + textOf(message);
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
    active();
    display = std::make_unique<Display>();
    new CompositorInterface(display.get(), display.get());
    new SubCompositorInterface(display.get(), display.get());
    new ViewporterInterface(display.get(), display.get());
    new XdgShellInterface(display.get(), display.get());
    seat = new SeatInterface(display.get(), QStringLiteral("seat"), display.get());
    seat->setHasPointer(true), seat->setHasKeyboard(true), seat->setHasTouch(true);
    new DataDeviceManagerInterface(display.get(), display.get());
    new PrimarySelectionDeviceManagerV1Interface(display.get(), display.get());
    new DataControlDeviceManagerV1Interface(display.get(), display.get());
    new XdgToplevelDragManagerV1Interface(display.get(), display.get());
    // As in input.cpp and dnd.cpp, only without asking whether it was that button.
    QObject::connect(seat, &SeatInterface::dragRequested, display.get(), [this](AbstractDataSource *source, SurfaceInterface *origin, quint32 serial, DragAndDropIcon *icon) {
        if (!seat->startPointerDrag(source, origin, QPointF(5, 5), {}, serial, icon) && source) {
            source->dndCancelled();
        }
    });
    new TextInputManagerV2Interface(display.get(), display.get());
    new TextInputManagerV3Interface(display.get(), display.get());
    method = new InputMethodV1Interface(display.get(), display.get());
    new InputPanelV1Interface(display.get(), display.get());
    new PointerConstraintsV1Interface(display.get(), display.get());
    QObject::connect(new LayerShellV1Interface(display.get(), display.get()), &LayerShellV1Interface::surfaceCreated, display.get(), [this](LayerSurfaceV1Interface *panel) { panels.push_back(panel); });
    kwinApp()->screens = &backend;
    new OutputManagementV2Interface(display.get(), display.get());
    registry = new OutputDeviceRegistryV2(display.get(), display.get());
    new PresentationTime(display.get(), display.get());
    GpuManager::s_self = std::make_unique<GpuManager>();
    for (dev_t number = 1; number <= 3; ++number) {
        GpuManager::s_self->devices.push_back(std::make_unique<RenderDevice>(number));
    }
    cardPictures = new LinuxDmaBufV1ClientBufferIntegration(display.get());
    cardPictures->setRenderBackend(&card);
    cardPictures->setSupportedFormatsWithModifiers(tranches(4, false));
    makeInput(), makeWindows(), makeDesktop(), makeColors(), makeOutputs();
    // Whoever hears that something has changed may look at everything right then.
    const auto third = seat->textInputV3();
    const auto look = [this] { told += quiet ? "" : lookAtField(); };
    QObject::connect(third, &TextInputV3Interface::contentTypeChanged, display.get(), look);
    QObject::connect(third, &TextInputV3Interface::cursorRectangleChanged, display.get(), look);
    QObject::connect(third, &TextInputV3Interface::surroundingTextChanged, display.get(), look);
    QObject::connect(third, &TextInputV3Interface::availableActionsChanged, display.get(), look);
    QObject::connect(third, &TextInputV3Interface::stateCommitted, display.get(), look);
    QObject::connect(third, &TextInputV3Interface::enabledChanged, display.get(), look);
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
    startings.clear();
    for (auto &source : foreign) {
        source.reset();
    }
    for (const Program &it : running) {
        if (it.client) {
            it.client->destroy();
        }
        close(it.socket);
    }
    for (auto &it : shown) {
        it.reset();
    }
    display.reset();
    current = nullptr;
}

void World::start(int program)
{
    active();
    auto &[client, socket] = running[program];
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
    drain();
}

void World::drain()
{
    if (backend.numbers || moved) {
        QCoreApplication::processEvents(); // they say that this was all only after everything else
    }
    display->flush();
    char answers[4096];
    for (const Program &it : running) {
        while (it.socket >= 0 && read(it.socket, answers, sizeof(answers)) > 0) { }
    }
}

void World::send(int program, const std::vector<uint32_t> &requests, int files)
{
    active();
    iovec data{const_cast<uint32_t *>(requests.data()), requests.size() * 4};
    msghdr message{.msg_iov = &data, .msg_iovlen = 1};
    alignas(cmsghdr) char space[CMSG_SPACE(28 * sizeof(int))] = {};
    const int file = pictureFile(requests.size() % 16 == 3 ? 1 : requests.size() % 16 == 11 ? 2 : 0);
    if (files) {
        message.msg_control = space, message.msg_controllen = CMSG_SPACE(files * sizeof(int));
        cmsghdr *header = CMSG_FIRSTHDR(&message);
        header->cmsg_level = SOL_SOCKET, header->cmsg_type = SCM_RIGHTS, header->cmsg_len = CMSG_LEN(files * sizeof(int));
        std::fill_n(reinterpret_cast<int *>(CMSG_DATA(header)), files, file);
    }
    if (sendmsg(running[program].socket, &message, 0) != ssize_t(data.iov_len)) {
        abort();
    }
    display->dispatchEvents();
    drain();
}

std::vector<Object> World::objects(int program)
{
    std::vector<Object> all;
    if (const auto &client = running[program].client) {
        wl_client_for_each_resource(client->client(), [](wl_resource *resource, void *data) {
            // Without its surface, the original writes to where that was, or reads through a null pointer.
            const auto lost = [&]<typename... Part>(std::type_identity<Part>...) {
                return ([&] { const auto part = resource_cast<Part *>(resource); return part && !part->surface; }() || ...);
            };
            if (lost(std::type_identity<LayerSurfaceV1InterfacePrivate>(), std::type_identity<XdgSurfaceInterfacePrivate>(), std::type_identity<XdgToplevelInterfacePrivate>(), std::type_identity<XdgPopupInterfacePrivate>())) {
                return WL_ITERATOR_CONTINUE;
            }
            static_cast<std::vector<Object> *>(data)->push_back({wl_resource_get_id(resource), wl_resource_get_class(resource), wl_resource_get_version(resource)});
            return WL_ITERATOR_CONTINUE;
        }, &all);
    }
    return all;
}

void World::newBuffer(int program, uint32_t id, const Buffer &it)
{
    active();
    auto buffer = new TestBuffer;
    buffer->it = it;
    buffer->attributes.format = it.format;
    buffer->attributes.width = it.width, buffer->attributes.height = it.height;
    buffer->resource = wl_resource_create(running[program].client->client(), &wl_buffer_interface, 1, id);
    // As a GraphicsBuffer, which is what comes out of get() in the end.
    wl_resource_set_implementation(buffer->resource, &ShmClientBuffer::implementation, static_cast<GraphicsBuffer *>(buffer), [](wl_resource *resource) {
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

SurfaceInterface *World::surface(double program, double id)
{
    const auto &client = running[int(program)].client;
    return id && client ? SurfaceInterface::get(wl_client_get_object(client->client(), id)) : nullptr;
}

void World::act(Act what, const double (&n)[6])
{
    active();
    switch (what) {
    case Focus: seat->setFocusedKeyboardSurface(surface(n[0], n[1]), QList<quint32>{30, 31, 32}.mid(0, int(n[2]))); break;
    case Point: {
        const auto target = surface(n[0], n[1]);
        target ? seat->notifyPointerEnter(target, QPointF(n[2], n[3]), QPointF()) : seat->notifyPointerLeave();
        break;
    }
    case Click: seat->notifyPointerButton(uint32_t(BTN_LEFT + n[0]), n[1] ? PointerButtonState::Pressed : PointerButtonState::Released); break;
    // Only while there is something to drag, as in the compositor
    case DragTo:
        if (seat->isDrag()) {
            seat->setDragTarget(nullptr, surface(n[0], n[1]), QPointF(n[2], n[3]), {});
        }
        break;
    case DragMotion:
        if (seat->isDrag()) {
            seat->notifyDragMotion(QPointF(n[0], n[1]));
        }
        break;
    case DragEnd: seat->endDrag(); break;
    case DragCancel: seat->cancelDrag(); break;
    case DragKeys:
        if (const auto source = seat->dragSource()) {
            source->setKeyboardModifiers(Qt::KeyboardModifiers(int(n[0]) << 25)); // shift and control
            if (n[1] >= 0) {
                source->setExclusiveAction(DnDAction(int(n[1])));
            }
        }
        break;
    case XwaylandCopies: {
        auto &place = foreign[n[0] != 0];
        auto next = std::make_unique<ForeignSource>(QStringList{QStringLiteral("text/plain"), QStringLiteral("STRING")}.mid(0, int(n[1])));
        n[0] ? seat->setSelection(next.get(), display->nextSerial()) : seat->setPrimarySelection(next.get(), display->nextSerial());
        place = std::move(next);
        break;
    }
    case XwaylandLeaves: foreign[n[0] != 0].reset(); break;
    case Write: write(n); break;
    case Assist: assist(n); break;
    case Scale:
        if (const auto &client = running[int(n[0])].client) {
            client->setScaleOverride(n[1]);
        }
        break;
    case Present:
        if (const auto it = surface(n[0], n[1])) {
            OutputFrame frame(nullptr, std::chrono::nanoseconds(int64_t(n[3])));
            if (const auto feedback = it->presentationFeedback()) {
                feedback->presented(&frame, std::chrono::nanoseconds(int64_t(n[2])), PresentationMode(int(n[4]) & 3), int(n[4]) & 4 ? PresentationFeedbackFlags(PresentationFeedbackFlag::ZeroCopy) : PresentationFeedbackFlags());
            }
        }
        break;
    case Formats: cardPictures->setSupportedFormatsWithModifiers(tranches(n[0], false)); break;
    case Scanout:
        if (const auto it = surface(n[0], n[1]); it && it->dmabufFeedbackV1()) {
            it->dmabufFeedbackV1()->setScanoutTranches(n[2] < 0 ? QList<LinuxDmaBufV1Feedback::Tranche>() : tranches(n[2], true));
        }
        break;
    case Cards:
        cardPictures->setRenderBackend(n[0] < 0 ? nullptr : &card);
        card.takes = n[0] < 0 ? 0 : uint32_t(n[0]);
        break;
    case ScreenComes:
        if (backend.screens.size() < 3) {
            backend.screens.push_back(std::make_unique<TestScreen>(++backend.numbers));
            const auto screen = backend.screens.back().get();
            registry->offer(screen);
            Q_EMIT backend.outputAdded(screen);
        }
        break;
    case ScreenGoes:
        if (const size_t which = n[0]; which < backend.screens.size()) {
            const auto screen = std::move(backend.screens[which]);
            backend.screens.erase(backend.screens.begin() + which);
            registry->withdraw(screen.get());
            Q_EMIT backend.outputRemoved(screen.get());
        }
        break;
    case ScreenChanges:
        if (const size_t which = n[0]; which < backend.screens.size()) {
            backend.screens[which]->change(n[1], n[2], n[3], n[4]);
        }
        break;
    case Refuse: backend.answer = n[0]; break;
    case Hold:
        if (const auto held = surface(n[0], n[1])) {
            held->setPointerLocked(n[2]), held->setPointerConfined(n[2]);
        }
        break;
    case Late:
        if (const auto it = surface(n[0], n[1])) {
            SurfaceInterfacePrivate::get(it)->pending->requestedTiming = std::chrono::steady_clock::now() + std::chrono::hours(1);
        }
        break;
    case Now:
        if (const auto it = surface(n[0], n[1]); it && it->firstTransaction()) {
            it->firstTransaction()->tryApply(std::chrono::steady_clock::now() + std::chrono::hours(2));
        }
        break;
    case Configure:
        if (const auto it = panel(n[0])) {
            it->sendConfigure(QSizeF(n[1], n[2]));
        }
        break;
    case Close:
        if (const auto it = panel(n[0])) {
            it->sendClosed();
        }
        break;
    default: input(what, n) || window(what, n) || desktop(what, n) || color(what, n) || output(what, n);
    }
    drain();
}

LayerSurfaceV1Interface *World::panel(double number)
{
    std::erase_if(panels, [](const auto &panel) { return !panel || !panel->surface(); });
    return panels.empty() ? nullptr : panels[int(number) % panels.size()].data();
}

static std::string textOf(const std::optional<RegionF> &region)
{
    std::string text = region ? "[" : "none";
    if (region) {
        for (const RectF &it : region->rects()) {
            text += numberOf(it.left()) + " " + numberOf(it.top()) + " " + numberOf(it.right()) + " " + numberOf(it.bottom()) + ", ";
        }
        text += "]";
    }
    return text;
}

std::string World::lookAtSurfaces()
{
    std::string text;
    for (int i = 0; i < programs; ++i) {
        for (const Object &object : objects(i)) {
            const auto it = strcmp(object.kind, "wl_surface") ? nullptr : surface(i, object.id);
            if (!it || (!it->confinedPointerRegion() && !it->lockedPointerRegion() && !it->confinedPointer() && !it->lockedPointer() && !it->lockedPointerHint())) {
                continue;
            }
            text += nameOf(it) + " holds " + textOf(it->lockedPointerRegion()) + " " + textOf(it->confinedPointerRegion());
            if (const auto hint = it->lockedPointerHint()) {
                text += " at " + numberOf(hint->x()) + " " + numberOf(hint->y());
            }
            if (const auto lock = it->lockedPointer()) {
                text += " locked " + numberOf(lock->isLocked()) + " " + numberOf(int(lock->lifeTime()));
            }
            if (const auto lock = it->confinedPointer()) {
                text += " confined " + numberOf(lock->isConfined()) + " " + numberOf(int(lock->lifeTime()));
            }
            text += "\n";
        }
    }
    panel(0);
    for (const auto &it : panels) {
        const QMarginsF margins = it->margins();
        text += "panel of " + nameOf(it->surface()) + " " + it->scope().toStdString() + ": " + numberOf(it->isCommitted()) + " anchor " + numberOf(it->anchor().toInt()) + " size " + numberOf(it->desiredSize().width()) + " "
            + numberOf(it->desiredSize().height()) + " layer " + numberOf(it->layer()) + " focus " + numberOf(it->acceptsFocus()) + " margins " + numberOf(margins.left()) + " " + numberOf(margins.top()) + " "
            + numberOf(margins.right()) + " " + numberOf(margins.bottom()) + " zone " + numberOf(it->exclusiveZone()) + " at " + numberOf(int(it->exclusiveEdge())) + " on " + nameOf(it->output()) + "\n";
    }
    return text;
}

void World::write(const double (&n)[6])
{
    const auto second = seat->textInputV2();
    const auto third = seat->textInputV3();
    const int a = n[1], b = n[2], c = n[3];
    switch (int(n[0])) {
    case 0: second->preEdit(wordsFor(a), wordsFor(b)); break;
    case 1: second->preEditStyling(a, b, c); break;
    case 2: second->commitString(wordsFor(a)); break;
    case 3: second->keysymPressed(a, b); break;
    case 4: second->keysymReleased(a, b); break;
    case 5: second->deleteSurroundingText(a, b); break;
    case 6: second->setCursorPosition(a, b); break;
    case 7: second->setTextDirection(Qt::LayoutDirection(uint32_t(a) % 3)); break;
    case 8: second->setPreEditCursor(a); break;
    case 9: second->setInputPanelState(a % 2, RectF(0, b, 100.5, c)); break;
    case 10: second->setLanguage(wordsFor(a)); break;
    case 11: second->setModifiersMap(wordsFor(a).toUtf8()); break;
    case 12: case 13: third->sendPreEditString(wordsFor(a), b % 5, c % 5); break;
    case 14: third->sendPreEditHint(a, b, TextInputV3Interface::PreeditHint(c)); break;
    case 15: third->commitString(wordsFor(a)); break;
    case 16: case 17: third->done(); break;
    case 18: third->setLanguage(wordsFor(a)); break;
    case 19: third->performAction(TextInputV3Interface::Action(a)); break;
    case 20: third->deleteSurroundingText(a, b); break;
    }
}

void World::assist(const double (&n)[6])
{
    const auto context = method->context();
    const auto grab = context ? context->keyboardGrab() : nullptr;
    const int a = n[1], b = n[2], c = n[3];
    if (!context || n[0] < 1) {
        context && a % 3 ? method->sendDeactivate() : method->sendActivate();
        return;
    }
    switch (int(n[0])) {
    case 1: context->sendCommitState(a); break;
    case 2: case 3: context->sendContentType(TextInputContentHints::fromInt(a & 0x1fff), TextInputContentPurpose(uint32_t(b) % 14)); break;
    case 4: context->sendInvokeAction(a, b); break;
    case 5: context->sendPreferredLanguage(wordsFor(a)); break;
    case 6: context->sendReset(); break;
    case 7: context->sendSurroundingText(wordsFor(a), b, c); break;
    case 8: case 9:
        if (grab) {
            grab->sendKey(a, b, c, KeyboardKeyState(uint32_t(a) % 3));
        }
        break;
    case 10:
        if (grab) {
            grab->sendModifiers(a, b, c, a, b);
        }
        break;
    case 11:
        if (grab) {
            grab->sendRepeatInfo(a % 3, b);
        }
        break;
    }
}

std::string World::lookAtField()
{
    std::string text;
    const auto look = [&](const auto *it) {
        const RectF at = it->cursorRectangle();
        text += "field: " + numberOf(it->isEnabled()) + " of " + nameOf(it->surface()) + ", hints " + numberOf(it->contentHints().toInt()) + " purpose " + numberOf(int(it->contentPurpose())) + " text '"
            + it->surroundingText().toStdString() + "' " + numberOf(it->surroundingTextCursorPosition()) + " " + numberOf(it->surroundingTextSelectionAnchor())
            + " cursor " + numberOf(at.left()) + " " + numberOf(at.top()) + " " + numberOf(at.right()) + " " + numberOf(at.bottom()) + "\n";
    };
    look(seat->textInputV2()), look(seat->textInputV3());
    std::set<uint32_t> actions;
    for (const auto action : seat->textInputV3()->availableActions()) {
        actions.insert(uint32_t(action));
    }
    for (const uint32_t action : actions) {
        text += "action " + std::to_string(action) + "\n";
    }
    text += "language '" + seat->textInputV2()->preferredLanguage().toStdString() + "', shows the keyboard " + numberOf(seat->textInputV3()->implicitShowPanelRequired()) + "\n";
    return text;
}

std::string World::look()
{
    active();
    std::string text;
    const auto note = [&](const char *what, const auto &value) { text += std::string(what) + " " + value + "\n"; };
    const auto d = SeatInterfacePrivate::get(seat);
    note("clipboard", nameOf(seat->selection())), note("marked", nameOf(seat->primarySelection()));
    note("offers", std::to_string(d->globalDataDevice.selectionOffers.size()) + " " + std::to_string(d->globalDataDevice.primarySelectionOffers.size()));
    note("drag", numberOf(seat->isDragPointer()) + " of " + nameOf(seat->dragSource()) + " over " + nameOf(seat->dragSurface()));
    if (const auto source = seat->dragSource()) {
        note("accepted", numberOf(source->isAccepted()) + " to do " + numberOf(int(source->selectedDndAction())) + " of " + numberOf(source->supportedDragAndDropActions().toInt()));
    }
    return text + lookAtField() + lookAtSurfaces() + lookAtInput() + lookAtWindows() + lookAtDesktop() + lookAtColors();
}

}

std::unique_ptr<Side> SIDE() { return std::make_unique<KWin::World>(); }
