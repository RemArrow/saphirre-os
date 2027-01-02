// Compares what KWin's original code does between X and Wayland with ours: made-up programs on both sides offer, ask for and
// drag things, well-behaved and not, their windows come to the front, their data comes in pieces, and time goes on. Both
// sides have to ask the X server for the same in the same order, tell the seat and the sources the same, and hand on the same
// data. There is no X server and no Wayland program: this file and bridge-world.h make them up. The files are whole; only the
// keys that X programs may hear, what happens after a crash, and the names of types are cut out of larger ones. See
// tests/facet/compare.sh.
//
// These things differ on purpose. compare.sh repairs the first eight in the original too, and the side with our code shows
// the last five (mistakes() in bridge-side.h, and the full disk here):
// - A part that was not full yet when the X window took the last one went out with whatever was in the rest of its memory.
// - Two seconds after a drop, the original used the visit to the Wayland window without looking whether it is still there.
// - A program that says it has half a billion types made the original ask the X server for the name of each one, one after the
//   other. Now 4096 are read, as for the clipboard.
// - A drag from X that was over a moment before the seat was done with it stayed until Xwayland stopped, with its window.
// - Which keys go up first when an X window gets the keyboard was different in every process. Ours go up in order.
// - What a Wayland program copied belonged to nobody in X, or still to the program before, until KWin's event loop sent it. An
//   X program that asked at once could get nothing. Now it is sent at once.
// - When an X program sends something long in parts and the pipe was still full of the last one, the original took that for
//   an error, and the Wayland program got only the beginning. Now the rest waits until there is space.
// - It got only the beginning too if it did not read for five to ten seconds. Now only the X program has to hurry.
// - A window with an empty XdndAware property made the original read behind the answer. Here there are zeros.
// - When the next drag begins while the last one from X still waits, the original used the last one's deleted source. So that
//   never happens here.
// - When Xwayland stops, the original forgets drags that are not over yet. Two seconds after a drop, that ends in a crash.
// - A window under a drag can vanish, an X window as well as one of Wayland. The original used what was deleted then. If an X
//   window vanishes that something was dropped on, the source waited for ever; now it hears that the drop is cancelled.
// - An X program that crashes while it drags left its drag waiting for ever if that was cancelled.
// - A list of atoms can be one of bytes. The original read four times as much as was there.
// - An X window that announces to take something and then does not take it filled the memory, for as long as the source writes.
// - On a full disk, the original takes a display with an empty lock file, which nobody ever takes away after a crash. Ours
//   doesn't take any.
#include "bridge-fake.h"
#include "bridge.h"

#include "compare.h"

#include <csignal>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>
#include <xcb/xfixes.h>

Q_LOGGING_CATEGORY(KWIN_XWL, "kwin_xwl", QtCriticalMsg)
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtCriticalMsg)

static int answers = 0;
static double hash(const void *data, size_t size) { return qHashBits(data, size) >> 12; }

