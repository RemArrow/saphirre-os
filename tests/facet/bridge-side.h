// Drives one side of the comparison: KWin's original code between X and Wayland, or ours. See bridge.cpp.
#include "bridge-world.h"
#include "bridge.h"

#include <QProcess>
#include <fcntl.h>
#include <poll.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#define private public
#define protected public
#include SIDE_CLIPBOARD
#ifdef SIDE_PRIMARY
#include SIDE_PRIMARY
#endif
#include SIDE_DATABRIDGE
#include SIDE_DATASOURCE
#include SIDE_DND
#include SIDE_DRAG
#include SIDE_DROPHANDLER
#undef protected
#undef private
#include SIDE_AUTHORITY
#include SIDE_SOCKET
#include <QTemporaryFile>

namespace KWin
{

// A Wayland program that offers something.
struct WaylandSource : AbstractDataSource
{
    QStringList types;
    DnDActions actions;
    ~WaylandSource() override { Q_EMIT aboutToBeDestroyed(); }
    void accept(const QString &type) override { did("accept", type); }
    void requestData(const QString &type, FileDescriptor fd) override
    {
        did("wanted", type);
        asked.push_back(std::move(fd));
    }
    void cancel() override { did("cancel"); }
    QStringList mimeTypes() const override { return types; }
    DnDActions supportedDragAndDropActions() const override { return actions; }
    void dndFinished() override { did("source finished"); }
    void dndCancelled() override { did("source cancelled"), AbstractDataSource::dndCancelled(); }
    void dndAction(DnDAction action) override { did("source action", int(action)); }
    static inline std::vector<FileDescriptor> asked;
};

// The keys, cut out of xwayland.cpp.
enum class KeyboardKeyState { Released, Pressed, Repeated };
enum class InputFilterOrder { XWayland };
struct KeyboardKeyEvent
{
    KeyboardKeyState state;
    Qt::Key key;
    quint32 nativeScanCode;
    Qt::KeyboardModifiers modifiers;
    uint32_t serial;
};
struct PointerButtonEvent
{
    int state;
    Qt::MouseButton button;
    quint32 nativeButton;
};
struct InputEventFilter
{
    InputEventFilter(InputFilterOrder) {}
    virtual ~InputEventFilter() = default;
    virtual bool keyboardKey(KeyboardKeyEvent *event) = 0;
    virtual bool pointerButton(PointerButtonEvent *event) = 0;
};
struct Xkb
{
    struct State
    {
        quint32 depressed, latched, locked;
    } state;
    quint32 layout;
    State modifierState() const { return state; }
    quint32 currentLayout() const { return layout; }
};
struct Input
{
    Xkb theXkb;
    Input *keyboard() { return this; }
    Xkb *xkb() { return &theXkb; }
};
inline Input theInput;
inline Input *input() { return &theInput; }
enum XwaylandEavesdropsMode { None, NonCharacterKeys, AllKeysWithModifier, All };
// The order in which a set has its keys is different in every process.
inline QList<quint32> sorted(const QSet<quint32> &keys)
{
    QList<quint32> list = keys.values();
    std::ranges::sort(list);
    return list;
}
#include SIDE_FILTER

namespace Xcb
{
#include SIDE_NAMES
}

// What happens after a crash, cut out of xwaylandlauncher.cpp.
enum class XwaylandCrashPolicy { Stop, Restart };
struct Options
{
    XwaylandCrashPolicy policy;
    int most;
    XwaylandCrashPolicy xwaylandCrashPolicy() const { return policy; }
    int xwaylandMaxCrashCount() const { return most; }
};
inline Options theOptions;
inline Options *options = &theOptions;
struct XwaylandLauncher
{
    std::unique_ptr<QTimer> m_resetCrashCountTimer = std::make_unique<QTimer>();
    int m_crashCount = 0;
    void stop() { did("stop"); }
    void disable() { did("disable"); }
    void handleXwaylandFinished(int exitCode, QProcess::ExitStatus exitStatus);
};
#include SIDE_CRASH

struct Driver : ::Side
{
    std::unique_ptr<World> world;
    std::unique_ptr<Xwl::DataBridge> bridge;
    std::vector<std::unique_ptr<WaylandSource>> sources;
    std::vector<int> readers;
    SurfaceInterface surfaces[WINDOWS];
    std::vector<std::unique_ptr<Window>> windows;
    bool dragging = false;
    int over = 0; // the window that something from Wayland was dragged over last
    XwaylandInputFilter *filter = nullptr;
    XwaylandLauncher launcher;

