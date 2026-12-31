// Compares KWin's original recordings of windows, screens and areas with ours: another program agrees on formats, sizes and
// modifiers or changes its mind, buffers come and go, frames are due, the mouse pointer moves, and what is recorded changes
// its size or goes away. Both sides have to offer the same to PipeWire, byte for byte, try the same buffers on the graphics
// card, and put the same into every frame. PipeWire, the graphics card and the source are made up below and in
// cast-world.h. The file is whole. See tests/facet/compare.sh.
//
// These things are wrong with the original, and compare.sh repairs them there too:
// - If the other program doesn't name the highest rate, it reads one from memory that nobody has written to, or takes the one
//   from the last time.
// - It takes a modifier for a list even if it's a single number, which gives a length below zero: then it reads until it
//   crashes.
// - High rates don't fit into 32 bits and become low ones, and one below 0.001 per second becomes 0, by which it then divides.
// - If there is no room for all parts of the picture that are new, it leaves some out, and the other program shows old ones.
// - A mouse pointer in the picture stays there after it has left what is recorded, until something else is new.
// - If OpenGL couldn't read the picture, it says that what was in the memory before is a new one.
#include "cast.h"

#include <spa/buffer/meta.h>
#include <spa/param/video/format-utils.h>
#include <spa/pod/builder.h>

#include <QLoggingCategory>

#include <drm_fourcc.h>
#include <map>

Q_LOGGING_CATEGORY(KWIN_SCREENCAST, "cast", QtFatalMsg)

// A buffer with everything around it that PipeWire can add
struct Buffer
{
    pw_buffer outer{};
    spa_buffer inner{};
    spa_data datas[6]{};
    spa_chunk chunks[6]{};
    spa_meta metas[4]{};
    std::vector<quint64> room[4];
    void add(uint32_t type, uint32_t size)
    {
        auto &there = room[inner.n_metas];
        there.assign(size / 8 + 1, 0);
        metas[inner.n_metas++] = {.type = type, .size = size, .data = there.data()};
    }
    explicit Buffer(uint32_t type)
    {
        for (int i = 0; i < 6; ++i) {
            datas[i].type = type, datas[i].chunk = &chunks[i];
        }
        inner.n_datas = 6, inner.datas = datas, inner.metas = metas;
        if (roll(5)) {
            add(SPA_META_Cursor, sizeof(spa_meta_cursor) + sizeof(spa_meta_bitmap) + 256 * 256 * 4);
        }
        if (roll(5)) {
            add(SPA_META_VideoDamage, sizeof(spa_meta_region) * (roll(3) ? 16 : roll(17)) + roll(3));
        }
        if (roll(5)) {
            add(SPA_META_Header, sizeof(spa_meta_header));
        }
        if (roll(2)) {
            add(SPA_META_SyncTimeline, sizeof(spa_meta_sync_timeline));
        }
        outer.buffer = &inner;
    }
    void tell(const char *what)
    {
        did(what, chunks[0].flags);
        if (quiet) {
            return;
        }
        for (uint32_t i = 0; i < inner.n_metas; ++i) {
            size_t size = metas[i].size;
            if (metas[i].type == SPA_META_Cursor) {
                // The rest was never touched
                const auto bitmap = reinterpret_cast<const spa_meta_bitmap *>(reinterpret_cast<const spa_meta_cursor *>(metas[i].data) + 1);
                size = std::min<size_t>(size, sizeof(spa_meta_cursor) + sizeof(spa_meta_bitmap) + bitmap->size.height * bitmap->stride);
            }
            did("said with it", QString::fromLatin1(QByteArray(static_cast<const char *>(metas[i].data), size).toHex()));
        }
    }
};

static void tell(const char *what, const spa_pod **params, uint32_t count)
{
    did(what, count);
    if (!quiet) {
        for (uint32_t i = 0; i < count; ++i) {
            did("offer", params[i] ? QString::fromLatin1(QByteArray(reinterpret_cast<const char *>(params[i]), SPA_POD_SIZE(params[i])).toHex()) : QStringLiteral("none"));
        }
    }
}

