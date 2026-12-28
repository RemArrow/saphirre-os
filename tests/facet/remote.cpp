// Compares KWin's original remote input with ours, in both directions: other programs that control the desktop, and those
// that take the mouse and the keyboard over when the pointer is pushed across the edge. Programs come, ask for devices,
// press keys and vanish, screens and keymaps change, and all of it happens at random. Both sides have to call libei in the
// same way and send the same input. libei, D-Bus and the rest of KWin are made up below and in remote-world.h. The files
// are whole, apart from the socket for Xwayland. See tests/facet/compare.sh.
//
// These things are different, and compare.sh repairs all but the last in the original:
// - What a program has sent for a device before it heard that the device is gone went to freed memory.
// - A device that a program closes while the original takes it away was given back twice when input is captured.
// - Typing a character that no key has lets go of all other keys, but the original took them out of the set that it went
//   through, and so forgot some of them, depending on Qt's random numbers.
// - It also brought back the modifiers from before, with nobody left to let go of them: neither the program, whose keys were
//   up already, nor another keyboard, because the new state of the keyboard had not seen its key go down.
// - A program that gets another device, because the screens or the keymap have changed, went on holding what it held on the
//   old one. Nothing that it sent could change that.
// - Programs only look at a button when the events around it are complete, and that was never said for one that was let go
//   because its device went away.
// - At the end of a capture, the other computer lets go of what was pressed meanwhile (it held it for good), and what was
//   pressed before the capture and let go during it is let go here as well. remote-side.h does that for the original.
// - If the program that captures input ended while a finger was down, it used that program's memory after it was gone.
// - If the program that captures input vanished, the next capture looked at each motion twice, and began too early.
// - Times for libei are microseconds, not milliseconds.
// - An event for a button that was already down was never given back.
// - When a device goes away, its keys are let go in the order in which they were pressed. The original's order is random, so
//   the order isn't compared.
#include "remote.h"

#include <QCoreApplication>
#include <QLoggingCategory>

#include <map>
#include <sys/eventfd.h>
#include <unistd.h>

#include <xkbcommon/xkbcommon.h>

Q_LOGGING_CATEGORY(KWIN_EIS, "eis", QtFatalMsg)
Q_LOGGING_CATEGORY(KWIN_INPUTCAPTURE, "capture", QtFatalMsg)

static void push(eis_event event)
{
    world.events.push_back(event);
    event.client->context->events.push_back(&world.events.back());
}
// Regions, keymaps and touches are nothing but a number
template<typename T> static T *thing() { return reinterpret_cast<T *>(intptr_t(++world.things)); }
static int number(const void *thing) { return reinterpret_cast<intptr_t>(thing); }

