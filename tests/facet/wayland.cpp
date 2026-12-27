// Runs the Wayland side of the compositor as it was in KWin next to ours, and sends both the same random requests: what
// they answer, which signals the rest of the compositor gets, and what every surface is like afterwards. They are whole
// files, with the real libwayland around them. See wayland.sh.
//
// Some things differ on purpose, since KWin hangs, crashes or uses what is gone there:
// - When a synchronized part of a synchronized part commits twice, and the one in the middle after each of them, KWin has
//   the surface in one transaction twice. That one waits for itself for good, so nothing of it is ever seen again, and
//   with the next part that comes or goes the whole compositor runs in a circle. Transaction::merge now joins the two.
//   twice() looks at the result.
// - When a part goes away while the state of its parent waits with a surface further up, KWin keeps a pointer to it there
//   and uses it once that surface commits. It also keeps its position, for the next part that happens to be at the same
//   address. removeChild now reaches every state.
//   Both are in files or functions that aren't Rust, so the original has them from us here, to compare everything else.
// - A surface that becomes a part of one of its own parts. KWin only refuses that for the topmost one, and not even there if
//   that was a part of something that is gone. Then it runs in a circle until it crashes. Ours always refuses it, see
//   circles().
// - A window that asks for the same parent again. KWin doesn't tell anybody, not even if the window was refused that parent
//   before and could have it by now. Ours asks the window again, and so does the original here.
// - When its surface is gone, an xdg_surface, a popup or a pip that is asked for something reads through a null pointer, or
//   writes into the state that went with the surface. Ours ignores it like its neighbours, or answers with an error if
//   something new was to come out of it. A pip also stayed behind when its xdg_surface went, and the other way round the
//   xdg_surface kept a pointer into the pip. gone() looks at all of them; the random client avoids them.
// - Not seen here: when a program asked for a window by its number, KWin's plasmawindowmanagement.cpp made a second object
//   with the same id, told the program that the window is gone, and forgot the first one in the window's list, where it
//   was used after the program had left. Now it stops after the first one.
#include <QtGui>
#include <QtCore/private/qobject_p.h>
#include "compare.h"
#include "wayland.h"

#include <algorithm>
#include <cstring>

Side *current = nullptr;
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtCriticalMsg)
extern "C" [[noreturn]] void missing()
{
    fprintf(stderr, "something was called that isn't part of the comparison, see wayland.sh\n");
    abort();
}

static std::unique_ptr<Side> sides[2];
static bool chance(int percent) { return roll(100) < percent; }
static uint32_t fixed(double value) { return uint32_t(int32_t(std::lround(value * 256))); }

// Requests that go to both.
static std::vector<uint32_t> requests;
static void request(uint32_t object, uint32_t number, std::initializer_list<int64_t> values = {})
{
    requests.insert(requests.end(), {object, uint32_t((8 + 4 * values.size()) << 16) | number});
    requests.insert(requests.end(), values.begin(), values.end());
}

struct Surface
{
    uint32_t id, child = 0, viewport = 0; // the last two are what makes it a part of another one, and what crops it
    int parent = -1;
    bool orphan = false; // was a part of something that is gone
};
static std::vector<Surface> surfaces;
static std::vector<uint32_t> regions, buffers;
static uint32_t next, compositorVersion;

static void bind(uint32_t name, const char *interface, uint32_t version)
{
    const uint32_t length = strlen(interface) + 1, words = (length + 3) / 4;
    requests.insert(requests.end(), {2, (8 + 16 + words * 4) << 16, name, length});
    requests.resize(requests.size() + words);
    memcpy(&requests[requests.size() - words], interface, length);
    requests.insert(requests.end(), {version, next++});
}

static const uint32_t compositor = 3, subcompositor = 4, viewporter = 5, shell = 6, pipShell = 7, exchange = 8, firstSeat = 9;
static void start()
{
    surfaces.clear(), regions.clear(), buffers.clear(), requests.clear();
    for (const auto &side : sides) {
        side->start();
    }
    next = 3;
    compositorVersion = chance(70) ? 6 : 1 + roll(6);
    request(1, 1, {2});
    bind(1, "wl_compositor", compositorVersion);
    bind(2, "wl_subcompositor", 1);
    bind(3, "wp_viewporter", 1);
}

static bool isPartOf(int surface, int whole)
{
    for (; surface >= 0; surface = surfaces[surface].parent) {
        if (surface == whole) {
            return true;
        }
    }
    return false;
}

static void removeSurface(int index)
{
    surfaces.erase(surfaces.begin() + index);
    for (Surface &other : surfaces) {
        if (other.parent == index) {
            other.parent = -1; // it keeps its role, but nobody knows where it is
            other.child = 0;
            other.orphan = true;
        } else if (other.parent > index) {
            --other.parent;
        }
    }
}