extern "C" {
pw_stream *pw_stream_new(pw_core *, const char *name, pw_properties *)
{
    did("stream", QString::fromUtf8(name));
    return theStream = new pw_stream;
}
void pw_stream_add_listener(pw_stream *stream, spa_hook *, const pw_stream_events *events, void *data) { stream->events = events, stream->data = data; }
int pw_stream_connect(pw_stream *stream, spa_direction direction, uint32_t target, pw_stream_flags flags, const spa_pod **params, uint32_t count)
{
    did("connect", direction, target, flags);
    tell("params", params, count);
    stream->state = world.connects ? PW_STREAM_STATE_CONNECTING : PW_STREAM_STATE_UNCONNECTED;
    return world.connects ? 0 : -1;
}
int pw_stream_update_params(pw_stream *, const spa_pod **params, uint32_t count) { return tell("new params", params, count), 0; }
uint32_t pw_stream_get_node_id(pw_stream *) { return 42; }
const pw_properties *pw_stream_get_properties(pw_stream *) { return nullptr; }
int pw_properties_fetch_uint64(const pw_properties *, const char *, uint64_t *value) { return *value = 77, 0; }
const char *pw_stream_state_as_string(pw_stream_state) { return ""; }
pw_stream_state pw_stream_get_state(pw_stream *stream, const char **error)
{
    *error = stream->error;
    return stream->state;
}
pw_buffer *pw_stream_dequeue_buffer(pw_stream *stream)
{
    did("dequeue", stream->free.size());
    if (stream->free.empty()) {
        return nullptr;
    }
    Buffer *buffer = stream->free.front();
    stream->free.erase(stream->free.begin());
    return &buffer->outer;
}
static Buffer *own(pw_stream *stream, pw_buffer *buffer) { return *std::ranges::find(stream->buffers, buffer, [](Buffer *other) { return &other->outer; }); }
int pw_stream_queue_buffer(pw_stream *stream, pw_buffer *buffer)
{
    own(stream, buffer)->tell("queue");
    stream->free.push_back(own(stream, buffer));
    return 0;
}
int pw_stream_return_buffer(pw_stream *stream, pw_buffer *buffer) { return own(stream, buffer)->tell("return"), stream->free.push_back(own(stream, buffer)), 0; }
void pw_stream_destroy(pw_stream *stream)
{
    did("destroy");
    for (Buffer *buffer : stream->buffers) {
        if (stream->events) {
            stream->events->remove_buffer(stream->data, &buffer->outer);
        }
        delete buffer;
    }
    delete stream;
    theStream = nullptr;
}
}

static void setState(pw_stream_state state)
{
    const auto old = std::exchange(theStream->state, state);
    theStream->error = state == PW_STREAM_STATE_ERROR || !roll(3) ? "error" : nullptr;
    theStream->events->state_changed(theStream->data, old, state, theStream->error);
}
static void addBuffer(uint32_t type)
{
    auto buffer = new Buffer(type);
    theStream->buffers.push_back(buffer), theStream->free.push_back(buffer);
    theStream->events->add_buffer(theStream->data, &buffer->outer);
}
static void removeBuffer(size_t which)
{
    Buffer *buffer = theStream->buffers[which];
    theStream->events->remove_buffer(theStream->data, &buffer->outer);
    std::erase(theStream->buffers, buffer), std::erase(theStream->free, buffer);
    delete buffer;
}

static const quint64 unsaid = (1ull << 56) - 1;
static quint64 modifier() { return roll(5) ? roll(6) : unsaid; }

// What the other program answers
static void choose(uint32_t id, bool there, uint32_t format, spa_rectangle size, std::optional<spa_fraction> rate, std::optional<std::vector<quint64>> modifiers, bool list)
{
    alignas(8) uint8_t room[4096];
    spa_pod_builder b = SPA_POD_BUILDER_INIT(room, sizeof(room));
    spa_pod_frame f[2];
    spa_pod_builder_push_object(&b, &f[0], SPA_TYPE_OBJECT_Format, SPA_PARAM_Format);
    spa_pod_builder_add(&b, SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video), SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw), SPA_FORMAT_VIDEO_format, SPA_POD_Id(format), SPA_FORMAT_VIDEO_size, SPA_POD_Rectangle(&size), 0);
    if (rate) {
        spa_pod_builder_add(&b, SPA_FORMAT_VIDEO_maxFramerate, SPA_POD_Fraction(&*rate), 0);
    }
    if (modifiers) {
        spa_pod_builder_prop(&b, SPA_FORMAT_VIDEO_modifier, SPA_POD_PROP_FLAG_MANDATORY);
        if (list) {
            spa_pod_builder_push_choice(&b, &f[1], modifiers->size() == 1 ? SPA_CHOICE_None : SPA_CHOICE_Enum, 0);
            for (quint64 modifier : *modifiers) {
                spa_pod_builder_long(&b, modifier);
            }
            spa_pod_builder_pop(&b, &f[1]);
        } else {
            spa_pod_builder_long(&b, modifiers->front());
        }
    }
    auto pod = static_cast<const spa_pod *>(spa_pod_builder_pop(&b, &f[0]));
    theStream->events->param_changed(theStream->data, id, there ? pod : nullptr);
}