extern "C" {
eis *eis_new(void *)
{
    world.contexts.push_back({.id = int(world.contexts.size()), .file = eventfd(0, EFD_CLOEXEC)});
    return &world.contexts.back();
}
eis *eis_unref(eis *context)
{
    did("no context", context->id);
    context->gone = true;
    close(context->file);
    return nullptr;
}
int eis_get_fd(eis *context) { return context->file; }
int eis_setup_backend_fd(eis *context) { return did("context", context->id), 0; }
void eis_log_set_priority(eis *context, eis_log_priority priority) { did("priority", context->id, priority); }
void eis_log_set_handler(eis *, eis_log_handler) {}
void eis_dispatch(eis *context) { did("dispatch", context->id); }
int eis_backend_fd_add_client(eis *context)
{
    const char *names[] = {"a", "some program", ""};
    world.clients.push_back({.id = int(world.clients.size()), .context = context, .name = names[roll(3)], .sender = true});
    context->clients.push_back(&world.clients.back());
    push({.type = EIS_EVENT_CLIENT_CONNECT, .client = &world.clients.back()});
    return 100 + world.clients.back().id;
}

const char *eis_client_get_name(eis_client *client) { return client->name; }
bool eis_client_is_sender(eis_client *client) { return client->sender; }
void *eis_client_get_user_data(eis_client *client) { return client->data; }
void eis_client_set_user_data(eis_client *client, void *data) { client->data = data; }
void eis_client_connect(eis_client *client) { did("connect", client->id), client->connected = true; }
void eis_client_disconnect(eis_client *client) { did("disconnect", client->id), client->connected = false; }
eis_client *eis_client_unref(eis_client *client) { return did("client unref", client->id), nullptr; }
eis_seat *eis_client_new_seat(eis_client *client, const char *name)
{
    did("seat", QString::fromUtf8(name));
    world.seats.push_back({.id = int(world.seats.size()), .client = client});
    return client->seat = &world.seats.back();
}

const char *eis_seat_get_name(eis_seat *) { return "seat"; }
eis_client *eis_seat_get_client(eis_seat *seat) { return seat->client; }
void *eis_seat_get_user_data(eis_seat *seat) { return seat->data; }
void eis_seat_set_user_data(eis_seat *seat, void *data) { seat->data = data; }
void eis_seat_configure_capability(eis_seat *seat, eis_device_capability capability) { did("seat can", seat->id, capability); }
void eis_seat_add(eis_seat *seat) { did("seat add", seat->id); }
eis_seat *eis_seat_unref(eis_seat *seat) { return did("seat unref", seat->id), nullptr; }
eis_device *eis_seat_new_device(eis_seat *seat)
{
    world.devices.push_back({.id = int(world.devices.size()), .seat = seat});
    did("new device", seat->id);
    seat->devices.push_back(&world.devices.back());
    return seat->devices.back();
}

const char *eis_device_get_name(eis_device *device) { return device->name; }
eis_seat *eis_device_get_seat(eis_device *device) { return device->seat; }
void *eis_device_get_user_data(eis_device *device) { return device->data; }
void eis_device_set_user_data(eis_device *device, void *data) { device->data = data; }
bool eis_device_has_capability(eis_device *device, eis_device_capability capability) { return device->can & capability; }
void eis_device_configure_name(eis_device *device, const char *name) { did("name", QString::fromUtf8(name)), device->name = name; }
void eis_device_configure_capability(eis_device *device, eis_device_capability capability) { did("can", device->id, capability), device->can |= capability; }
void eis_device_add(eis_device *device) { did("add", device->id); }
void eis_device_remove(eis_device *device) { did("remove", device->id), device->removed = true; }
void eis_device_resume(eis_device *device) { did("resume", device->id); }
void eis_device_pause(eis_device *device) { did("pause", device->id); }
eis_device *eis_device_unref(eis_device *device) { return did("device unref", device->id), nullptr; }
void eis_device_start_emulating(eis_device *device, uint32_t sequence) { did("start", device->id, sequence); }
void eis_device_stop_emulating(eis_device *device) { did("stop", device->id); }
void eis_device_frame(eis_device *device, uint64_t time) { did("send frame", device->id, isNow(std::chrono::microseconds(time)) ? -1 : double(time)); }
void eis_device_pointer_motion(eis_device *device, double x, double y) { did("send motion", device->id, x, y); }
void eis_device_button_button(eis_device *device, uint32_t button, bool down) { did("send button", device->id, button, down); }
void eis_device_scroll_delta(eis_device *device, double x, double y) { did("send scroll", device->id, x, y); }
void eis_device_scroll_discrete(eis_device *device, int32_t x, int32_t y) { did("send wheel", device->id, x, y); }
void eis_device_scroll_stop(eis_device *device, bool x, bool y) { did("send stop", device->id, x, y); }
void eis_device_keyboard_key(eis_device *device, uint32_t key, bool down) { did("send key", device->id, key, down); }
void eis_device_keyboard_send_xkb_modifiers(eis_device *device, uint32_t depressed, uint32_t latched, uint32_t locked, uint32_t group) { did("send modifiers", device->id, depressed, latched, locked, group); }

eis_region *eis_device_new_region(eis_device *device) { return did("region", device->id), thing<eis_region>(); }
void eis_region_set_offset(eis_region *region, uint32_t x, uint32_t y) { did("offset", number(region), x, y); }
void eis_region_set_size(eis_region *region, uint32_t width, uint32_t height) { did("size", number(region), width, height); }
void eis_region_set_physical_scale(eis_region *region, double scale) { did("scale", number(region), scale); }
void eis_region_set_mapping_id(eis_region *, const char *id) { did("mapping", QString::fromUtf8(id)); }
void eis_region_add(eis_region *region) { did("region add", number(region)); }
eis_region *eis_region_unref(eis_region *region) { return did("region unref", number(region)), nullptr; }
eis_keymap *eis_device_new_keymap(eis_device *device, eis_keymap_type type, int fd, size_t size) { return did("keymap", device->id, type, fd, size), thing<eis_keymap>(); }
void eis_keymap_add(eis_keymap *keymap) { did("keymap add", number(keymap)); }
eis_keymap *eis_keymap_unref(eis_keymap *keymap) { return did("keymap unref", number(keymap)), nullptr; }
eis_touch *eis_device_touch_new(eis_device *device) { return did("touch", device->id), thing<eis_touch>(); }
void eis_touch_down(eis_touch *touch, double x, double y) { did("send down", number(touch), x, y); }
void eis_touch_motion(eis_touch *touch, double x, double y) { did("send move", number(touch), x, y); }
void eis_touch_up(eis_touch *touch) { did("send up", number(touch)); }
void eis_touch_cancel(eis_touch *touch) { did("send cancel", number(touch)); }
eis_touch *eis_touch_unref(eis_touch *touch) { return did("touch unref", number(touch)), nullptr; }

eis_event *eis_get_event(eis *context)
{
    if (context->events.empty()) {
        return nullptr;
    }
    eis_event *event = context->events.front();
    context->events.pop_front();
    return event;
}
eis_event *eis_event_unref(eis_event *event) { return did("event unref", event->type), nullptr; }
eis_event_type eis_event_get_type(eis_event *event) { return event->type; }
eis_client *eis_event_get_client(eis_event *event) { return event->client; }
eis_seat *eis_event_get_seat(eis_event *event) { return event->client->seat; }
eis_device *eis_event_get_device(eis_event *event) { return event->device; }
bool eis_event_seat_has_capability(eis_event *event, eis_device_capability capability) { return event->code & capability; }
double eis_event_pointer_get_dx(eis_event *event) { return event->x; }
double eis_event_pointer_get_dy(eis_event *event) { return event->y; }
double eis_event_pointer_get_absolute_x(eis_event *event) { return event->x; }
double eis_event_pointer_get_absolute_y(eis_event *event) { return event->y; }
uint32_t eis_event_button_get_button(eis_event *event) { return event->code; }
bool eis_event_button_get_is_press(eis_event *event) { return event->on; }
double eis_event_scroll_get_dx(eis_event *event) { return event->x; }
double eis_event_scroll_get_dy(eis_event *event) { return event->y; }
int32_t eis_event_scroll_get_discrete_dx(eis_event *event) { return event->x; }
int32_t eis_event_scroll_get_discrete_dy(eis_event *event) { return event->y; }
bool eis_event_scroll_get_stop_x(eis_event *event) { return event->on; }
bool eis_event_scroll_get_stop_y(eis_event *event) { return event->other; }
uint32_t eis_event_keyboard_get_key(eis_event *event) { return event->code; }
bool eis_event_keyboard_get_key_is_press(eis_event *event) { return event->on; }
double eis_event_touch_get_x(eis_event *event) { return event->x; }
double eis_event_touch_get_y(eis_event *event) { return event->y; }
uint32_t eis_event_touch_get_id(eis_event *event) { return event->code; }
bool eis_event_touch_get_is_cancel(eis_event *event) { return event->other; }
uint32_t eis_event_text_get_keysym(eis_event *event) { return event->code; }
bool eis_event_text_get_keysym_is_press(eis_event *event) { return event->on; }
const char *eis_event_text_get_utf8(eis_event *event) { return event->text; }

xkb_mod_mask_t xkb_state_serialize_mods(xkb_state *, xkb_state_component which) { return which == XKB_STATE_MODS_DEPRESSED ? world.depressed : which == XKB_STATE_MODS_LATCHED ? world.latched : which == XKB_STATE_MODS_LOCKED ? world.locked : ~0u; }
xkb_state_component xkb_state_update_key(xkb_state *, xkb_keycode_t key, xkb_key_direction direction) { return did("still down", key, direction), xkb_state_component(); }
xkb_layout_index_t xkb_state_serialize_layout(xkb_state *, xkb_state_component which) { return which == XKB_STATE_LAYOUT_EFFECTIVE ? world.layout : ~0u; }
}