static void changeSurface(Surface &surface)
{
    const uint32_t id = surface.id;
    switch (roll(16)) {
    case 0: case 1: case 2:
        if (buffers.empty() || chance(12)) {
            request(id, 1, {0, 0, 0});
        } else if (compositorVersion < 5 || chance(1)) {
            request(id, 1, {buffers[roll(buffers.size())], uint32_t(roll(20) - 10), uint32_t(roll(20) - 10)});
        } else {
            request(id, 1, {buffers[roll(buffers.size())], 0, 0});
        }
        break;
    case 3: case 4: case 5:
        if (const int number = compositorVersion < 4 || chance(50) ? 2 : 9; chance(8)) {
            request(id, number, {0, 0, INT32_MAX, INT32_MAX});
        } else {
            for (int i = roll(4); i >= 0; --i) {
                request(id, number, {uint32_t(roll(300) - 20), uint32_t(roll(300) - 20), uint32_t(roll(200) - 2), uint32_t(roll(200) - 2)});
            }
        }
        break;
    case 6: case 7:
        request(id, 4 + roll(2), {regions.empty() || chance(20) ? 0 : regions[roll(regions.size())]});
        break;
    case 8:
        if (compositorVersion >= 2) {
            request(id, 7, {chance(1) ? uint32_t(roll(20) - 8) : roll(8)});
        }
        break;
    case 9:
        if (compositorVersion >= 3) {
            request(id, 8, {chance(1) ? uint32_t(roll(4) - 2) : 1 + roll(3)});
        }
        break;
    case 10:
        if (compositorVersion >= 5) {
            request(id, 10, {uint32_t(roll(20) - 10), uint32_t(roll(20) - 10)});
        }
        break;
    case 11:
        request(id, 3, {next++});
        break;
    case 12: case 13:
        if (!surface.viewport || chance(1)) {
            request(viewporter, 1, {surface.viewport = next++, id});
        } else if (chance(10)) {
            request(std::exchange(surface.viewport, 0), 0);
        } else if (chance(50)) {
            chance(20)    ? request(surface.viewport, 1, {fixed(-1), fixed(-1), fixed(-1), fixed(-1)})
                : chance(2) ? request(surface.viewport, 1, {fixed(roll(3) - 1), 0, fixed(roll(3) - 1), fixed(1)})
                            : request(surface.viewport, 1, {fixed(roll(0., 90.)), fixed(roll(90)), fixed(chance(50) ? roll(0.1, 200.) : 1 + roll(200)), fixed(1 + roll(200))});
        } else {
            chance(20)    ? request(surface.viewport, 2, {uint32_t(-1), uint32_t(-1)})
                : chance(2) ? request(surface.viewport, 2, {uint32_t(roll(3) - 1), uint32_t(roll(3) - 1)})
                            : request(surface.viewport, 2, {uint32_t(1 + roll(400)), uint32_t(1 + roll(400))});
        }
        break;
    case 14: {
        const double scale = 0.5 + roll(8) * 0.25;
        for (const auto &side : sides) {
            side->setSurfaceScale(id, scale);
        }
        break;
    }
    case 15: {
        const bool matrix = chance(30), space = chance(30);
        for (const auto &side : sides) {
            side->setColors(id, matrix, space);
        }
        break;
    }
    }
}

static void changeOrder(int index)
{
    Surface &surface = surfaces[index];
    const int other = roll(surfaces.size());
    if (!surface.child) {
        // The original must never see a circle that it doesn't notice.
        const bool circle = other != index && isPartOf(other, index);
        if (surface.parent < 0 && (!circle || (!surface.orphan && chance(3))) && (other != index || chance(3))) {
            request(subcompositor, 1, {surface.child = next++, surface.id, surfaces[other].id});
            surface.parent = other;
        }
        return;
    }
    switch (roll(8)) {
    case 0: case 1:
        request(surface.child, 1, {uint32_t(roll(300) - 100), uint32_t(roll(300) - 100)});
        break;
    case 2: case 3: case 4:
        // Mostly one that is next to it, or the one they both belong to
        for (int attempt = 0; attempt < 20; ++attempt) {
            const int anchor = roll(surfaces.size());
            if ((anchor != index && surfaces[anchor].child && surfaces[anchor].parent == surface.parent) || anchor == surface.parent || chance(1)) {
                request(surface.child, 2 + roll(2), {surfaces[anchor].id});
                break;
            }
        }
        break;
    case 5: case 6:
        request(surface.child, 4 + roll(2));
        break;
    case 7:
        if (chance(30)) {
            request(std::exchange(surface.child, 0), 0);
            surface.parent = -1;
        }
        break;
    }
}