static const uint32_t formats[] = {DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888, DRM_FORMAT_ABGR8888, DRM_FORMAT_NV12, DRM_FORMAT_RGB888, DRM_FORMAT_RGBA8888, DRM_FORMAT_R8};

static void makeWorld()
{
    world = {};
    world.context = roll(20), world.current = true, world.core = roll(20), world.connects = roll(20);
    world.stubborn = roll(3) ? 1000 : 2 + roll(5);
    world.timelines = roll(2), world.nvidia = !roll(3), world.software = !roll(3);
    world.refresh = roll(4) ? 60000 : roll(400000);
    world.format = roll(3) ? formats[0] : formats[roll(std::size(formats))];
    for (uint32_t format : formats) {
        if (roll(3)) {
            std::vector<quint64> modifiers;
            // So many don't fit into the buffer for the offers
            const bool many = !roll(50);
            for (int i = many ? 150 + roll(150) : roll(6); i > 0; --i) {
                const quint64 next = many ? 100 + i : modifier();
                if (!std::ranges::contains(modifiers, next)) {
                    modifiers.push_back(next);
                }
            }
            world.formats.emplace_back(format, modifiers);
        }
    }
    if (!roll(8)) {
        world.formats.clear();
    }
    world.size = roll(5) ? QSize(1 + roll(3000), 1 + roll(2000)) : QSize(1920, 1080);
    world.scale = roll(2) ? 1 : roll(0.5, 3.0);
    world.follows = !roll(4);
    world.pointer = roll(15), world.pointerThere = roll(2);
    world.tip = {roll(0.0, 20.0), double(roll(9))}, world.origin = {roll(-500.0, 500.0), double(roll(100))};
    world.pointerSize = roll(9) ? QSizeF(roll(48), roll(0.0, 48.0)) : QSizeF(roll(400), roll(400));
    if (roll(8)) {
        world.image = QImage(1 + roll(30), 1 + roll(30), QImage::Format_ARGB32_Premultiplied);
        for (int y = 0; y < world.image.height(); ++y) {
            for (int x = 0; x < world.image.width(); ++x) {
                world.image.setPixelColor(x, y, QColor(roll(256), roll(256), roll(256), roll(256)));
            }
        }
    }
}

static QRect somewhere() { return {roll(9) * 100 - 400, roll(5) * 100 - 200, roll(8) * 100, roll(8) * 100}; }