extern "C" {
uint32_t xcb_generate_id(xcb_connection_t *) { return server.next++; }
xcb_void_cookie_t xcb_create_window(xcb_connection_t *, uint8_t depth, xcb_window_t window, xcb_window_t parent, int16_t x, int16_t y, uint16_t width, uint16_t height, uint16_t border, uint16_t kind, xcb_visualid_t visual, uint32_t mask, const void *values)
{
    did("create window", depth, window, parent, x, y, width, height, border, kind, visual, mask, *static_cast<const uint32_t *>(values));
    server.windows.push_back({window, false});
    return {};
}
xcb_void_cookie_t xcb_destroy_window(xcb_connection_t *, xcb_window_t window)
{
    did("destroy window", window);
    std::erase_if(server.windows, [window](const auto &one) { return one.first == window; });
    std::erase_if(server.properties, [window](const auto &one) { return one.first.first == window; });
    std::erase_if(server.questions, [window](const XQuestion &one) { return one.window == window; });
    return {};
}
static void show(xcb_window_t window, bool isShown)
{
    did("show window", window, isShown);
    for (auto &[own, shown] : server.windows) {
        shown = own == window ? isShown : shown;
    }
}
xcb_void_cookie_t xcb_map_window(xcb_connection_t *, xcb_window_t window) { return show(window, true), xcb_void_cookie_t(); }
xcb_void_cookie_t xcb_unmap_window(xcb_connection_t *, xcb_window_t window) { return show(window, false), xcb_void_cookie_t(); }
xcb_void_cookie_t xcb_change_property(xcb_connection_t *, uint8_t mode, xcb_window_t window, xcb_atom_t name, xcb_atom_t type, uint8_t format, uint32_t length, const void *data)
{
    did("change property", mode, window, name, type, format, length, quiet ? 0 : hash(data, length * format / 8));
    server.properties[{window, name}] = {type, format, quiet ? QByteArray("a") : QByteArray(static_cast<const char *>(data), length * format / 8)};
    return {};
}
xcb_void_cookie_t xcb_delete_property(xcb_connection_t *, xcb_window_t window, xcb_atom_t name)
{
    did("delete property", window, name);
    server.properties.erase({window, name});
    return {};
}
xcb_void_cookie_t xcb_convert_selection(xcb_connection_t *, xcb_window_t window, xcb_atom_t selection, xcb_atom_t target, xcb_atom_t property, xcb_timestamp_t time)
{
    did("convert selection", window, selection, target, property, time);
    server.questions.push_back({window, selection, target, time});
    return {};
}
xcb_void_cookie_t xcb_set_selection_owner(xcb_connection_t *, xcb_window_t window, xcb_atom_t selection, xcb_timestamp_t time) { return did("own selection", window, selection, time), xcb_void_cookie_t(); }
int xcb_flush(xcb_connection_t *) { return did("flush"), 1; }
xcb_void_cookie_t xcb_xfixes_select_selection_input(xcb_connection_t *, xcb_window_t window, xcb_atom_t selection, uint32_t mask) { return did("watch selection", window, selection, mask), xcb_void_cookie_t(); }
xcb_void_cookie_t xcb_send_event(xcb_connection_t *, uint8_t propagate, xcb_window_t window, uint32_t mask, const char *event)
{
    uint32_t words[8];
    memcpy(words, event, 32);
    did("send", propagate, window, mask, words[0], words[1], words[2], words[3], words[4], words[5], words[6], words[7]);
    return {};
}
xcb_get_window_attributes_cookie_t xcb_get_window_attributes(xcb_connection_t *, xcb_window_t window) { return did("get attributes", window), xcb_get_window_attributes_cookie_t{window}; }
xcb_get_window_attributes_reply_t *xcb_get_window_attributes_reply(xcb_connection_t *, xcb_get_window_attributes_cookie_t window, xcb_generic_error_t **)
{
    if (window.sequence == FIRST) {
        return nullptr;
    }
    auto *reply = static_cast<xcb_get_window_attributes_reply_t *>(calloc(1, sizeof(xcb_get_window_attributes_reply_t)));
    reply->your_event_mask = window.sequence == FIRST + 1 ? XCB_EVENT_MASK_FOCUS_CHANGE : XCB_EVENT_MASK_PROPERTY_CHANGE | 1;
    return reply;
}
xcb_void_cookie_t xcb_change_window_attributes(xcb_connection_t *, xcb_window_t window, uint32_t mask, const void *values) { return did("change attributes", window, mask, *static_cast<const uint32_t *>(values)), xcb_void_cookie_t(); }
static xcb_get_property_reply_t *nextReply = nullptr;
xcb_get_property_cookie_t xcb_get_property(xcb_connection_t *, uint8_t deletes, xcb_window_t window, xcb_atom_t name, xcb_atom_t type, uint32_t offset, uint32_t length)
{
    did("get property", deletes, window, name, type, offset, length);
    if (++answers % 61 == 0) {
        nextReply = nullptr; // an error
        return {};
    }
    const auto it = server.properties.find({window, name});
    const bool there = it != server.properties.end();
    const bool fits = there && (type == XCB_GET_PROPERTY_TYPE_ANY || type == it->second.type);
    const size_t size = fits ? std::min<size_t>(it->second.value.size(), size_t(length) * 4) : 0;
    nextReply = static_cast<xcb_get_property_reply_t *>(malloc(sizeof(xcb_get_property_reply_t) + size + 8));
    memset(static_cast<void *>(nextReply), 0, sizeof(xcb_get_property_reply_t));
    memset(reinterpret_cast<char *>(nextReply + 1) + size, 0, 8);
    if (there) {
        nextReply->type = it->second.type, nextReply->format = it->second.format;
        nextReply->value_len = size / (it->second.format / 8);
        if (size) {
            memcpy(nextReply + 1, it->second.value.constData(), size);
        }
        if (fits && deletes && qsizetype(size) == it->second.value.size()) {
            server.properties.erase(it);
        }
    }
    return {};
}
xcb_get_property_reply_t *xcb_get_property_reply(xcb_connection_t *, xcb_get_property_cookie_t, xcb_generic_error_t **) { return std::exchange(nextReply, nullptr); }
void *xcb_get_property_value(const xcb_get_property_reply_t *reply) { return const_cast<xcb_get_property_reply_t *>(reply + 1); }
int xcb_get_property_value_length(const xcb_get_property_reply_t *reply) { return reply->value_len * (reply->format / 8); }
}