static void newThings()
{
    if (chance(30) && surfaces.size() < 9) {
        request(compositor, 0, {next});
        surfaces.push_back({next++});
    } else if (chance(4) && surfaces.size() > 1) {
        const int index = roll(surfaces.size());
        request(surfaces[index].id, 0);
        removeSurface(index);
    } else if (regions.size() < 6 && chance(30)) {
        request(compositor, 1, {next});
        regions.push_back(next++);
    } else if (!regions.empty() && chance(70)) {
        const int index = roll(regions.size());
        if (chance(10)) {
            request(regions[index], 0);
            regions.erase(regions.begin() + index);
        } else {
            request(regions[index], chance(75) ? 1 : 2, {uint32_t(roll(200) - 20), uint32_t(roll(200) - 20), uint32_t(roll(300) - 2), uint32_t(roll(300) - 2)});
        }
    } else if (buffers.size() > 5) {
        request(buffers.front(), 0);
        buffers.erase(buffers.begin());
    }
}

static void newBuffer()
{
    static const uint32_t formats[]{0, 0, 0, 0x3231564e, 0x30313050, 0x56555958, 0x34325258};
    const Buffer buffer{1 + roll(chance(10) ? 3 : 300), 1 + roll(300), chance(60), formats[roll(7)]};
    for (const auto &side : sides) {
        side->newBuffer(next, buffer);
    }
    buffers.push_back(next++);
}

static bool compareNotes(int round, const std::function<void(Side &, std::vector<Note> &)> &look)
{
    static std::vector<Note> notes[2];
    for (int i = 0; i < 2; ++i) {
        notes[i].clear();
        look(*sides[i], notes[i]);
    }
    if (notes[0] == notes[1]) {
        return true;
    }
    if (++differences <= 10) {
        const auto [a, b] = std::ranges::mismatch(notes[0], notes[1]);
        const Note none{"nothing", 0, 0}, &x = a == notes[0].end() ? none : *a, &y = b == notes[1].end() ? none : *b;
        printf("round %d, original: %s of %u is %.17g, ours: %s of %u is %.17g\n%s\n", round, x.what, x.id, x.value, y.what, y.id, y.value, sides[1]->told.c_str());
    }
    return false;
}

// Once a program is gone, its things go in an order that partly depends on where they are in memory.
static void sortTheEnd(std::string &told)
{
    size_t at = told.find("ClientConnection says aboutToBeDestroyed\n");
    if (at == std::string::npos) {
        return;
    }
    QByteArrayList lines = QByteArray::fromStdString(told.substr(at)).split('\n');
    std::ranges::sort(lines);
    told.replace(at, told.size(), lines.join('\n').toStdString() + "\n");
}

static bool same(int round)
{
    sortTheEnd(sides[0]->told), sortTheEnd(sides[1]->told);
    if (sides[0]->told != sides[1]->told) {
        if (++differences <= 10) {
            printf("round %d, they say something else:\n--- original\n%s--- ours\n%s\n", round, sides[0]->told.c_str(), sides[1]->told.c_str());
        }
        return false;
    }
    if (sides[0]->told.find("wl_display 1: error") != std::string::npos) {
        return false; // this client is done
    }
    const double x = roll(-20., 400.), y = roll(-20., 400.);
    for (const Surface &surface : surfaces) {
        if (!compareNotes(round, [&](Side &side, std::vector<Note> &notes) { side.look(surface.id, x, y, notes); })) {
            return false;
        }
    }
    return true;
}

static void flush()
{
    if (!requests.empty()) {
        for (const auto &side : sides) {
            side->send(requests);
        }
        requests.clear();
    }
}

static int errors = 0, answers = 0, commits = 0;
static void surfaceStep()
{
    if (surfaces.empty()) {
        request(compositor, 0, {next});
        surfaces.push_back({next++});
        flush();
    }
    const int kind = roll(100), index = roll(surfaces.size());
    if (kind < 40) {
        changeSurface(surfaces[index]);
    } else if (kind < 70) {
        request(surfaces[index].id, 6), ++commits;
    } else if (kind < 82) {
        changeOrder(index);
    } else if (kind < 94) {
        newThings();
    } else if (kind < 99) {
        newBuffer();
    } else if (chance(30)) {
        const double scale = 1 + roll(5) * 0.25;
        for (const auto &side : sides) {
            side->setProgramScale(scale);
        }
    }
    flush();
}

// Starts again after a difference, a mistake of the client, or a while. `more` looks at what else there is.
static void run(const char *name, int rounds, void (*begin)(), void (*step)(), bool (*more)(int))
{
    errors = answers = commits = 0;
    begin();
    for (int round = 0, age = 0; round < rounds; ++round, ++age) {
        sides[0]->told.clear(), sides[1]->told.clear();
        step();
        answers += std::ranges::count(sides[0]->told, '\n');
        if (!same(round) || !more(round) || age > 1500) {
            errors += sides[0]->told.find("wl_display 1: error") != std::string::npos;
            age = 0;
            begin();
        }
    }
    printf("%s: %d requests, %d commits, %d answers and signals, %d clients with a mistake\n", name, rounds, commits, answers, errors);
}