// One recording from its beginning to its end
static void record(Side &side, unsigned seed)
{
    dice.seed(seed);
    makeWorld();
    const int modes[] = {1, 2, 4, 4, 0};
    side.begin(modes[roll(5)]);
    qint64 time = 0;
    for (int step = 10 + roll(80); step > 0 && side.alive(); --step) {
        time += roll(100000);
        const uint32_t kinds[] = {1 << SPA_DATA_MemFd, 1 << SPA_DATA_DmaBuf, 1 << SPA_DATA_DmaBuf | 1 << SPA_DATA_MemFd, 0};
        switch (const int what = roll(40)) {
        case 0:
            setState(PW_STREAM_STATE_PAUSED);
            break;
        case 1:
            setState(roll(8) ? PW_STREAM_STATE_ERROR : PW_STREAM_STATE_UNCONNECTED);
            break;
        case 2 ... 4:
            if (theStream->state != PW_STREAM_STATE_STREAMING) {
                setState(PW_STREAM_STATE_STREAMING);
            }
            break;
        case 5 ... 9: {
            std::optional<std::vector<quint64>> modifiers;
            if (roll(4)) {
                modifiers.emplace();
                for (int i = 1 + (roll(2) ? 0 : roll(6)); i > 0; --i) {
                    modifiers->push_back(modifier());
                }
            }
            std::optional<spa_fraction> rate;
            if (roll(3)) {
                rate = SPA_FRACTION(roll(5) ? uint32_t(roll(200)) : uint32_t(dice()), roll(5) ? 1u : uint32_t(roll(3000)));
            }
            const spa_rectangle size = roll(2) ? SPA_RECTANGLE(uint32_t(world.size.width()), uint32_t(world.size.height())) : roll(20) ? SPA_RECTANGLE(1u + roll(4000), 1u + roll(3000)) : SPA_RECTANGLE(uint32_t(dice()), uint32_t(dice()));
            const bool list = !modifiers || modifiers->size() > 1 || roll(2);
            choose(roll(20) ? SPA_PARAM_Format : SPA_PARAM_Props, roll(20), roll(3) ? SPA_VIDEO_FORMAT_BGRA : roll(30), size, rate, modifiers, list);
            break;
        }
        case 10 ... 12:
            if (theStream->buffers.size() < 5) {
                addBuffer(kinds[roll(7) ? roll(3) : 3]);
            }
            break;
        case 13:
            if (!theStream->buffers.empty()) {
                removeBuffer(roll(theStream->buffers.size()));
            }
            break;
        case 14:
            world.pointerThere = roll(2);
            break;
        case 15:
            world.size = {roll(4000), roll(3000)};
            break;
        case 16:
            world.scale = roll(0.5, 3.0), world.refresh = roll(200000);
            break;
        case 17:
            side.act(Deal::PointerChanged, time);
            break;
        case 18:
            if (!roll(6)) {
                const Deal ends[] = {Deal::SourceClosed, Deal::CoreFailed, Deal::CardGone, Deal::Close};
                side.act(ends[roll(4)], time);
            } else if (!roll(6)) {
                world.current = false;
            }
            break;
        case 19:
            side.act(Deal::OtherCardGone, time);
            break;
        case 20 ... 23:
            world.pointerAt = {roll(-1000.0, 3000.0), double(roll(2000))};
            side.act(Deal::PointerMoved, time);
            break;
        default:
            side.act(what < 30 ? Deal::Frame : Deal::Vblank, time);
            break;
        }
    }
    side.end();
    for (int i = roll(4); i > 0; --i) {
        world.screens.push_back({somewhere(), uint32_t(dice()) >> roll(32), roll(20) ? roll(0.5, 3.0) : NAN});
    }
    for (int i = 0; i < 4; ++i) {
        const auto [rate, scale] = side.best(somewhere());
        did("best", rate, scale);
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 30000;
    QLoggingCategory::setFilterRules(QStringLiteral("default.warning=false")); // Qt has a lot to say about pointers without a size
    const auto before = makeBefore(), after = makeAfter();
    size_t all = 0;
    std::map<std::string_view, size_t> kinds;
    for (int round = 0; round < rounds; ++round) {
        deeds.clear();
        record(*before, round);
        const auto old = std::exchange(deeds, {});
        record(*after, round);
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
    printf("%d recordings with %zu calls of %zu kinds:", rounds, all, kinds.size());
    for (const auto &[what, count] : kinds) {
        printf(" %.*s %zu,", int(what.size()), what.data(), count);
    }
    printf("\n%d differ\n", differences);

    quiet = true;
    printTimesHeader();
    double times[2][3];
    for (Side *side : {before.get(), after.get()}) {
        double *time = times[side == after.get()];
        dice.seed(1);
        do {
            makeWorld();
        } while (!world.context || !world.core || !world.connects || !world.image.isNull());
        world.stubborn = 1 << 30, world.pointer = world.pointerThere = true, world.follows = false, world.size = {1920, 1080};
        world.formats = {{DRM_FORMAT_ARGB8888, {1, 2, 3, 4, 5, 6, 7, 8, unsaid}}}, world.format = DRM_FORMAT_ARGB8888;
        side->begin(4);
        *time++ = nanoseconds([] {
            choose(SPA_PARAM_Format, true, SPA_VIDEO_FORMAT_BGRA, SPA_RECTANGLE(1920, 1080), SPA_FRACTION(60, 1), std::vector<quint64>{3, 4, 5, 6}, true);
            choose(SPA_PARAM_Format, true, SPA_VIDEO_FORMAT_BGRA, SPA_RECTANGLE(1920, 1080), SPA_FRACTION(60, 1), {}, true);
        });
        for (int i = 0; i < 3; ++i) {
            addBuffer(1 << SPA_DATA_MemFd);
        }
        setState(PW_STREAM_STATE_STREAMING);
        for (Deal deal : {Deal::Frame, Deal::PointerMoved}) {
            *time++ = nanoseconds([&] {
                world.size = {1920, 1080};
                side->act(deal, 1);
                side->act(Deal::Vblank, 1);
            });
        }
        side->end();
    }
    const char *names[] = {"agree on a format", "a frame", "a frame for the pointer"};
    for (int i = 0; i < 3; ++i) {
        printTimes(names[i], times[0][i], times[1][i]);
    }
    return differences != 0;
}