static QByteArray noise;
static const QStringList types = {"text/plain;charset=utf-8", "text/plain", "text/uri-list", "text/x-uri", "text/x-moz-url", "_NETSCAPE_URL", "", "image/png", "text/html", "a/b"};

static QByteArray someData()
{
    const int sizes[] = {0, 1 + roll(40), 1000 + roll(9000), 63 * 1024, 40000, 63 * 1024 - 1, 65536, 200000};
    const int size = sizes[roll(8)];
    return QByteArray::fromRawData(noise.constData() + roll(1000), size);
}

static Action makeAction(int about)
{
    using enum Action::Kind;
    // What rounds are about: a selection from Wayland, one from X, drags from Wayland, drags from X, everything
    static const std::vector<Action::Kind> lists[] = {
        {Activate, Select, Select, Owned, Ask, Ask, Ask, Ask, Ask, Changed, Changed, Changed, Changed, Changed, Changed, Ready, Ready, Ready, Ready, Ready, Produce, Produce, Produce, Produce, Produce, Produce, Time},
        {Owned, Owned, Answer, Answer, Answer, Answer, Answer, Answer, Fetch, Fetch, Fetch, Changed, Changed, Changed, Changed, Changed, Changed, Changed, Ready, Ready, Ready, Consume, Consume, Consume, Consume, Consume, Time},
        {StartDrag, StartDrag, Over, Over, Move, Move, Move, Move, Status, Status, Status, Status, Status, Status, Status, Drop, EndDrag, Offer, Ask, Activate, Ready, Produce, Changed, Time},
        {StartXDrag, StartXDrag, StartXDrag, DragTo, DragTo, DragTo, Message, Message, Message, Message, Message, Message, Message, Message, Source, Source, Source, Source, Time, EndDrag, Fetch, Answer, Changed, Ready, Consume},
    };
    Action action;
    const auto &list = lists[about % 4];
    action.kind = about == 4 || !roll(16) ? Action::Kind(roll(KINDS)) : list[roll(list.size())];
    for (int &number : action.numbers) {
        number = dice() >> 2;
    }
    action.x = roll(-50., 3000.), action.y = roll(12) ? roll(0., 2000.) : roll(-50., 0.);
    for (int i = roll(7); i > 0; --i) {
        action.types << types[roll(types.size())];
    }
    action.data = someData();
    return action;
}

struct Found
{
    std::vector<Deed> deeds;
    std::vector<size_t> counts;
};

static void reset(const std::map<std::pair<xcb_window_t, xcb_atom_t>, XProperty> &properties)
{
    server = {};
    server.properties = properties;
    answers = 0;
    deeds.clear();
}

static Found run(Side &side, const std::vector<Action> &actions, const std::map<std::pair<xcb_window_t, xcb_atom_t>, XProperty> &properties, double scale)
{
    Found found;
    reset(properties);
    side.begin(scale);
    for (const Action &action : actions) {
        side.act(action);
        found.counts.push_back(deeds.size());
    }
    side.end();
    found.deeds = std::move(deeds);
    return found;
}