struct Window
{
    uint32_t surface, xdg, role = 0;
    enum Kind { None, Toplevel, Popup, Pip } kind = None, was = None;
    bool configured = false, stale = false;
    uint32_t viewport = 0;
};
static std::vector<Window> windows;
static std::vector<uint32_t> positioners;
static uint32_t shellVersion;

static void words(uint32_t object, uint32_t number, const std::string &text)
{
    const uint32_t length = text.size() + 1, count = (length + 3) / 4;
    requests.insert(requests.end(), {object, uint32_t((12 + count * 4) << 16) | number, length});
    requests.resize(requests.size() + count);
    memcpy(&requests[requests.size() - count], text.c_str(), length);
}

static void startWindows(uint32_t version)
{
    windows.clear(), positioners.clear();
    start();
    shellVersion = version;
    bind(4, "xdg_wm_base", shellVersion);
    bind(5, "xx_pip_shell_v1", 1);
    bind(7, "wl_data_device_manager", 3);
    bind(6, "wl_seat", 5);
    next = 10;
}

static void startWindows() { startWindows(chance(50) ? 6 : 1 + roll(6)); }

// Mostly something that makes sense.
static uint32_t length(int limit) { return chance(1) ? uint32_t(roll(3) - 2) : 1 + roll(limit); }

static void changePositioner()
{
    if (positioners.size() < 5) {
        request(shell, 1, {next});
        positioners.push_back(next++);
        if (chance(90)) {
            request(positioners.back(), 1, {length(300), length(300)});
            request(positioners.back(), 2, {uint32_t(roll(300) - 50), uint32_t(roll(300) - 50), length(100), length(100)});
        }
        return;
    }
    const int index = roll(positioners.size());
    const uint32_t id = positioners[index];
    switch (roll(shellVersion >= 3 ? 10 : 7)) {
    case 0: request(id, 1, {length(300), length(300)}); break;
    case 1: request(id, 2, {uint32_t(roll(300) - 50), uint32_t(roll(300) - 50), length(100), length(100)}); break;
    case 2: request(id, 3, {chance(1) ? uint32_t(dice()) : roll(9)}); break;
    case 3: request(id, 4, {chance(1) ? uint32_t(dice()) : roll(9)}); break;
    case 4: request(id, 5, {chance(20) ? uint32_t(dice()) : roll(64)}); break;
    case 5: request(id, 6, {uint32_t(roll(60) - 30), uint32_t(roll(60) - 30)}); break;
    case 6:
        request(id, 0);
        positioners.erase(positioners.begin() + index);
        break;
    case 7: request(id, 7); break;
    case 8: request(id, 8, {uint32_t(roll(900)), uint32_t(roll(900))}); break;
    case 9: request(id, 9, {uint32_t(roll(900))}); break;
    }
}

static void giveRole(Window &window)
{
    // A surface keeps what it was, so anything else is a mistake.
    const auto kind = window.was != Window::None && !chance(2) ? window.was : Window::Kind(1 + roll(3));
    if (kind == Window::Popup) {
        if (positioners.empty()) {
            return;
        }
        const Window &parent = windows[roll(windows.size())];
        const bool fine = (parent.was != Window::None || chance(2)) && &parent != &window;
        if (!fine && !chance(5)) {
            return;
        }
        request(window.xdg, 2, {next, fine ? parent.xdg : 0, positioners[roll(positioners.size())]});
    } else if (kind == Window::Pip) {
        request(pipShell, 1, {next, window.xdg});
    } else {
        request(window.xdg, 1, {next});
    }
    window.role = next++;
    window.kind = window.was = kind;
    window.stale = false;
}