    SeatInterface *seat() { return &world->server.theSeat; }
    Window *window(int number) { return number % (WINDOWS + 1) == WINDOWS ? nullptr : windows[number % (WINDOWS + 1)].get(); }
    static xcb_atom_t selection(int number) { return number == 0 ? atoms->clipboard : number == 1 ? atoms->primary : atoms->xdnd_selection; }
    static xcb_window_t own(int number) { return number == 0 ? 0x500 : number == 1 ? 0x502 : 0x501; }

    void begin(double scale) override
    {
        theWorld = (world = std::make_unique<World>()).get();
        Xcb::scale = scale;
        for (int i = 0; i < WINDOWS; ++i) {
            surfaces[i].of = i < XWINDOWS ? world->server.xWaylandConnection() : reinterpret_cast<ClientConnection *>(16);
            if (i < XWINDOWS) {
                auto x = std::make_unique<X11Window>();
                x->id = FIRST + i;
                world->workspace.clients.push_back(x.get());
                windows.push_back(std::move(x));
            } else {
                windows.push_back(std::make_unique<Window>());
            }
            windows[i]->its = &surfaces[i];
        }
        bridge = std::make_unique<Xwl::DataBridge>();
        seat()->handler = bridge->dnd()->dropHandler();
    }

    void send(auto event)
    {
        union {
            xcb_generic_event_t generic;
            decltype(event) special;
        } it{};
        it.special = event;
        did("handled", bridge->dispatchEvent(&it.generic));
    }

    WaylandSource *offer(const Action &action)
    {
        sources.push_back(std::make_unique<WaylandSource>());
        sources.back()->types = action.types;
        sources.back()->actions = DnDActions::fromInt(action.numbers[2] % 8);
        return sources.back().get();
    }

    Xwl::XwlDataSource *fromX(int which)
    {
        return qobject_cast<Xwl::XwlDataSource *>(which == 2 ? seat()->drag : seat()->selections[which]);
    }

    // How many drags from X programs wait for something. A new drag deletes the source of the last one from X, and the original
    // still uses it if that drag waits for its program.
    size_t xWaits() const
    {
        return [](const auto &old) -> size_t {
            if constexpr (requires { old.isEmpty(); }) {
                // Those from Wayland are never over in the original, but do nothing any more
                return std::ranges::count_if(old, [](const auto *drag) { return qobject_cast<const Xwl::XToWlDrag *>(drag) != nullptr; });
            } else {
                return old.size();
            }
        }(bridge->dnd()->m_oldDrags);
    }

