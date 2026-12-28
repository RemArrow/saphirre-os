// Compares KWin's original vertex buffers with ours: where vertices go in a buffer that the graphics card still reads, when
// it waits, when a buffer is too small, and what is drawn from it. Both work with a made-up OpenGL, and all calls and
// everything in the buffers have to be the same.
// One mistake of the original is corrected on its side too, in compare.sh: the buffer with the corners of squares starts with
// none and doubles that, so it stays empty and OpenGL reads behind its end. When it isn't empty, not all of it is uploaded.
#include "opengl.h"

#define MADE_UP \
    class EglContext; \
    class GLPlatform \
    { \
    public: \
        bool copies; \
        bool preferBufferSubData() const { return copies; } \
    }; \
    class GLFramebuffer \
    { \
    public: \
        QSize area; \
        QSize size() const { return area; } \
        static inline GLFramebuffer *current = nullptr; \
        static GLFramebuffer *currentFramebuffer() { return current; } \
    }; \
    class IndexBuffer; \
    class GLVertexBuffer; \
    class EglContext \
    { \
    public: \
        bool maps; \
        GLPlatform platform; \
        IndexBuffer *corners = nullptr; \
        static inline EglContext *current = nullptr; \
        static EglContext *currentContext() { return current; } \
        bool isCompatibleWith(EglContext *other) const { return other->maps == maps; } \
        const GLPlatform *glPlatform() const { return &platform; } \
        bool hasMapBufferRange() const { return maps; } \
        IndexBuffer *indexBuffer() const { return corners; } \
        GLVertexBuffer *streamingVbo() const { return nullptr; } \
    };

#undef Q_ASSERT
#define Q_ASSERT(condition)

#define KWin Original
#include "original/core/region.h"
#include "original/opengl/glvertexbuffer.h"
#undef KWin
#include "core/region.h"
#include "facet/vertices.h"
#include "opengl/glvertexbuffer.h"

#include <QColor>
#include <QVector4D>
#include <bitset>
#include <deque>

Q_LOGGING_CATEGORY(KWIN_OPENGL, "opengl")

#undef glGenBuffers
#undef glDeleteBuffers
#undef glBindBuffer
#undef glBufferData
#undef glBufferSubData
#undef glBufferStorage
#undef glMapBufferRange
#undef glUnmapBuffer
#undef glGetSynciv
#undef glClientWaitSync
#undef glDeleteSync
#undef glFenceSync
#undef glVertexAttribPointer
#undef glEnableVertexAttribArray
#undef glDisableVertexAttribArray
#undef glDrawArrays
#undef glDrawElementsBaseVertex
#undef glScissor
#define glGenBuffers(count, names) giveNames("generate", count, names)
#define glDeleteBuffers(count, names) takeNames("delete", count, names)
#define glVertexAttribPointer(...) told("pointer", __VA_ARGS__)
#define glEnableVertexAttribArray(...) told("enable", __VA_ARGS__)
#define glDisableVertexAttribArray(...) told("disable", __VA_ARGS__)
#define glDrawArrays(...) told("draw", __VA_ARGS__)
#define glDrawElementsBaseVertex(mode, count, type, offset, base) told("elements", mode, count, type, base)
#define glScissor(...) told("scissor", __VA_ARGS__)

static void glBindBuffer(GLenum target, GLuint name)
{
    told("bind", target, name);
    if (target == GL_ARRAY_BUFFER) {
        card->bound = name;
    }
}
static void glBufferData(GLenum target, size_t size, const void *data, GLenum usage)
{
    told("data", target, size, contents(data, size), usage);
    if (target == GL_ARRAY_BUFFER) {
        card->memory[card->bound].assign(size, 0);
    }
}
static void glBufferSubData(GLenum target, size_t offset, size_t size, const void *data)
{
    told("part", target, offset, size, contents(data, size));
}
static void glBufferStorage(GLenum target, size_t size, const void *, GLbitfield flags)
{
    told("storage", target, size, flags);
    card->memory[card->bound].assign(size, 0);
}
static void *glMapBufferRange(GLenum target, size_t offset, size_t size, GLbitfield access)
{
    told("map", target, offset, size, access);
    auto &memory = card->memory[card->bound];
    if (offset + size > memory.size()) {
        told("behind the end");
        return nullptr;
    }
    return memory.empty() ? nullptr : memory.data() + offset;
}
static void glUnmapBuffer(GLenum target)
{
    const auto &memory = card->memory[card->bound];
    told("unmap", target, contents(memory.data(), memory.size()));
}