static void changeRole(Window &window)
{
    const uint32_t id = window.role, serial = roll(500);
    if (window.kind == Window::Popup) {
        if (chance(70) && shellVersion >= 3 && !positioners.empty()) {
            request(id, 2, {positioners[roll(positioners.size())], serial});
        } else if (chance(20)) {
            request(id, 1, {firstSeat, serial});
        }
    } else if (window.kind == Window::Pip) {
        switch (roll(5)) {
        case 0: words(id, 1, std::string(roll(4), 'a')); break;
        case 1: request(id, 2, {windows[roll(windows.size())].surface}); break;
        case 2: request(id, 3, {uint32_t(roll(300)), uint32_t(roll(300)), length(300), length(300)}); break;
        case 3: request(id, 4, {firstSeat, serial}); break;
        case 4: request(id, 5, {firstSeat, serial, roll(chance(5) ? 12 : 3) + 4 * roll(3)}); break;
        }
    } else {
        switch (roll(15)) {
        case 0: {
            const Window &parent = windows[roll(windows.size())];
            request(id, 1, {parent.kind == Window::Toplevel ? parent.role : 0});
            break;
        }
        case 1: words(id, 2, std::string(roll(9), 't')); break;
        case 2: words(id, 3, std::string(roll(9), 'p')); break;
        case 3: request(id, 4, {firstSeat, serial, uint32_t(roll(300)), uint32_t(roll(300))}); break;
        case 4: request(id, 5, {firstSeat, serial}); break;
        case 5: case 6: request(id, 6, {firstSeat, serial, roll(chance(5) ? 12 : 3) + 4 * roll(3)}); break;
        // Often the same for both: a window that can't be resized
        case 7: case 8: request(id, 7, {chance(30) ? 0 : 100 + 50 * roll(5), chance(30) ? 0 : 99 + length(500)}); break;
        case 9: case 10: request(id, 8, {chance(30) ? 0 : 50 + 50 * roll(3), chance(30) ? 0 : length(120)}); break;
        case 11: request(id, 9 + roll(2)); break;
        case 12: request(id, 11, {0}); break;
        case 13: request(id, 12); break;
        case 14: request(id, 13); break;
        }
    }
}

static void windowStep()
{
    if (windows.empty() || (windows.size() < 6 && chance(5))) {
        request(compositor, 0, {next});
        request(shell, 2, {next + 1, next});
        windows.push_back({next, next + 1});
        next += 2;
        flush();
        return;
    }
    const int index = roll(windows.size());
    Window &window = windows[index];
    const int kind = roll(100);
    if (kind < 10) {
        changePositioner();
    } else if (window.kind == Window::None) {
        if (chance(4)) {
            // With nothing in it, or with a part that wants to be asked first
            request(window.xdg, 0), request(window.surface, 0);
            windows.erase(windows.begin() + index);
        } else if (chance(3) && !window.stale) {
            chance(50) ? request(window.xdg, 3, {0, 0, length(300), length(300)}) : request(window.xdg, 4, {uint32_t(roll(500))});
        } else {
            giveRole(window);
        }
    } else if (kind < 35) {
        changeRole(window);
    } else if (kind < 45) {
        chance(70) ? request(window.xdg, 3, {uint32_t(roll(60) - 30), uint32_t(roll(60) - 30), length(300), length(300)}) : request(window.xdg, 4, {uint32_t(roll(500))});
    } else if (kind < 60) {
        const double width = chance(10) ? 0 : roll(0., 900.), height = roll(0., 900.);
        const uint32_t states = roll(1024);
        for (const auto &side : sides) {
            if (kind < 56) {
                side->told += "configure\n";
                side->configure(window.xdg, width, height, states);
            } else {
                side->allow(window.xdg, width, height, states & 15);
            }
        }
        window.configured |= kind < 56;
    } else if (kind < 70) {
        if (window.configured || chance(1)) {
            request(window.surface, 1, {buffers.empty() || chance(15) ? 0 : buffers[roll(buffers.size())], 0, 0});
        }
    } else if (kind < 92) {
        request(window.surface, 6), ++commits;
    } else if (kind < 94) {
        newBuffer();
    } else if (kind < 95) {
        const double scale = 0.5 + roll(8) * 0.25;
        for (const auto &side : sides) {
            side->setSurfaceScale(window.surface, scale);
        }
    } else if (kind < 96) {
        // The original keeps a pointer to a pip that is gone.
        request(window.role, 0);
        window.stale = window.kind == Window::Pip;
        window.kind = Window::None;
    }
    flush();
    for (Window &window : windows) {
        window.configured &= sides[0]->told.find("Interface says resetOccurred") == std::string::npos;
    }
}

static bool sameWindows(int round)
{
    const double x = roll(-50., 100.), y = roll(-50., 100.), width = roll(0., 900.), height = roll(0., 900.);
    return std::ranges::all_of(windows, [&](const Window &window) {
        return compareNotes(round, [&](Side &side, std::vector<Note> &notes) { side.lookWindow(window.xdg, x, y, width, height, notes); });
    });
}