    void act(const Action &action) override
    {
        const auto &n = action.numbers;
        switch (action.kind) {
        case Action::Activate:
            world->workspace.active = n[1] % 4 ? windows[n[0] % XWINDOWS].get() : window(n[0]);
            Q_EMIT world->workspace.windowActivated(world->workspace.active);
            break;
        case Action::Select:
            seat()->select(n[0] % 2, n[1] % 6 ? offer(action) : nullptr, world->server.theDisplay.nextSerial());
            break;
        case Action::Owned: {
            // Dragging has its own action
            const int which = n[0] % 2;
            send(xcb_xfixes_selection_notify_event_t{.response_type = 90, .window = n[1] % 20 ? own(which) : own(1 - which), .owner = n[2] % 4 == 3 ? own(which) : n[2] % 4 ? FIRST + n[2] % 4 : 0, .selection = selection(which), .timestamp = xcb_timestamp_t(n[3])});
            break;
        }
        case Action::Ask: {
            const xcb_atom_t targets[] = {atoms->targets, atoms->timestamp, atoms->delete_atom, atoms->multiple, atoms->utf8_string, atoms->text, atoms->uri_list, 5000, 5001, 5002, 5001, 0};
            const int which = n[0] % 3;
            xcb_atom_t target = targets[n[4] % 12];
            // Mostly something that there is
            if (const AbstractDataSource *source = which == 2 ? seat()->drag : seat()->selections[which]; source && n[4] / 12 % 4) {
                if (const QStringList types = source->mimeTypes(); !types.isEmpty()) {
                    target = Xcb::atomFor(types[n[4] / 48 % types.size()]);
                }
            }
            send(xcb_selection_request_event_t{.response_type = XCB_SELECTION_REQUEST, .time = xcb_timestamp_t(n[3]), .owner = own(n[1] % 20 ? which : 0), .requestor = FIRST + n[2] % XWINDOWS, .selection = selection(which), .target = target, .property = xcb_atom_t(6000 + n[5] % 3)});
            break;
        }
        case Action::Answer: {
            if (server.questions.empty()) {
                break;
            }
            const size_t at = n[0] % server.questions.size();
            const XQuestion question = server.questions[at];
            if (n[1] % 10) {
                server.questions.erase(server.questions.begin() + at);
            }
            const bool list = question.target == atoms->targets && n[2] % 10;
            QByteArray value = action.data;
            if (list) {
                value.truncate((value.size() + n[4]) % 9 * 4);
                for (xcb_atom_t &atom : std::span(reinterpret_cast<xcb_atom_t *>(value.data()), value.size() / 4)) {
                    atom = atom % 3 ? atoms->utf8_string + atom / 3 % 5 : atom % 4 ? 5000 + atom / 12 % 3 : atoms->targets + atom / 12 % 5;
                }
            }
            if (n[3] % 12) {
                server.properties[{question.window, atoms->wl_selection}] = {list ? XCB_ATOM_ATOM : n[4] % 3 ? question.target : atoms->incr, list ? 32 : 8, value};
            }
            send(xcb_selection_notify_event_t{.response_type = XCB_SELECTION_NOTIFY, .time = n[5] % 8 ? question.time : 7, .requestor = question.window, .selection = question.selection, .target = question.target, .property = n[3] % 12 == 1 ? 0 : atoms->wl_selection});
            break;
        }
        case Action::Changed: {
            // Parts for a window of ours, or a part of ours that a program takes
            const bool ours = n[0] % 2;
            if (ours && server.windows.empty()) {
                break;
            }
            xcb_window_t to = ours ? server.windows[n[2] % 6 ? server.windows.size() - 1 - n[1] % 2 : n[1] % server.windows.size()].first : FIRST + n[1] % XWINDOWS;
            xcb_atom_t atom = ours ? atoms->wl_selection : 6000 + n[2] % 3;
            if (!ours) {
                std::vector<std::pair<xcb_window_t, xcb_atom_t>> there;
                for (const auto &[name, property] : server.properties) {
                    if (name.second >= 6000) {
                        there.push_back(name);
                    }
                }
                if (!there.empty()) {
                    std::tie(to, atom) = there[n[4] % there.size()];
                }
            }
            if (ours) {
                // Most programs wait until we have taken the last part
                if (server.properties.contains({to, atom}) && n[3] % 16) {
                    break;
                }
                server.properties[{to, atom}] = {atoms->utf8_string, 8, n[4] % 4 ? action.data : QByteArray()};
            } else if (!server.properties.erase({to, atom}) && n[3] % 8) {
                break;
            }
            send(xcb_property_notify_event_t{.response_type = XCB_PROPERTY_NOTIFY, .window = to, .atom = atom, .state = uint8_t(ours ? XCB_PROPERTY_NEW_VALUE : XCB_PROPERTY_DELETE)});
            break;
        }
        case Action::Ready: {
            for (int i = 0; i < 1 + n[0] % 3; ++i) {
                std::vector<FakeNotifier *> ready;
                for (FakeNotifier *notifier : FakeNotifier::all) {
                    pollfd it{notifier->fd, short(notifier->type == FakeNotifier::Read ? POLLIN : POLLOUT), 0};
                    if (notifier->enabled && poll(&it, 1, 0) == 1) {
                        ready.push_back(notifier);
                    }
                }
                did("ready", ready.size(), FakeNotifier::all.size());
                if (!ready.empty()) {
                    FakeNotifier *notifier = ready[n[1 + i] % ready.size()];
                    Q_EMIT notifier->activated(notifier->fd);
                }
            }
            break;
        }
        case Action::Produce:
            if (!WaylandSource::asked.empty()) {
                const size_t at = n[0] % WaylandSource::asked.size();
                if (n[1] % 5 == 0) {
                    WaylandSource::asked.erase(WaylandSource::asked.begin() + at);
                } else {
                    // Without waiting, the way programs do it that are not to be stopped
                    const int fd = WaylandSource::asked[at].get();
                    fcntl(fd, F_SETFL, O_NONBLOCK);
                    did("produced", ::write(fd, action.data.constData(), action.data.size()));
                }
            }
            break;
        case Action::Fetch:
            if (auto *source = fromX(fromX(n[0] % 3) ? n[0] % 3 : fromX(0) ? 0 : fromX(1) ? 1 : 2); source && !source->mimeTypes().isEmpty()) {
                int fds[2];
                Q_ASSERT(pipe2(fds, O_CLOEXEC | O_NONBLOCK) == 0);
                readers.push_back(fds[0]);
                source->requestData(n[1] % 10 ? source->mimeTypes()[n[2] % source->mimeTypes().size()] : QString(), FileDescriptor(fds[1]));
            }
            break;
        case Action::Consume:
            if (!readers.empty()) {
                const size_t at = n[0] % readers.size();
                QByteArray data(n[1] % 4 ? 200000 : 1 + n[2] % 5000, Qt::Uninitialized);
                const ssize_t length = ::read(readers[at], data.data(), data.size());
                did("read", length, length > 0 ? qHashBits(data.constData(), length) >> 12 : 0);
                if (length == 0 || n[3] % 12 == 0) {
                    ::close(readers[at]);
                    readers.erase(readers.begin() + at);
                }
            }
            break;
        case Action::Time:
            if (std::vector<FakeTimer *> running = FakeTimer::all; std::erase_if(running, [](FakeTimer *timer) { return !timer->time; }), !running.empty()) {
                QPointer<FakeTimer> timer(running[n[0] % running.size()]);
                did("time", timer->time, running.size());
                Q_EMIT timer->timeout();
                if (timer && timer->once) {
                    delete timer.data();
                }
            }
            break;
        case Action::StartDrag:
            if (!dragging && !xWaits()) {
                dragging = true;
                seat()->drag = offer(action);
                did("offers", action.types.join(u'|'));
                Q_EMIT seat()->dragStarted();
            }
            break;
        case Action::Over:
            if (dragging && !fromX(2)) {
                Window *window = this->window(n[0]);
                over = n[0] % (WINDOWS + 1);
                seat()->place = QPointF(action.x, action.y);
                seat()->handler->updateDragTarget(window ? window->surface() : nullptr, seat()->place, 0);
            }
            break;
        case Action::Move:
            if (dragging && !fromX(2)) {
                seat()->place = QPointF(action.x, action.y);
                seat()->handler->motion(seat()->place);
            }
            break;
        case Action::Drop:
            if (dragging && !fromX(2)) {
                seat()->handler->drop();
            }
            break;
        case Action::EndDrag:
            endDrag(n[0]);
            break;
        case Action::Status: {
            const xcb_atom_t wishes[] = {0, atoms->xdnd_action_copy, atoms->xdnd_action_move, atoms->xdnd_action_ask, 77};
            xcb_client_message_event_t event{.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = own(2), .type = n[0] % 3 ? atoms->xdnd_status : n[0] % 9 ? atoms->xdnd_finished : atoms->targets};
            event.data.data32[0] = n[1] % 5 ? FIRST + over : n[1] % 25 ? FIRST + n[1] % XWINDOWS : 5;
            event.data.data32[1] = n[2] % 5 ? 1 : 2;
            event.data.data32[4] = wishes[n[3] % 5];
            send(event);
            break;
        }
        case Action::StartXDrag:
            if (!dragging && xWaits()) {
                break;
            }
            seat()->pressed = n[0] % 10, seat()->focus = n[1] % 10 ? &surfaces[n[1] % 10 % 4] : nullptr;
            seat()->place = QPointF(action.x, action.y);
            connectDrag();
            send(xcb_xfixes_selection_notify_event_t{.response_type = 90, .window = own(2), .owner = n[2] % 10 || fromX(2) ? FIRST + n[2] % XWINDOWS : 0, .selection = selection(2), .timestamp = xcb_timestamp_t(n[3])});
            dragging = seat()->drag;
            break;
        case Action::DragTo:
            if (dragging) {
                seat()->pointerDrag = n[1] % 20;
                did("filtered", bridge->dnd()->dragMoveFilter(n[2] % 2 ? windows[XWINDOWS + n[0] % 2].get() : window(n[0]), QPointF(action.x, action.y)));
            }
            break;
        case Action::Message: {
            const xcb_atom_t kinds[] = {atoms->xdnd_enter, atoms->xdnd_position, atoms->xdnd_drop, atoms->xdnd_leave, atoms->xdnd_status};
            const xcb_atom_t wishes[] = {atoms->xdnd_action_copy, atoms->xdnd_action_move, atoms->xdnd_action_ask, 0, 77};
            // The first three windows are those of the selections. A program may still write to one that is hidden again.
            if (server.windows.size() < 4) {
                break;
            }
            const xcb_window_t to = server.windows[n[1] % 3 ? server.windows.size() - 1 : 3 + n[1] % (server.windows.size() - 3)].first;
            const int kind = n[0] % 10;
            xcb_client_message_event_t event{.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = to, .type = kinds[kind < 4 ? 0 : kind < 8 ? 1 : n[2] % 3 + 2]};
            uint32_t *data = event.data.data32;
            data[0] = FIRST + n[3] % XWINDOWS;
            if (event.type == atoms->xdnd_enter) {
                data[1] = uint32_t(n[4] % 7) << 24 | (n[4] / 7 % 3 == 0);
                std::ranges::copy(std::array<uint32_t, 3>{atoms->utf8_string + n[5] % 5, n[5] / 5 % 2 ? 5000u : 0, n[5] / 10 % 2 ? 5001u : 0}, data + 2);
                if (n[4] % 5) {
                    const uint32_t list[] = {atoms->utf8_string, 5002, atoms->uri_list, 0, 5001};
                    server.properties[{data[0], atoms->xdnd_type_list}] = {xcb_atom_t(n[5] % 15 ? XCB_ATOM_ATOM : 9), 32, QByteArray(reinterpret_cast<const char *>(list), 4 * (n[5] % 6 ? n[5] % 6 : 5))};
                }
            } else {
                data[2] = n[4], data[3] = n[5];
                if (event.type == atoms->xdnd_position) {
                    data[4] = wishes[n[2] % 5];
                }
            }
            send(event);
            break;
        }
        case Action::Source:
            if (auto *source = fromX(2)) {
                switch (n[0] % 2) {
                case 0:
                    source->accept(n[1] % 3 ? QStringLiteral("a") : QString());
                    break;
                case 1:
                    source->dndAction(DnDAction(1 << n[1] % 4 >> 1));
                    break;
                }
            } else if (!waiting.empty()) {
                if (Xwl::XwlDataSource *source = waiting.back()) {
                    did("done"), source->dndFinished();
                }
                waiting.pop_back();
            }
            break;
        case Action::Offer:
            if (auto *source = dynamic_cast<WaylandSource *>(seat()->drag)) {
                source->actions = DnDActions::fromInt(n[0] % 8);
                Q_EMIT source->supportedDragAndDropActionsChanged();
            }
            break;
        case Action::Forget:
            if (!sources.empty()) {
                const size_t at = n[0] % sources.size();
                const bool isDragged = sources[at].get() == seat()->drag;
                if (isDragged) {
                    // What the seat does when the source of a drag goes away
                    seat()->handler->updateDragTarget(nullptr, QPointF(), 0);
                }
                sources.erase(sources.begin() + at);
                if (isDragged) {
                    seat()->drag = nullptr, dragging = false;
                    Q_EMIT seat()->dragEnded();
                }
            }
            break;
        default:
            break;
        }
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        did("now", FakeNotifier::all.size(), FakeTimer::all.size(), server.windows.size(), xWaits());
    }