static void compareDeeds(const char *what, int round, const std::vector<Deed> &before, const std::vector<Deed> &after)
{
    if (before == after || ++differences > 5) {
        return;
    }
    size_t i = 0;
    while (i < before.size() && i < after.size() && before[i] == after[i]) {
        ++i;
    }
    printf("  round %d: %s differs\n", round, what);
    for (size_t k = i > 6 ? i - 6 : 0; k < i; ++k) {
        printf("      %s\n", qPrintable(said(before, k).left(300)));
    }
    printf("    original: %s\n              %s\n    ours:     %s\n              %s\n", qPrintable(said(before, i).left(300)), qPrintable(said(before, i + 1).left(300)), qPrintable(said(after, i).left(300)), qPrintable(said(after, i + 1).left(300)));
}

static void compareKeys(Side &before, Side &after, int rounds)
{
    size_t keys = 0;
    std::vector<Deed> found[2];
    for (int round = 0; round < rounds; ++round) {
        struct Press
        {
            quint32 key, code;
            int state, modifiers, focus, mode;
            std::array<quint32, 4> held;
        };
        std::vector<Press> presses;
        std::array<quint32, 4> held{};
        for (int i = 0; i < 300; ++i) {
            if (!roll(5)) {
                held[roll(4)] = roll(4);
            }
            // Every key that has a number of its own, one after the other, more often around those for accents, and some letters
            const quint32 key = i % 4 < 2 ? 0x01001100 + (round * 151 + i / 2) % 0x200 : i % 4 == 2 ? 0x01000000 + (round * 75 + i / 4) % 0x1400 : roll(3) ? roll(0x200) : dice();
            presses.push_back({key, quint32(roll(300)), roll(12) ? roll(2) : 2, roll(3) ? 0 : roll(32) << 25, roll(20) ? -1 : roll(2) ? 2 : roll(4), roll(60) ? -1 : roll(8), held});
        }
        const int start = roll(4);
        for (Side *side : {&before, &after}) {
            reset({});
            side->begin(1);
            side->mode(start, true);
            int focus = 2;
            for (const Press &press : presses) {
                focus = press.focus < 0 ? focus : press.focus;
                if (press.mode >= 0) {
                    side->mode(press.mode % 4, press.mode / 4);
                }
                side->key(press.key, press.code, press.state, press.modifiers, press.held, focus);
                side->button(press.code, focus);
            }
            side->end();
            found[side == &after] = std::move(deeds);
        }
        keys += presses.size();
        compareDeeds("keys", round, found[0], found[1]);
    }
    printf("%zu keys and buttons\n", keys);
}

static void compareCrashes(Side &before, Side &after)
{
    std::vector<std::pair<int, int>> crashes;
    for (int i = 0; i < 5000; ++i) {
        crashes.push_back({roll(12) ? roll(8) != 0 : 2, roll(6) - 1});
    }
    std::vector<Deed> found[2];
    for (Side *side : {&before, &after}) {
        deeds.clear();
        for (const auto &[policy, most] : crashes) {
            side->crash(policy, most);
        }
        found[side == &after] = std::move(deeds);
    }
    compareDeeds("a crash", 0, found[0], found[1]);
    printf("%zu crashes\n", crashes.size());
}