static std::vector<int> fingers, held;
static uint32_t time_, source;
static void startSeat()
{
    fingers.clear(), held.clear();
    start();
    bind(7, "wl_data_device_manager", 3);
    const uint32_t manager = next - 1;
    // Several, as if every part of the program had its own, in different versions
    for (int i = roll(3); i >= 0; --i) {
        const uint32_t seat = next;
        bind(6, "wl_seat", chance(40) ? 11 : 1 + roll(11));
        for (int kind = 0; kind < 3; ++kind) {
            request(seat, kind, {next++});
        }
        if (chance(60)) {
            request(manager, 1, {next++, seat});
        }
    }
    request(manager, 0, {next});
    words(source = next++, 0, "text/plain");
    flush();
    if (chance(20)) {
        return;
    }
    // A window with two parts, so that the pointer has somewhere to go
    for (int i = 0; i < 3; ++i) {
        request(compositor, 0, {next});
        surfaces.push_back({next++});
        flush();
        for (const auto &side : sides) {
            side->newBuffer(next, Buffer{i ? 100 : 300, i ? 80 : 300, true, 0});
        }
        buffers.push_back(next++);
        if (Surface &part = surfaces[i]; i) {
            request(subcompositor, 1, {part.child = next++, part.id, surfaces[part.parent = 0].id});
            request(part.child, 1, {i * 120 - 80, 100}), request(part.child, 5);
        }
        request(surfaces[i].id, 1, {buffers.back(), 0, 0}), request(surfaces[i].id, 6);
    }
    request(surfaces[0].id, 6);
    flush();
}

static void seatStep()
{
    if (surfaces.empty() || chance(15)) {
        return surfaceStep();
    }
    static const double turns[]{0, 15, -15, 5, -5, 0.5, -2.25, 100};
    static const int units[]{0, 0, 120, -120, 40, -40, 15, 240, 7};
    const uint32_t surface = surfaces[chance(70) ? 0 : roll(surfaces.size())].id;
    Input input{Input::Kind(roll(int(Input::CancelDrag) + 1)), surface, double(roll(300) - 30), roll(-30., 300.)};
    if (chance(50)) {
        input.kind = chance(50) ? Input::Button : chance(30) ? Input::Axis : Input::Motion; // what this is about
    }
    input.on = chance(45);
    const int button = 0x110 + roll(chance(80) ? 3 : 17);
    switch (input.kind) {
    case Input::Enter: input.a = roll(50), input.b = roll(50); break;
    case Input::Button:
        // Mostly one after the other: as long as any is down, the pointer stays with the same surface.
        input.a = button;
        if (input.on = held.empty() ? chance(90) : chance(10); input.on) {
            held.push_back(button);
        } else if (!held.empty()) {
            input.a = held.back();
            std::erase(held, input.a);
        }
        break;
    case Input::QtButton: input.a = chance(90) ? 1 << roll(chance(70) ? 5 : 32) : int(dice()); break;
    case Input::Axis: input.x = turns[roll(8)], input.a = units[roll(9)], input.b = roll(2), input.c = roll(5); break;
    case Input::Time: input.a = time_ += roll(chance(80) ? 300 : 5000); break;
    case Input::Focus: input.surface = chance(20) ? 0 : surface, input.a = roll(200), input.b = roll(200); break;
    case Input::Key: input.a = roll(6), input.b = roll(3); break;
    case Input::Modifiers: input.a = roll(3), input.b = roll(2), input.c = roll(2); break;
    case Input::Down:
        input.a = roll(1000);
        if (std::ranges::contains(fingers, input.a)) {
            return;
        }
        fingers.push_back(input.a), input.b = roll(50), input.c = roll(50);
        break;
    case Input::Move: input.a = fingers.empty() || chance(3) ? 5000 : fingers[roll(fingers.size())]; break;
    case Input::Up:
        if (input.a = 5000; !fingers.empty()) {
            input.a = fingers.back(), fingers.pop_back();
        }
        break;
    case Input::Cancel: fingers.clear(); break;
    case Input::Drag: input.a = button, input.b = chance(20) ? 2 : 1; break;
    case Input::Target: input.surface = chance(30) ? 0 : surface; break;
    case Input::Wish: {
        // No surface: an error may end the program here, and take its surfaces along.
        input.surface = 0, input.a = roll(4), input.b = chance(3) ? 1 << roll(3) : -1;
        if (chance(50)) {
            request(source, 2, {chance(1) ? 8 : roll(8)});
        }
        if (const uint32_t offer = sides[0]->offer(); offer && offer == sides[1]->offer()) {
            request(offer, 4, {roll(8), chance(20) ? 0 : 1 << roll(3)});
            if (chance(40)) {
                words(offer, 0, "text/plain");
                // The serial comes before the text.
                requests.insert(requests.end() - 4, 5), requests[requests.size() - 6] += 4 << 16;
            }
        }
        flush();
        break;
    }
    default: break;
    }
    for (const auto &side : sides) {
        side->input(input);
        if (input.kind == Input::QtButton && input.on) {
            input.on = false, side->input(input), input.on = true;
        }
    }
}

static bool sameSeat(int round)
{
    return compareNotes(round, [](Side &side, std::vector<Note> &notes) { side.lookSeat(notes); });
}

static void send(Side &side)
{
    side.told.clear();
    side.send(requests);
}