    std::vector<QPointer<Xwl::XwlDataSource>> waiting; // for the program that got something from X
    void connectDrag()
    {
        // The source is new, so there is nothing to hear before the seat has it
        QObject::disconnect(heard);
        heard = QObject::connect(seat(), &SeatInterface::dragStarted, seat(), [this] {
            if (auto *source = fromX(2)) {
                QObject::connect(source, &AbstractDataSource::exclusiveActionChanged, source, [source] { did("exclusive", int(*source->exclusiveAction())); });
                QObject::connect(source, &AbstractDataSource::supportedDragAndDropActionsChanged, source, [source] { did("supported", source->supportedDragAndDropActions().toInt()); });
                did("supported", source->supportedDragAndDropActions().toInt());
            }
        });
    }
    QMetaObject::Connection heard;

    // The same steps as SeatInterface::endDrag and cancelDrag
    void endDrag(int how)
    {
        if (!dragging) {
            return;
        }
        dragging = false;
        AbstractDataSource *source = seat()->drag;
        if (auto *x = fromX(2)) {
            did("types", x->mimeTypes().join(u'|')), did("accepted", x->isAccepted(), int(x->selectedDndAction()));
            waiting.push_back(x);
        } else if (how % 4) {
            seat()->handler->drop();
        }
        if (source) {
            if (how % 4) {
                source->dropPerformed();
            }
            if (how % 4 < 2) {
                source->dndCancelled();
            }
        }
        if (!fromX(2)) {
            seat()->handler->updateDragTarget(nullptr, QPointF(), 0);
        }
        seat()->drag = nullptr;
        Q_EMIT seat()->dragEnded();
    }