static void compareFiles(Side &before, Side &after, int rounds)
{
    size_t valid = 0;
    for (int round = 0; round < rounds; ++round) {
        QList<int> displays;
        for (int i = roll(4); i > 0; --i) {
            displays << roll(200);
        }
        const int closing = roll(2), directory = roll(10) ? 0 : 1 + roll(3);
        std::vector<std::pair<int, QByteArray>> locks;
        const QByteArray contents[] = {QByteArray::number(getpid()), "   4194303\n", "", "abc\n", "-1\n", " 4194302", QByteArray::number(getpid()) + "\n1\n", "99999999999\n"};
        const bool full = !roll(40);
        for (int display = 0; display < 100 && (full || roll(4)); ++display) {
            locks.push_back({display, contents[full ? 0 : roll(8)]});
        }
        std::vector<Deed> found[2];
        for (Side *side : {&before, &after}) {
            QDir("x").removeRecursively();
            QDir().mkpath("x/run");
            if (directory == 1) {
                QFile file("x/.X11-unix");
                Q_ASSERT(file.open(QFile::WriteOnly));
            } else if (directory != 2) {
                mkdir("x/.X11-unix", 0777);
                chmod("x/.X11-unix", directory == 3 ? 0777 : 01777);
            }
            for (const auto &[display, content] : locks) {
                QFile file(QStringLiteral("x/.X%1-lock").arg(display));
                Q_ASSERT(file.open(QFile::WriteOnly));
                file.write(content);
            }
            deeds.clear();
            side->files(displays, closing);
            for (const QString &name : QDir("x").entryList(QDir::AllEntries | QDir::Hidden | QDir::NoDotAndDotDot, QDir::Name)) {
                did("left", name);
            }
            found[side == &after] = std::move(deeds);
        }
        valid += std::ranges::count(found[0], std::string_view("socket"), &Deed::what) > 0;
        compareDeeds("files", round, found[0], found[1]);
    }
    // No file may have a single byte any more
    rlimit usual{};
    getrlimit(RLIMIT_FSIZE, &usual);
    signal(SIGXFSZ, SIG_IGN);
    for (Side *side : {&before, &after}) {
        QDir("x").removeRecursively();
        QDir().mkpath("x/run");
        mkdir("x/.X11-unix", 0777);
        chmod("x/.X11-unix", 01777);
        deeds.clear();
        const rlimit full{0, usual.rlim_max};
        setrlimit(RLIMIT_FSIZE, &full);
        side->files({0}, 0);
        setrlimit(RLIMIT_FSIZE, &usual);
        const bool leaves = !QDir("x").entryList({".X*-lock"}, QDir::Files | QDir::Hidden).isEmpty();
        const bool takes = std::ranges::count(deeds, std::string_view("socket"), &Deed::what) > 0;
        if (leaves || takes != (side == &before)) {
            ++differences;
            printf("wrong: %s on a full disk, %d %d\n", side == &before ? "the original" : "ours", leaves, takes);
        }
    }
    printf("%d times files for a display, %zu with a free one\n", rounds, valid);
}

static void compareNames(Side &before, Side &after)
{
    int names = 0;
    const auto check = [&names](const auto &ask) {
        deeds.clear();
        const auto old = ask(true);
        const std::vector<Deed> asked = std::move(deeds);
        deeds.clear();
        const auto ours = ask(false);
        ++names;
        if ((old != ours || asked != deeds) && ++differences < 5) {
            qCritical() << "a name differs:" << old << ours;
        }
    };
    for (int i = 0; i < 20000; ++i) {
        const xcb_atom_t atom = i < 2000 ? i : roll(2) ? dice() : 4990 + roll(50);
        check([&](bool old) { return (old ? before : after).types(atom); });
    }
    for (int i = 0; i < 20000; ++i) {
        // Every type there is, and some that are almost the same
        QString type = types[i % types.size()];
        if (i >= types.size() && !type.isEmpty()) {
            const int at = roll(type.size());
            switch (roll(5)) {
            case 0: type.truncate(at); break;
            case 1: type.remove(at, 1); break;
            case 2: type.insert(at, QChar(roll(400))); break;
            case 3: type[at] = QChar(type[at].unicode() + (roll(2) ? 0x100 : 1)); break;
            case 4: type = roll(2) ? type.toUpper() : type + type[at]; break;
            }
        }
        check([&](bool old) { return (old ? before : after).atom(type); });
    }
    printf("%d names of types\n", names);
}