static void makeScreens()
{
    world.screens.clear();
    for (int i = roll(4); i > 0; --i) {
        world.screens.push_back({QRect(roll(4000) - 2000, roll(4000) - 2000, 1 + roll(4000), 1 + roll(3000)), roll(0.5, 3.0), QStringLiteral("screen %1").arg(roll(9))});
    }
}
static void makeModifiers()
{
    world.depressed = roll(256), world.latched = roll(3) ? 0 : roll(256), world.locked = roll(3) ? 0 : roll(256), world.layout = roll(4);
    world.others.clear();
    for (int i = roll(3); i > 0; --i) {
        world.others.push_back(roll(9));
    }
}
static double amount() { return roll(4) ? roll(-300.0, 300.0) : 0; }

// Something that a program sends
static void say(eis_client *client)
{
    if (client->over) {
        return;
    }
    if (!roll(50)) {
        client->over = true;
        if (client->seat) {
            push({.type = EIS_EVENT_SEAT_BIND, .client = client}); // libei says this first, so that nobody keeps the devices
        }
        return push({.type = EIS_EVENT_CLIENT_DISCONNECT, .client = client});
    }
    if (!client->seat) {
        return;
    }
    if (client->seat->devices.empty() || !roll(12)) {
        return push({.type = EIS_EVENT_SEAT_BIND, .client = client, .code = uint32_t(roll(3) ? 127 : roll(128))});
    }
    std::vector<eis_device *> devices;
    for (eis_device *device : client->seat->devices) {
        if (!device->closed && (!device->removed || !roll(8))) {
            devices.push_back(device);
        }
    }
    if (devices.empty()) {
        return;
    }
    static const eis_event_type types[] = {
        EIS_EVENT_FRAME, EIS_EVENT_DEVICE_START_EMULATING, EIS_EVENT_DEVICE_STOP_EMULATING, EIS_EVENT_POINTER_MOTION, EIS_EVENT_POINTER_MOTION_ABSOLUTE, EIS_EVENT_BUTTON_BUTTON, EIS_EVENT_BUTTON_BUTTON,
        EIS_EVENT_SCROLL_DELTA, EIS_EVENT_SCROLL_STOP, EIS_EVENT_SCROLL_CANCEL, EIS_EVENT_SCROLL_DISCRETE, EIS_EVENT_KEYBOARD_KEY, EIS_EVENT_KEYBOARD_KEY, EIS_EVENT_KEYBOARD_KEY, EIS_EVENT_TOUCH_DOWN, EIS_EVENT_TOUCH_UP,
        EIS_EVENT_TOUCH_MOTION, EIS_EVENT_TEXT_KEYSYM, EIS_EVENT_TEXT_KEYSYM, EIS_EVENT_TEXT_UTF8, EIS_EVENT_PONG, EIS_EVENT_SYNC, EIS_EVENT_DEVICE_READY, EIS_EVENT_SEAT_DEVICE_REQUESTED, EIS_EVENT_DEVICE_CLOSED,
    };
    eis_event event{.type = types[roll(std::size(types))], .client = client, .device = devices[roll(devices.size())], .x = amount(), .y = amount(), .code = uint32_t(roll(6)), .on = roll(3) != 0, .other = !roll(3), .text = roll(2) ? "text" : "\xc3\xa4 \xff"};
    if (event.type == EIS_EVENT_DEVICE_CLOSED) {
        if (roll(3)) {
            return;
        }
        event.device->closed = true;
    } else if (event.type == EIS_EVENT_TEXT_KEYSYM) {
        event.code = roll(3) ? 'A' + roll(26) : 0xffe0 + roll(16);
    } else if (event.type == EIS_EVENT_SYNC || event.type == EIS_EVENT_PONG) {
        event.device = nullptr;
    }
    push(event);
}