    void end() override
    {
        endDrag(0);
        // The original forgets them
        [](const auto &old) {
            if constexpr (requires { old.isEmpty(); }) {
                qDeleteAll(old);
            }
        }(std::exchange(bridge->dnd()->m_oldDrags, {}));
        bridge.reset();
        sources.clear(), waiting.clear(), WaylandSource::asked.clear();
        for (int fd : readers) {
            char data[70000];
            ssize_t length;
            while ((length = ::read(fd, data, sizeof(data))) > 0) {
                did("rest", length, qHashBits(data, length) >> 12);
            }
            ::close(fd);
        }
        readers.clear(), windows.clear();
        delete std::exchange(filter, nullptr);
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        // Only this makes Qt forget what it has sent, and otherwise everything becomes slower and slower
        QCoreApplication::sendPostedEvents();
        world.reset();
    }

    void mode(int mode, bool mouse) override
    {
        if (!filter) {
            filter = new XwaylandInputFilter;
        }
        filter->setMode(XwaylandEavesdropsMode(mode), mouse);
    }
    SurfaceInterface *focus(int number) { return number % 4 == 3 ? nullptr : &surfaces[number % 4 + 1]; }
    void key(quint32 key, quint32 code, int state, int modifiers, const std::array<quint32, 4> &held, int number) override
    {
        KeyboardInterface &keyboard = seat()->theKeyboard;
        if (keyboard.focus != focus(number)) {
            Q_EMIT seat()->focusedKeyboardSurfaceAboutToChange(focus(number));
            keyboard.focus = focus(number);
        }
        theInput.theXkb = {{held[0], held[1], held[2]}, held[3]};
        world->server.runs = code % 50;
        KeyboardKeyEvent event{KeyboardKeyState(state), Qt::Key(key), code, Qt::KeyboardModifiers::fromInt(modifiers), key};
        did("handled", filter->keyboardKey(&event));
        world->server.runs = true;
    }
    void button(int button, int number) override
    {
        seat()->thePointer.focus = focus(number);
        PointerButtonEvent event{button % 2, Qt::MouseButton(1 << button % 8), quint32(button)};
        did("handled", filter->pointerButton(&event));
    }
    void crash(int policy, int most) override
    {
        if (policy == 2) {
            launcher.m_crashCount = 0;
            return;
        }
        theOptions = {XwaylandCrashPolicy(policy), most};
        launcher.handleXwaylandFinished(1, QProcess::CrashExit);
        did("crashes", launcher.m_crashCount, launcher.m_resetCrashCountTimer->time);
        launcher.m_resetCrashCountTimer->time = 0;
    }
    QStringList types(xcb_atom_t atom) override { return Xcb::atomToMimeTypes(atom); }
    xcb_atom_t atom(const QString &type) override { return Xcb::mimeTypeToAtom(type); }

#ifdef SIDE_PRIMARY
    QString mistakes() override { return QString(); }
#else
    void start()
    {
        ::server = {};
        const uint32_t version = 5;
        server.properties[{FIRST + 1, atoms->xdnd_aware}] = {XCB_ATOM_ATOM, 32, QByteArray(reinterpret_cast<const char *>(&version), 4)};
        begin(1);
        deeds.clear();
    }
    static size_t count(std::string_view what) { return std::ranges::count(deeds, what, &Deed::what); }
    void go(Action::Kind kind, std::array<int, 6> numbers = {}, const QByteArray &data = {}) { act({kind, numbers, 10, 20, {"image/png"}, data}); }
    xcb_window_t proxy() const { return server.windows.back().first; }
    void tell(xcb_atom_t type, std::array<uint32_t, 5> numbers)
    {
        xcb_client_message_event_t event{.response_type = XCB_CLIENT_MESSAGE, .format = 32, .window = proxy(), .type = type};
        std::ranges::copy(numbers, event.data.data32);
        send(event);
    }
    void destroy(xcb_window_t window) { send(xcb_destroy_notify_event_t{.response_type = XCB_DESTROY_NOTIFY, .event = window, .window = window}); }
    void dragFromX()
    {
        start();
        go(Action::StartXDrag, {1, 1, 1, 5});
        go(Action::DragTo, {0, 1, 1});
    }