int main(int count, char **arguments)
{
    qputenv("XDG_RUNTIME_DIR", "x/run");
    signal(SIGPIPE, SIG_IGN);
    QCoreApplication application(count, arguments);
    qInstallMessageHandler([](QtMsgType type, const QMessageLogContext &, const QString &text) {
        if (type == QtFatalMsg) {
            fprintf(stderr, "%s\n", qPrintable(text));
        }
    });
    const int rounds = count > 1 ? atoi(arguments[1]) : 20000;
    for (int i = 0; i < 300000; ++i) {
        noise.append(char(dice()));
    }
    const auto before = makeBefore(), after = makeAfter();
    size_t all = 0, taken = 0;
    std::map<std::string_view, size_t> kinds;
    for (int round = 0; round < rounds; ++round) {
        std::map<std::pair<xcb_window_t, xcb_atom_t>, XProperty> properties;
        for (int i = 0; i < XWINDOWS; ++i) {
            // Which version of XDND the windows speak, if they do. The name is the one from bridge-world.h.
            const uint32_t version = roll(3) ? 5 : roll(7);
            if (roll(8)) {
                properties[{FIRST + i, 1015}] = {roll(12) ? XCB_ATOM_ATOM : XCB_ATOM_INTEGER, 32, roll(12) ? QByteArray(reinterpret_cast<const char *>(&version), 4) : QByteArray()};
            }
        }
        std::vector<Action> actions;
        const int about = roll(5);
        for (int i = 20 + roll(100); i > 0; --i) {
            actions.push_back(makeAction(about));
        }
        const double scale = roll(3) ? 1 : 1.5;
        const Found old = run(*before, actions, properties, scale), ours = run(*after, actions, properties, scale);
        all += old.deeds.size(), taken += actions.size();
        for (const Deed &deed : old.deeds) {
            ++kinds[deed.what];
        }
        compareDeeds("what happened", round, old.deeds, ours.deeds);
        if (old.deeds == ours.deeds && old.counts != ours.counts) {
            ++differences;
        }
    }
    printf("%d rounds with %zu actions, %zu calls and messages of %zu kinds\n", rounds, taken, all, kinds.size());
    compareNames(*before, *after);
    if (const QString mistake = after->mistakes(); !mistake.isEmpty()) {
        ++differences;
        printf("wrong: %s\n", qPrintable(mistake));
    }
    compareKeys(*before, *after, std::max(rounds / 10, 50));
    compareCrashes(*before, *after);
    compareFiles(*before, *after, std::max(rounds / 20, 100));
    printf("%d differ\n", differences);

    quiet = true;
    double times[2][4];
    const QByteArray part = noise.first(63 * 1024);
    for (Side *side : {before.get(), after.get()}) {
        double *time = times[side == after.get()];
        const uint32_t version = 5;
        const auto act = [&](Action::Kind kind, std::array<int, 6> numbers = {}, const QByteArray &data = {}) { side->act({kind, numbers, 10, 20, {"image/png"}, data}); };
        const auto start = [&] {
            reset({{{FIRST + 1, 1015}, {XCB_ATOM_ATOM, 32, QByteArray(reinterpret_cast<const char *>(&version), 4)}}});
            side->begin(1);
            act(Action::Activate, {1});
        };
        // A long text from a Wayland program for an X window, part by part
        start();
        act(Action::Select, {0, 1});
        act(Action::Owned, {0, 1, 3, 100});
        act(Action::Ask, {0, 1, 1, 100, 8, 0});
        for (int i = 0; i < 2; ++i) {
            act(Action::Produce, {0, 1}, part), act(Action::Ready);
        }
        *time++ = nanoseconds([&] { act(Action::Changed, {0, 1, 0, 0}), act(Action::Produce, {0, 1}, part), act(Action::Ready); });
        // The other way
        side->end(), start();
        act(Action::Owned, {0, 1, 1, 100});
        act(Action::Answer, {0, 1, 1, 2, 1, 1}, noise.first(8 * 4));
        act(Action::Fetch, {0, 1, 0});
        act(Action::Answer, {0, 1, 1, 2, 0, 1}, part.first(4));
        const int window = std::max<int>(server.windows.size() - 1, 0);
        const QByteArray piece = part.first(4000);
        *time++ = nanoseconds([&] { act(Action::Changed, {1, window, 0, 16, 1}, piece), act(Action::Consume, {0, 1, 0, 1}); });
        // The types of a selection
        side->end(), start();
        act(Action::Select, {0, 1});
        *time++ = nanoseconds([&] { act(Action::Ask, {0, 1, 1, 100, 0, 0}); });
        // Something from Wayland moves over an X window, which answers
        side->end(), start();
        act(Action::StartDrag, {0, 0, 3}), act(Action::Over, {1});
        *time++ = nanoseconds([&] { act(Action::Move), act(Action::Status, {1, 1, 1, 1}); });
        side->end();
    }
    printTimesHeader();
    const char *names[] = {"a part from Wayland to X", "a part from X to Wayland", "asking for the types", "dragging over an X window"};
    for (int i = 0; i < 4; ++i) {
        printTimes(names[i], times[0][i], times[1][i]);
    }
    return differences != 0;
}