static size_t numberOf(GLsync sync)
{
    if (!card->fences.contains(size_t(sync))) {
        told("a fence that isn't there", size_t(sync));
    }
    return size_t(sync);
}
static GLsync glFenceSync(GLenum, GLbitfield)
{
    const size_t fence = card->lucky(40) ? 0 : ++card->names;
    told("fence", fence);
    if (fence) {
        card->fences.insert(fence);
    }
    return GLsync(fence);
}
static void glGetSynciv(GLsync sync, GLenum, int, void *, GLint *value)
{
    told("ask", numberOf(sync));
    *value = card->lucky(2) ? GL_SIGNALED : GL_UNSIGNALED;
}
static GLenum glClientWaitSync(GLsync sync, GLbitfield flags, GLuint64 timeout)
{
    told("wait", numberOf(sync), flags, timeout);
    const GLenum answers[] = {GL_TIMEOUT_EXPIRED, GL_WAIT_FAILED};
    return card->lucky(10) ? answers[card->luck() % 2] : card->lucky(2) ? GL_ALREADY_SIGNALED : GL_CONDITION_SATISFIED;
}
// Together with a buffer, it doesn't matter which goes first.
static void glDeleteSync(GLsync sync)
{
    card->passed.push_back(numberOf(sync));
    card->fences.erase(size_t(sync));
}

namespace Original
{
MADE_UP
#include "vertices-old-corners.inc"
#include "vertices-old.inc"
}
namespace KWin
{
MADE_UP
#include "vertices-new-corners.inc"
#include "vertices-new.inc"
}

template<typename Buffer, typename Corners, typename Context, typename Framebuffer, typename Region, typename Rect>
struct Side
{
    Card gl;
    Context context;
    Framebuffer target;
    std::unique_ptr<Corners> corners;
    std::unique_ptr<Buffer> buffer;

    void use()
    {
        card = &gl;
        Context::current = &context;
        Framebuffer::current = &target;
    }
    Side(unsigned seed, int hint, int way, bool lasts)
    {
        gl.luck.seed(seed);
        use();
        context.maps = way != 0;
        context.platform.copies = way >= 2;
        target.area = QSize(1920, 1080);
        corners = std::make_unique<Corners>();
        context.corners = corners.get();
        buffer = std::make_unique<Buffer>(typename Buffer::UsageHint(hint));
        if (lasts) {
            buffer->setPersistent();
        }
    }
    void end(int how)
    {
        use();
        Context other = context;
        other.maps = !other.maps;
        Context::current = how == 0 ? nullptr : how == 1 ? &other : &context;
        buffer.reset();
        corners.reset();
        Context::current = nullptr;
    }

    void put(const QByteArray &data, bool part)
    {
        use();
        if (!part) {
            buffer->setData(data.constData(), data.size());
        } else if (const auto room = buffer->template map<char>(data.size())) {
            told("got", room->size());
            std::memcpy(room->data(), data.constData(), room->size());
            buffer->unmap();
        } else {
            told("got nothing");
        }
    }
    void draw(GLenum mode, int first, int count, const std::vector<QRect> &rects, bool clips, int way)
    {
        use();
        Region region;
        for (const QRect &r : rects) {
            region |= Region(Rect(r));
        }
        if (way == 0) {
            buffer->bindArrays();
            buffer->draw(region, mode, first, count, clips);
            buffer->unbindArrays();
        } else if (way == 1) {
            buffer->setVertexCount(count);
            buffer->render(region, mode, clips);
        } else {
            buffer->draw(mode, first, count);
            buffer->reset();
            buffer->render(mode);
        }
    }
    void frame(bool ends)
    {
        use();
        ends ? buffer->endOfFrame() : buffer->beginFrame();
    }
};
using Before = Side<Original::GLVertexBuffer, Original::IndexBuffer, Original::EglContext, Original::GLFramebuffer, Original::Region, Original::Rect>;
using After = Side<KWin::GLVertexBuffer, KWin::IndexBuffer, KWin::EglContext, KWin::GLFramebuffer, KWin::Region, KWin::Rect>;