// Only for ours: see the top.
static void circles(bool gone)
{
    start();
    Side &side = *sides[1];
    for (uint32_t id = 10; id < 14; ++id) {
        request(compositor, 0, {id - 4});
    }
    // 6 in 7 in 8 in 9
    for (uint32_t child = 6; child < 9; ++child) {
        request(subcompositor, 1, {child + 4, child, child + 1});
    }
    send(side);
    bool fine = side.told.find("error") == std::string::npos;
    requests.clear();
    // Once in the middle, and once at the top after what it was a part of is gone
    if (gone) {
        request(9, 0);
    }
    request(subcompositor, 1, {13, 8, 6});
    send(side);
    requests.clear();
    fine &= side.told.find("wl_surface@8 is an ancestor of parent") != std::string::npos;
    differences += !fine;
    printf("a circle of surfaces: %s\n", fine ? "refused" : side.told.c_str());
}

// Only for ours as well.
static void twice()
{
    start();
    Side &side = *sides[1];
    request(compositor, 0, {6}), request(compositor, 0, {7}), request(compositor, 0, {8});
    request(subcompositor, 1, {9, 7, 6}), request(subcompositor, 1, {10, 8, 7}); // 8 in 7 in 6
    send(side);
    requests.clear();
    side.newBuffer(11, Buffer{30, 40, true, 0}), side.newBuffer(12, Buffer{50, 60, true, 0});
    for (uint32_t buffer : {11, 12}) {
        request(8, 1, {buffer, 0, 0}), request(8, 6), request(7, 6);
    }
    request(6, 6);
    request(10, 0);
    send(side);
    requests.clear();
    std::vector<Note> notes;
    side.look(8, 0, 0, notes);
    const bool fine = notes[0].value == 50 && notes[1].value == 60;
    differences += !fine;
    printf("two commits that wait for the same parent: the surface is %gx%g, expected 50x60\n", notes[0].value, notes[1].value);
}

// Only for ours, too: windows of which a part is gone.
static void gone()
{
    enum { Surface = 10, Xdg, Positioner, Role };
    const auto grab = [] { request(Role, 1, {firstSeat, 5}), request(Role, 2, {Positioner, 5}); };
    const auto ack = [] { request(Xdg, 4, {5}); };
    const auto toplevel = [] { request(Xdg, 1, {Role}); };
    const auto popup = [] { request(Xdg, 2, {Role, 0, Positioner}); };
    const auto pip = [] { request(pipShell, 1, {Role, Xdg}); };
    const struct { const char *what; std::function<void()> role; uint32_t gone; std::function<void()> then; const char *answer; } cases[]{
        {"a pip without its xdg_surface", pip, Xdg, [] { request(Role, 3, {1, 1, 1, 1}), request(Role, 4, {firstSeat, 5}); }, nullptr},
        {"an xdg_surface after its pip", pip, Role, ack, "xdg_surface must have a role"},
        {"a pip without its surface", pip, Surface, [&] { ack(), request(Role, 3, {1, 1, 1, 1}); }, nullptr},
        {"a window without its surface", toplevel, Surface, ack, nullptr},
        {"a popup without its surface", popup, Surface, grab, nullptr},
        {"a new window without a surface", [] {}, Surface, toplevel, "the wl_surface has been destroyed"},
        {"a new popup without a surface", [] {}, Surface, popup, "the wl_surface has been destroyed"},
        {"a new pip without a surface", [] {}, Surface, pip, "the wl_surface has been destroyed"},
    };
    int wrong = 0;
    for (const auto &it : cases) {
        startWindows(6);
        request(compositor, 0, {Surface}), request(shell, 2, {Xdg, Surface}), request(shell, 1, {Positioner});
        request(Positioner, 1, {10, 10}), request(Positioner, 2, {0, 0, 10, 10});
        it.role();
        request(it.gone, 0);
        it.then();
        send(*sides[1]);
        requests.clear();
        const auto &told = sides[1]->told;
        if (it.answer ? told.find(it.answer) == std::string::npos : told.find("error") != std::string::npos) {
            printf("%s:\n%s\n", it.what, told.c_str());
            ++wrong;
        }
    }
    differences += wrong;
    printf("windows of which a part is gone: %zu, wrong: %d\n", std::size(cases), wrong);
}