    QString mistakes() override
    {
        const auto visits = [this] { return bridge->dnd()->dropHandler()->m_visits.size(); };
        for (bool dropped : {true, false}) {
            // The window that something was dropped on vanishes. The source hears that nobody takes it any more.
            start();
            go(Action::StartDrag, {0, 0, 1}), go(Action::Over, {1});
            WaylandSource *source = sources.back().get();
            if (dropped) {
                go(Action::Drop);
            }
            destroy(FIRST + 2);
            if (visits() != 1) {
                return "another window vanished";
            }
            destroy(FIRST + 1);
            if (visits() || source->isDndCancelled() != dropped || count("accept") != !dropped) {
                return "a window vanished";
            }
            go(Action::Move), go(Action::Drop);
            end();
        }
        {
            // KWin has forgotten the window, but the drag still has to leave it
            start();
            go(Action::StartDrag, {0, 0, 1}), go(Action::Over, {1});
            world->workspace.clients.erase(world->workspace.clients.begin() + 1);
            windows[1] = std::make_unique<Window>();
            go(Action::Move), go(Action::Status, {1, 1, 1, 1});
            deeds.clear();
            go(Action::Over, {5});
            if (count("send") != 1 || visits()) {
                return "a forgotten window";
            }
            end();
        }
        {
            // The Wayland window is gone before the X program says that it entered
            dragFromX();
            windows[XWINDOWS].reset(), windows[XWINDOWS + 1].reset();
            tell(atoms->xdnd_enter, {FIRST + 1, 5 << 24, atoms->text});
            tell(atoms->xdnd_position, {FIRST + 1, 0, 0, 5, atoms->xdnd_action_copy});
            if (count("drag target") || count("send") != 1) {
                return "a Wayland window vanished";
            }
            go(Action::DragTo, {5, 1, 0});
            if (count("drag target") != 1) {
                return "a drag that leaves nothing";
            }
            end();
        }
        for (bool early : {true, false}) {
            // A program that is dragging crashes, before or after the drag is cancelled
            const auto crash = [this] { send(xcb_xfixes_selection_notify_event_t{.response_type = 90, .window = own(2), .owner = 0, .selection = selection(2), .timestamp = 6}); };
            dragFromX();
            if (early) {
                crash();
            }
            endDrag(0);
            if (xWaits() == early) {
                return "a drag that is over";
            }
            if (!early) {
                crash();
            }
            if (xWaits() || server.windows.size() != 3) {
                return "a crashed program";
            }
            end();
        }
        {
            // Types that are no atoms
            for (int format : {8, 16}) {
                dragFromX();
                server.properties[{FIRST + 1, atoms->xdnd_type_list}] = {XCB_ATOM_ATOM, format, QByteArray(400, 'a')};
                tell(atoms->xdnd_enter, {FIRST + 1, 5 << 24 | 1});
                if (!fromX(2)->mimeTypes().isEmpty()) {
                    return "types that are none";
                }
                end();
            }
        }
        {
            // A program writes and writes, and the X window takes nothing. So nobody reads any more, and the time is up soon.
            start();
            go(Action::Activate, {1}), go(Action::Select, {0, 1});
            go(Action::Owned, {0, 1, 3, 100}), go(Action::Ask, {0, 1, 1, 100, 8, 0});
            const QByteArray part(63 * 1024, 'a');
            size_t written = 0;
            for (int i = 0; i < 400; ++i) {
                deeds.clear();
                go(Action::Produce, {0, 1}, part), go(Action::Ready);
                const auto deed = std::ranges::find(deeds, std::string_view("produced"), &Deed::what);
                written += deed == deeds.end() ? 0 : std::max(std::bit_cast<double>(deed->numbers[0]), 0.);
            }
            if (written < 250 * part.size() || written > 260 * part.size() || FakeNotifier::all.size() != 1) {
                return QStringLiteral("a window that takes nothing, %1 bytes").arg(written);
            }
            // It takes one part, so there is space again
            go(Action::Changed, {0, 1, 0, 0});
            if (FakeNotifier::all.empty() || !(*FakeNotifier::all.begin())->enabled) {
                return "a transfer that does not go on";
            }
            go(Action::Ready);
            go(Action::Produce, {0, 1}, part), go(Action::Ready);
            go(Action::Time), go(Action::Time);
            if (!FakeNotifier::all.empty()) {
                return "a transfer without an end";
            }
            end();
        }
        // An X program sends something long in parts, and the Wayland program does not read for a while
        const auto longFromX = [this] {
            start();
            go(Action::Activate, {1}), go(Action::Owned, {0, 1, 1, 100});
            go(Action::Answer, {0, 1, 1, 2, 1, 1}, QByteArray("\1\0\0\0", 4).repeated(8)), go(Action::Fetch, {0, 1, 0});
            go(Action::Answer, {0, 1, 1, 2, 0, 1}, QByteArray(4, 0));
        };
        const auto send = [this](const QByteArray &part) { go(Action::Changed, {1, 0, 1, 1, !part.isEmpty()}, part); };
        const auto read = [this](QByteArray &to) {
            QByteArray data(65536, Qt::Uninitialized);
            const ssize_t length = ::read(readers.back(), data.data(), data.size());
            to += data.first(std::max<ssize_t>(length, 0));
            return length;
        };
        for (int size : {65536, 100000, 200000}) {
            longFromX();
            QByteArray sent, got;
            bool waited = false;
            for (char letter = 'a'; letter < 'g'; ++letter) {
                const QByteArray part(size, letter);
                sent += part;
                send(part);
                while (!FakeNotifier::all.empty()) {
                    waited = true;
                    go(Action::Time), go(Action::Time), go(Action::Time);
                    read(got), go(Action::Ready);
                }
            }
            send({});
            ssize_t last;
            while ((last = read(got)) > 0) { }
            if (!waited || last != 0 || got != sent) {
                return QStringLiteral("a slow reader, %1 of %2 bytes in parts of %3").arg(got.size()).arg(sent.size()).arg(size);
            }
            end();
        }
        {
            // It is gone, so nobody waits for it
            longFromX();
            send(QByteArray(200000, 'a'));
            ::close(readers.back()), readers.pop_back();
            go(Action::Ready);
            if (!FakeNotifier::all.empty()) {
                return "a reader that is gone";
            }
            end();
        }
        {
            // The X program does not send the next part
            longFromX();
            send(QByteArray(100, 'a'));
            go(Action::Time), go(Action::Time);
            QByteArray got;
            if (read(got) != 100 || read(got) != 0) {
                return "an X program that stops";
            }
            end();
        }
        return QString();
    }
#endif