static void check(Before &before, After &after)
{
    compareLogs("vertices", before.gl, after.gl);
    if (before.gl.passed != after.gl.passed) {
        ++differences, printf("other fences were deleted: %zu and %zu\n", before.gl.passed.size(), after.gl.passed.size());
    }
    if (before.gl.memory != after.gl.memory) {
        ++differences, printf("the buffers differ\n");
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 3000;
    listen();
    QLoggingCategory::setFilterRules(QStringLiteral("opengl.debug=true"));
    int calls = 0, waits = 0, lastings = 0;
    for (int round = 0; round < rounds; ++round) {
        const unsigned seed = dice();
        const int hint = roll(3), way = roll(4);
        const bool lasts = roll(2);
        Before before(seed, hint, way, lasts);
        After after(seed, hint, way, lasts);
        const auto both = [&](auto &&work) { work(before), work(after); };
        const int most = 1 << (4 + roll(14));
        const bool isEven = roll(3) == 0; // so that something ends exactly where a frame ended
        const KWin::GLVertexAttrib layouts[2][2] = {{{0, 2, GL_FLOAT, 0}, {1, 2, GL_FLOAT, 8}}, {{1, 3, GL_UNSIGNED_BYTE, 12}, {0, 4, GL_FLOAT, 4}}};
        for (int step = 20 + roll(100); step > 0; --step) {
            switch (roll(10)) {
            case 0:
                both([ends = roll(2)](auto &side) { side.frame(ends); });
                break;
            case 1: {
                std::vector<QRect> rects;
                for (int i = roll(4); i > 0; --i) {
                    rects.push_back(QRect(roll(2000) - 40, roll(1100) - 20, 1 + roll(300), 1 + roll(300)));
                }
                const GLenum modes[] = {GL_TRIANGLES, GL_QUADS, GL_LINES};
                both([&, mode = modes[roll(3)], first = roll(100), count = roll(roll(5) ? 400 : 20000), clips = roll(2), way = roll(3)](auto &side) {
                    side.draw(mode, first, count, rects, clips, way);
                });
                break;
            }
            case 2: {
                const auto &layout = layouts[roll(2)];
                const size_t count = roll(3), stride = roll(64);
                before.use(), before.buffer->setAttribLayout(std::span(reinterpret_cast<const Original::GLVertexAttrib *>(layout), count), stride);
                after.use(), after.buffer->setAttribLayout(std::span(layout, count), stride);
                break;
            }
            default: {
                QByteArray data(isEven ? 8192 * roll(4) : roll(30) ? roll(most) : roll(2) * roll(400000), Qt::Uninitialized);
                std::ranges::generate(data, [] { return char(dice()); });
                both([&, part = roll(2)](auto &side) { side.put(data, part); });
            }
            }
        }
        both([how = roll(4)](auto &side) { side.end(how); });
        check(before, after);
        calls += before.gl.log.size();
        waits += std::ranges::count_if(before.gl.log, [](const std::string &line) { return line.starts_with("wait"); });
        lastings += lasts;
    }
    printf("%d buffers, %d of them stay mapped, %d calls of OpenGL, %d of them wait\n%d differ\n", rounds, lastings, calls, waits, differences);

    printTimesHeader();
    for (const bool lasts : {true, false}) {
        Before before(1, 2, 1, lasts);
        After after(1, 2, 1, lasts);
        const auto frame = [data = QByteArray(700, 'x')](auto &side) {
            side.use();
            side.gl.writes = false;
            side.buffer->beginFrame();
            for (int i = 0; i < 100; ++i) {
                side.buffer->setData(data.constData(), data.size());
                side.buffer->bindArrays();
            }
            side.buffer->endOfFrame();
            side.gl.passed.clear();
        };
        printTimes(lasts ? "a frame of 100, stays mapped" : "a frame of 100, mapped each time", nanoseconds([&] { frame(before); }), nanoseconds([&] { frame(after); }));
        before.end(2), after.end(2);
    }
    return differences != 0;
}