static void times()
{
    const auto both = [](const char *name) {
        double spent[2];
        for (int i = 0; i < 2; ++i) {
            sides[i]->quiet = true;
            spent[i] = nanoseconds([&]() {
                sides[i]->send(requests);
            });
            sides[i]->quiet = false;
        }
        requests.clear();
        printTimes(name, spent[0], spent[1]);
    };
    printTimesHeader();
    start();
    compositorVersion = 6;
    requests.clear();
    next = 3;
    request(1, 1, {2});
    bind(1, "wl_compositor", 6), bind(2, "wl_subcompositor", 1), bind(3, "wp_viewporter", 1);
    for (int i = 0; i < 4; ++i) {
        request(compositor, 0, {next++}); // 6 to 9
    }
    request(compositor, 1, {next++}); // 10
    request(10, 1, {10, 10, 200, 200}), request(10, 1, {0, 50, 300, 20});
    request(subcompositor, 1, {next++, 7, 6}), request(subcompositor, 1, {next++, 8, 6}), request(subcompositor, 1, {next++, 9, 6}); // 11 to 13
    flush();
    for (int i = 0; i < 2; ++i) {
        for (const auto &side : sides) {
            side->newBuffer(next, Buffer{1920, 1080, true, 0});
        }
        ++next; // 14, 15
    }
    request(6, 1, {14, 0, 0}), request(6, 9, {0, 0, 1920, 1080}), request(6, 6), request(6, 1, {15, 0, 0}), request(6, 9, {10, 10, 20, 20}), request(6, 6);
    both("two frames of a window");
    request(6, 5, {10}), request(6, 4, {10}), request(6, 8, {2});
    flush();
    request(6, 1, {14, 0, 0}), request(6, 2, {5, 5, 20, 20}), request(6, 2, {50, 50, 20, 20}), request(6, 2, {100, 5, 20, 20}), request(6, 6);
    both("a frame with regions");
    request(11, 2, {8}), request(12, 3, {6}), request(13, 2, {6}), request(11, 3, {9});
    both("moving surfaces up and down");

    startWindows(6);
    request(compositor, 0, {10}), request(shell, 2, {11, 10}), request(11, 1, {12});
    request(shell, 1, {13}), request(13, 1, {100, 100}), request(13, 2, {0, 0, 10, 10});
    flush();
    for (const auto &side : sides) {
        side->configure(11, 640, 480, 3);
    }
    request(13, 3, {7}), request(13, 4, {8}), request(13, 5, {63});
    both("setting up a popup");
    request(12, 8, {100, 100}), request(12, 7, {900, 900}), request(11, 3, {5, 5, 600, 400}), request(11, 4, {5}), request(10, 6);
    both("a commit of a window");
    request(12, 6, {firstSeat, 5, 9});
    both("resizing a window");
    const auto compare = [](const char *name, const std::function<void(Side &)> &f) {
        double spent[2];
        for (int i = 0; i < 2; ++i) {
            sides[i]->quiet = true;
            spent[i] = nanoseconds([&]() { f(*sides[i]); });
            sides[i]->quiet = false;
        }
        printTimes(name, spent[0], spent[1]);
    };
    compare("telling a window its size", [](Side &side) { side.configure(11, 640, 480, 0x1f3); });

    start();
    for (uint32_t version : {11, 7, 1}) {
        const uint32_t seat = next;
        bind(6, "wl_seat", version);
        request(seat, 0, {next++});
    }
    const uint32_t surface = next++;
    request(compositor, 0, {surface});
    flush();
    for (const auto &side : sides) {
        side->newBuffer(next, Buffer{500, 500, true, 0});
    }
    request(surface, 1, {next, 0, 0}), request(surface, 6);
    flush();
    for (const auto &side : sides) {
        side->input({.kind = Input::Enter, .surface = surface, .x = 10, .y = 10});
    }
    compare("a click", [](Side &side) {
        side.input({.kind = Input::Button, .a = 0x110, .on = true});
        side.input({.kind = Input::Button, .a = 0x110, .on = false});
    });
    compare("a wheel in small steps", [](Side &side) { side.input({.kind = Input::Axis, .x = 5, .a = 40, .b = 1, .c = 1}); });
    compare("two fingers on a touchpad", [](Side &side) { side.input({.kind = Input::Axis, .x = 1.5, .b = 1, .c = 2}); });
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    sides[0] = original(), sides[1] = ours();
    static QSignalSpyCallbackSet spy{[](QObject *from, int signal, void **values) {
        if (current) {
            current->heard(from, signal, values);
        }
    }, nullptr, nullptr, nullptr};
    qt_register_signal_spy_callbacks(&spy);
    const int rounds = argc > 1 ? atoi(argv[1]) : 300000;
    const auto nothing = [](int) { return true; };
    run("surfaces", rounds, start, surfaceStep, nothing);
    run("windows", rounds, startWindows, windowStep, sameWindows);
    run("seat", rounds, startSeat, seatStep, sameSeat);
    surfaces.clear();
    circles(false), circles(true), twice(), gone();
    times();
    qt_register_signal_spy_callbacks(nullptr);
    sides[0].reset(), sides[1].reset();
    printf("differences: %d\n", differences);
    return differences != 0;
}