// One session with everything that goes on in it
static void play(Side &side, unsigned seed)
{
    dice.seed(seed);
    world = {};
    makeScreens(), makeModifiers();
    const int keys[] = {0, (Qt::META | Qt::SHIFT | Qt::Key_Escape).toCombined(), (Qt::CTRL | Qt::Key_A).toCombined()};
    world.escape = keys[roll(3)];
    if (roll(5)) {
        world.keymap = "keymap";
    }
    std::vector<int> cookies;
    const char *callers[] = {":1.1", ":1.2", ":1.3"};
    side.begin();
    // Half of the sessions begin with a capture that has lines, because by chance that's rare
    if (roll(2)) {
        side.addCapture(roll(3) ? 7 : roll(8));
        if (side.captures()) {
            side.connectCapture(0);
            eis_client &client = world.clients.back();
            client.sender = false;
            side.process(client.context);
            push({.type = EIS_EVENT_SEAT_BIND, .client = &client, .code = uint32_t(roll(3) ? 127 : roll(128))});
            side.process(client.context);
            side.enable(0, {{1, 50, 0, 50, 100}, {2, 0, 100, 100, 100}});
        }
    }
    QPointF last;
    for (int step = 20 + roll(200); step > 0; --step) {
        world.caller = QString::fromLatin1(callers[roll(3)]);
        world.scratchWorks = roll(5);
        const size_t captures = side.captures();
        const size_t which = captures ? roll(captures) : 0;
        switch (const int what = roll(100)) {
        case 0 ... 2:
            cookies.push_back(side.connect(roll(5) ? roll(8) : int(dice())));
            world.clients.back().sender = roll(10);
            break;
        case 3:
            if (!roll(3)) {
                side.disconnect(cookies.empty() ? -1 : cookies[roll(cookies.size())]);
            }
            break;
        case 4:
            if (!roll(4)) {
                side.gone(world.caller);
            }
            break;
        case 5:
            makeScreens(), side.screens();
            break;
        case 6 ... 9:
            side.timeOut(roll(20));
            break;
        case 10:
            world.keymap = QByteArray(roll(4), char('a' + roll(26))), side.keymap();
            break;
        case 11 ... 13:
            makeModifiers(), side.modifiers();
            break;
        case 14 ... 15:
            side.addCapture(roll(5) ? roll(8) : dice());
            break;
        case 16:
            if (!roll(4)) {
                side.removeCapture(roll(captures + 1));
            }
            break;
        case 17 ... 19:
            if (captures) {
                side.connectCapture(which);
                world.clients.back().sender = !roll(10);
            }
            break;
        case 20 ... 23:
            if (captures) {
                std::vector<std::array<int, 5>> lines;
                for (int i = roll(5); i > 0; --i) {
                    const int x = roll(3) * 50, y = roll(3) * 50, kind = roll(5);
                    lines.push_back({roll(9), x, y, kind < 2 || kind == 4 ? x : roll(3) * 50, kind == 2 || kind == 3 || kind == 4 ? y : roll(3) * 50});
                }
                side.enable(which, lines);
            }
            break;
        case 24:
            if (captures) {
                side.disable(which);
            }
            break;
        case 25 ... 26:
            if (captures) {
                side.release(which, {roll(0.0, 99.0), 5}, roll(2));
            }
            break;
        case 27 ... 60:
            if (!world.contexts.empty()) {
                eis &context = world.contexts[roll(world.contexts.size())];
                if (!context.gone && !context.clients.empty()) {
                    for (int i = 1 + roll(8); i > 0; --i) {
                        say(context.clients[roll(context.clients.size())]);
                    }
                    side.process(&context);
                }
            }
            break;
        default: {
            const Qt::KeyboardModifiers modifiers[] = {Qt::NoModifier, Qt::MetaModifier | Qt::ShiftModifier, Qt::MetaModifier | Qt::ShiftModifier, Qt::ControlModifier};
            const int kinds[] = {0, 0, 0, 0, 0, 0, 1, 2, 3, 3, 3, 4, 4, 5, 6, 7, 8, 9, 10};
            InputEvent event{.what = Input(kinds[roll(std::size(kinds))]), .position = {roll(5) * 25.0, roll(5) * 25.0}, .delta = {roll(3) - 1.0, roll(3) - 1.0}};
            if (!roll(8)) {
                event.position += {0.5, -0.25};
            }
            // Often pushed against the same edge
            event.position = last = roll(3) ? last : event.position;
            event.distance = amount(), event.clicks = roll(3) ? roll(5) * 60 - 120 : 0, event.horizontal = roll(2);
            event.state = roll(3), event.code = event.what == Input::Key ? int(roll(2) ? Qt::Key_Escape : Qt::Key_A) : roll(400), event.modifiers = modifiers[roll(4)].toInt();
            event.id = roll(4), event.time = std::chrono::microseconds(roll(1000000000));
            side.input(event);
            break;
        }
        }
    }
    side.end();
}