    void files(const QList<int> &displays, int closing) override
    {
        QRandomGenerator::system()->state = displays.size();
        QTemporaryFile file;
        did("authority", AUTHORITY(displays, &file));
        file.seek(0);
        did("authority", QString::fromLatin1(file.readAll().toHex()));

        XwaylandSocket socket(closing % 2 ? XwaylandSocket::OperationMode::CloseFdsOnExec : XwaylandSocket::OperationMode::TransferFdsOnExec);
        did("display", socket.display(), socket.isValid());
        for (int fd : socket.fileDescriptors()) {
            sockaddr_un address{};
            socklen_t size = sizeof(address);
            getsockname(fd, reinterpret_cast<sockaddr *>(&address), &size);
            int listens = 0;
            socklen_t length = sizeof(listens);
            getsockopt(fd, SOL_SOCKET, SO_ACCEPTCONN, &listens, &length);
            did("socket", fcntl(fd, F_GETFD), size, listens), did("socket", QString::fromLatin1(QByteArray(address.sun_path, size - 2).toHex()));
        }
        QFile lock(QStringLiteral("x/.X%1-lock").arg(socket.display()));
        if (lock.open(QFile::ReadOnly)) {
            did("lock", QString::fromLatin1(lock.readAll()));
        }
    }
};

}

std::unique_ptr<Side> MAKE_SIDE() { return std::make_unique<KWin::Driver>(); }