// Nobody knows the order in which the original lets go of keys and buttons
static void sortReleases()
{
    const auto isRelease = [](const Deed &deed) {
        return (deed.what == "key" || deed.what == "button") && deed.numbers[1] == number(0.0);
    };
    for (auto at = deeds.begin(); at != deeds.end();) {
        auto end = at;
        while (end != deeds.end() && isRelease(*end) && end->what == at->what) {
            ++end;
        }
        std::ranges::sort(at, end, {}, [](const Deed &deed) { return std::bit_cast<double>(deed.numbers[0]); });
        at = end == at ? at + 1 : end;
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 20000;
    QCoreApplication application(argc, argv);
    const auto before = makeBefore(), after = makeAfter();
    size_t all = 0;
    std::map<std::string_view, size_t> kinds;
    for (int round = 0; round < rounds; ++round) {
        deeds.clear();
        play(*before, round);
        sortReleases();
        const auto old = std::exchange(deeds, {});
        play(*after, round);
        sortReleases();
        all += old.size();
        for (const Deed &deed : old) {
            ++kinds[deed.what];
        }
        if (old == deeds) {
            continue;
        }
        if (++differences <= 10) {
            size_t i = 0;
            while (i < old.size() && i < deeds.size() && old[i] == deeds[i]) {
                ++i;
            }
            printf("round %d differs after %zu calls:\n  original %s\n  ours     %s\n", round, i, qPrintable(said(old, i)), qPrintable(said(deeds, i)));
        }
    }
    printf("%d sessions with %zu calls and signals of %zu kinds:", rounds, all, kinds.size());
    for (const auto &[what, count] : kinds) {
        printf(" %.*s %zu,", int(what.size()), what.data(), count);
    }
    printf("\n%d differ\n", differences);

    quiet = true;
    printTimesHeader();
    double times[2][5];
    for (Side *side : {before.get(), after.get()}) {
        double *time = times[side == after.get()];
        dice.seed(1), world = {}, world.keymap = "keymap", world.scratchWorks = true;
        world.screens = {{{0, 0, 1920, 1080}, 1, QStringLiteral("screen")}};
        side->begin();
        side->connect(7);
        eis_client *client = &world.clients.back();
        side->process(client->context);
        const auto send = [&](eis_event event) {
            world.events.clear(), event.client = client;
            push(event);
            side->process(client->context);
        };
        send({.type = EIS_EVENT_SEAT_BIND, .code = 127});
        eis_device *pointer = client->seat->devices[1], *keyboard = client->seat->devices[2], *text = client->seat->devices[3];
        *time++ = nanoseconds([&] { send({.type = EIS_EVENT_POINTER_MOTION, .device = pointer, .x = 1, .y = 2}); });
        *time++ = nanoseconds([&] {
            send({.type = EIS_EVENT_KEYBOARD_KEY, .device = keyboard, .code = 30, .on = true});
            send({.type = EIS_EVENT_KEYBOARD_KEY, .device = keyboard, .code = 30});
        });
        *time++ = nanoseconds([&] {
            send({.type = EIS_EVENT_TEXT_KEYSYM, .device = text, .code = 'F', .on = true});
            send({.type = EIS_EVENT_TEXT_KEYSYM, .device = text, .code = 'F'});
        });
        side->addCapture(7);
        side->connectCapture(0);
        client = &world.clients.back(), client->sender = false;
        side->process(client->context);
        send({.type = EIS_EVENT_SEAT_BIND, .code = 63});
        side->enable(0, {{1, 0, 0, 0, 1080}, {2, 1920, 0, 1920, 1080}, {3, 0, 0, 1920, 0}, {4, 0, 1080, 1920, 1080}});
        InputEvent motion{.what = Input::Motion, .position = {500, 500}, .delta = {1, 1}};
        *time++ = nanoseconds([&] { side->input(motion); });
        motion.position = {0, 500}, motion.delta = {-1, 0};
        side->input(motion), side->input(motion);
        *time++ = nanoseconds([&] { side->input(motion); });
        side->end();
    }
    const char *names[] = {"move from afar", "press and release a key", "type a character", "motion past 4 edges", "captured motion"};
    for (int i = 0; i < 5; ++i) {
        printTimes(names[i], times[0][i], times[1][i]);
    }
    return differences != 0;
}
