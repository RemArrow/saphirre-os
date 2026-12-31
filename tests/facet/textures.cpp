// Compares KWin's original textures and framebuffers with ours: how OpenGL gets told about the pixels of any picture, which
// filters it uses, what is copied where and how that is turned, and what errors are called. OpenGL is made up, and both use
// the same types for rectangles and rotations, which have comparisons of their own.
// Two crashes of the original are corrected, and the comparison doesn't go there: copying from the framebuffer that is in use
// when there is none, and leaving a framebuffer when none is in use. One is corrected in the original too: if OpenGL can't
// read a texture, it returns memory that nobody has set as a picture.
#include "opengl.h"

#include "core/output.h"
#include "core/regionbridge.h"
#include "facet/texture.h"
#include "facet/transform.h"

#include <QImage>
#include <QMatrix4x4>
#include <QPixmap>
#include <QStack>
#include <QVector2D>

Q_LOGGING_CATEGORY(KWIN_OPENGL, "opengl")

#undef Q_ASSERT
#define Q_ASSERT(condition)

#undef glGenTextures
#undef glDeleteTextures
#undef glBindTexture
#undef glPixelStorei
#undef glTexSubImage2D
#undef glTexImage2D
#undef glTexParameteri
#undef glGenerateMipmap
#undef glReadPixels
#undef glGenFramebuffers
#undef glDeleteFramebuffers
#undef glBindFramebuffer
#undef glCheckFramebufferStatus
#undef glViewport
#undef glFramebufferTexture2D
#undef glGenRenderbuffers
#undef glDeleteRenderbuffers
#undef glBindRenderbuffer
#undef glRenderbufferStorage
#undef glFramebufferRenderbuffer
#undef glBlitFramebuffer
#undef glGetError
#define glGenTextures(count, names) giveNames("texture", count, names)
#define glDeleteTextures(count, names) takeNames("delete texture", count, names)
#define glBindTexture(...) told("bind texture", __VA_ARGS__)
#define glTexParameteri(...) told("parameter", __VA_ARGS__)
#define glGenerateMipmap(...) told("smaller copies", __VA_ARGS__)
#define glReadPixels(x, y, width, height, format, type, data) told("read", x, y, width, height, format, type)
#define glGenFramebuffers(count, names) giveNames("framebuffer", count, names)
#define glDeleteFramebuffers(count, names) takeNames("delete framebuffer", count, names)
#define glBindFramebuffer(...) told("bind framebuffer", __VA_ARGS__)
#define glViewport(...) told("viewport", __VA_ARGS__)
#define glFramebufferTexture2D(...) told("attach", __VA_ARGS__)
#define glGenRenderbuffers(count, names) giveNames("renderbuffer", count, names)
#define glDeleteRenderbuffers(count, names) takeNames("delete renderbuffer", count, names)
#define glBindRenderbuffer(...) told("bind renderbuffer", __VA_ARGS__)
#define glRenderbufferStorage(...) told("storage", __VA_ARGS__)
#define glFramebufferRenderbuffer(...) told("attach renderbuffer", __VA_ARGS__)

// How OpenGL finds the pixels, all counted in pixels
static int rowLength, skippedPixels, skippedRows;
static void glPixelStorei(GLenum what, int value)
{
    told("pixels", what, value);
    (what == GL_UNPACK_ROW_LENGTH ? rowLength : what == GL_UNPACK_SKIP_PIXELS ? skippedPixels : skippedRows) = value;
}
static std::string pixelsOf(int width, int height, GLenum format, GLenum type, const void *data)
{
    if (!data) {
        return "none";
    }
    const int channels = format == GL_RED ? 1 : format == GL_RGB ? 3 : 4;
    const int size = type == GL_UNSIGNED_SHORT_5_6_5 ? 2
        : type == GL_UNSIGNED_INT_2_10_10_10_REV     ? 4
        : channels * (type == GL_UNSIGNED_BYTE ? 1 : type == GL_FLOAT ? 4 : 2);
    std::string all;
    for (int y = skippedRows; y < skippedRows + height; ++y) {
        all.append(static_cast<const char *>(data) + size_t(size) * (size_t(y) * rowLength + skippedPixels), size_t(width) * size);
    }
    return contents(all.data(), all.size());
}
static void glTexSubImage2D(GLenum target, int level, int x, int y, int width, int height, GLenum format, GLenum type, const void *data)
{
    told("part", target, level, x, y, width, height, format, type, pixelsOf(width, height, format, type, data));
}
static void glTexImage2D(GLenum target, int level, int inside, int width, int height, int border, GLenum format, GLenum type, const void *data)
{
    told("image", target, level, inside, width, height, border, format, type, pixelsOf(width, height, format, type, data));
}
static void glBlitFramebuffer(GLint a, GLint b, GLint c, GLint d, GLint e, GLint f, GLint g, GLint h, GLbitfield what, GLenum filter) { told("copy", a, b, c, d, e, f, g, h, what, filter); }
static GLenum glCheckFramebufferStatus(GLenum target)
{
    told("status", target);
    return card->lucky(4) ? GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT + card->luck() % 10 : card->lucky(20) ? GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE_EXT : GL_FRAMEBUFFER_COMPLETE;
}
static GLenum glGetError()
{
    const GLenum all[] = {GL_CONTEXT_LOST, 0x8000, GL_INVALID_ENUM, GL_INVALID_VALUE, GL_INVALID_OPERATION, GL_STACK_OVERFLOW, GL_STACK_UNDERFLOW, GL_OUT_OF_MEMORY};
    return card->lucky(2) ? GL_NO_ERROR : all[card->luck() % 8];
}

template<typename T> static std::string numbersOf(const T &values)
{
    return contents(&values, sizeof(values));
}
static std::string matrixText(const QMatrix4x4 &matrix) { return contents(matrix.constData(), 64); }

namespace KWin
{
#include "textures-turns.inc"
enum TextureCoordinateType {
    NormalizedCoordinates = 0,
    UnnormalizedCoordinates,
};
}

#define MADE_UP \
    class GLFramebuffer; \
    class GLTexture; \
    struct EglContext \
    { \
        bool bgra, swizzle, blits, deep; \
        QStack<GLFramebuffer *> targets; \
        static inline EglContext *current = nullptr; \
        static EglContext *currentContext() { return current; } \
        bool isCompatibleWith(EglContext *) const { return true; } \
        void glReadnPixels(GLint x, GLint y, GLsizei width, GLsizei height, GLenum format, GLenum type, GLsizei, void *) { told("read", x, y, width, height, format, type); } \
        bool supportsARGB32Textures() const { return bgra; } \
        bool supportsTextureSwizzle() const { return swizzle; } \
        bool supportsRGTextures() const { return swizzle; } \
        bool supportsBlits() const { return blits; } \
        bool supportsGLES24BitDepthBuffers() const { return deep; } \
        GLFramebuffer *currentFramebuffer() const { return targets.isEmpty() ? nullptr : targets.top(); } \
        void pushFramebuffer(GLFramebuffer *target) { targets.push(target), told("in"); } \
        GLFramebuffer *popFramebuffer() { return told("out"), targets.pop(); } \
    }; \
    struct GLVertex2D \
    { \
        QVector2D position, texcoord; \
    }; \
    struct GLVertexBuffer \
    { \
        enum UsageHint { Dynamic, Static, Stream }; \
        GLVertexBuffer(UsageHint) { } \
        void setVertices(const std::array<GLVertex2D, 4> &vertices) { told("vertices", numbersOf(vertices)); } \
        void render(const Region &region, GLenum mode, bool clips) { told("draw", region.rects().size(), mode, clips); } \
    }; \
    enum class ShaderTrait { MapTexture = 1 }; \
    struct GLShader \
    { \
        enum class Mat4Uniform { ModelViewProjectionMatrix }; \
        void setUniform(Mat4Uniform, const QMatrix4x4 &matrix) { told("matrix", matrixText(matrix)); } \
    }; \
    struct ShaderBinder \
    { \
        GLShader only; \
        ShaderBinder(ShaderTrait) { told("bind shader"); } \
        ~ShaderBinder() { told("unbind shader"); } \
        GLShader *shader() { return &only; } \
    }; \
    struct RenderTarget \
    { \
        GLTexture *picture; \
        GLTexture *texture() const { return picture; } \
    }; \
    struct RenderViewport \
    { \
        Rect mapToRenderTarget(const Rect &rect) const { return rect.translated(3, 4); } \
        RectF mapToRenderTargetTexture(const Rect &rect) const { return RectF(rect).translated(1.5, 2.25); } \
    };

namespace KWin::Original
{
MADE_UP
#include "textures-old-types.inc"
#include "textures-old.inc"
}
namespace KWin
{
MADE_UP
#include "textures-new-types.inc"
#include "textures-new.inc"
}
using namespace KWin;

template<typename Context, typename Texture, typename Framebuffer, typename Target, typename Viewport, bool (*check)(const char *)>
struct Side
{
    Card gl;
    Context context;
    std::vector<std::unique_ptr<Texture>> textures;
    std::vector<std::unique_ptr<Framebuffer>> targets;

    Side(unsigned seed, int can)
        : context{bool(can & 1), bool(can & 2), bool(can & 4), bool(can & 8), {}}
    {
        gl.luck.seed(seed);
    }
    void use()
    {
        card = &gl, Context::current = &context;
        rowLength = skippedPixels = skippedRows = 0;
    }
    void end()
    {
        use();
        targets.clear(), textures.clear();
        card = nullptr, Context::current = nullptr;
    }

    void add(std::unique_ptr<Texture> &&texture)
    {
        told("got", texture != nullptr);
        if (texture) {
            told("it is", texture->size().width(), texture->size().height(), texture->internalFormat(), texture->filter(), int(texture->contentTransform().kind()));
            textures.push_back(std::move(texture));
        }
    }
    void upload(const QImage &image) { add(Texture::upload(image)); }
    void allocate(GLenum format, const QSize &size, int levels) { add(Texture::allocate(format, size, levels)); }
    void change(int which, int what, int number, const QImage &image, const Region &region)
    {
        if (textures.empty()) {
            return;
        }
        Texture &texture = *textures[which % textures.size()];
        const GLenum filters[] = {GL_NEAREST, GL_LINEAR, GL_NEAREST_MIPMAP_NEAREST, GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR_MIPMAP_LINEAR, 9};
        switch (what) {
        case 0:
            texture.setFilter(filters[number % 7]);
            break;
        case 1:
            texture.setWrapMode(number % 2 ? GL_REPEAT : GL_CLAMP_TO_EDGE);
            texture.generateMipmaps();
            break;
        case 2:
            texture.setContentTransform(OutputTransform(OutputTransform::Kind(number % 8)));
            break;
        case 3:
            texture.update(image, region & Rect(image.rect()), QPoint(number % 10, number % 3));
            break;
        case 4:
            texture.render(QSizeF(number % 20, number % 30 + 0.5));
            break;
        case 5:
            texture.render(RectF(number % 5, 1.25, number % 9, 7), region, QSizeF(number % 50, 20), number % 2);
            break;
        case 6:
            told("image", texture.toImage().sizeInBytes());
            break;
        }
        texture.bind();
        told("matrices", matrixText(texture.matrix(NormalizedCoordinates)), matrixText(texture.matrix(UnnormalizedCoordinates)));
    }
    void addTarget(int which, bool deep, const QSize &size)
    {
        if (which >= 0 && !textures.empty()) {
            targets.push_back(std::make_unique<Framebuffer>(textures[which % textures.size()].get(), deep ? Framebuffer::CombinedDepthStencil : Framebuffer::NoAttachment));
        } else {
            targets.push_back(std::make_unique<Framebuffer>(7, size));
        }
        told("works", targets.back()->valid());
        told("bound", targets.back()->bind());
    }
    void copy(int from, int to, const Rect &source, const Rect &destination, int number)
    {
        if (targets.empty()) {
            return;
        }
        Framebuffer::pushFramebuffer(targets[from % targets.size()].get());
        Framebuffer &target = *targets[to % targets.size()];
        if (number % 3 == 0) {
            const auto texture = Framebuffer::currentFramebuffer()->colorAttachment();
            told("copied", target.blitFromRenderTarget(Target{texture}, Viewport{}, source, destination));
        } else {
            target.blitFromFramebuffer(source, destination, number % 2 ? GL_LINEAR : GL_NEAREST, number & 4, number & 8);
        }
        Framebuffer::popFramebuffer();
    }
    void look() { told("errors", check("here")); }
};
using Before = Side<Original::EglContext, Original::GLTexture, Original::GLFramebuffer, Original::RenderTarget, Original::RenderViewport, Original::checkGLError>;
using After = Side<KWin::EglContext, KWin::GLTexture, KWin::GLFramebuffer, KWin::RenderTarget, KWin::RenderViewport, KWin::checkGLError>;

static QImage randomImage()
{
    const auto format = QImage::Format(roll(3) ? roll(QImage::Format_CMYK8888) : QImage::Format_ARGB32);
    QImage image(1 + roll(30), 1 + roll(20), format);
    for (qsizetype i = 0; i < image.sizeInBytes(); ++i) {
        image.bits()[i] = dice(); // Qt never reads these as floating-point numbers that are none, it just moves them
    }
    if (image.depth() <= 8 && format != QImage::Format_Alpha8 && format != QImage::Format_Grayscale8) {
        image.setColorTable({qRgb(1, 2, 3), qRgba(4, 5, 6, 7)});
    }
    return image;
}
static Rect randomRect(int size) { return roll(6) ? Rect(roll(size), roll(size), 1 + roll(size), 1 + roll(size)) : Rect(); }

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 6000;
    listen();
    QLoggingCategory::setFilterRules(QStringLiteral("opengl.debug=true"));
    int calls = 0, pictures = 0, copies = 0;
    for (int round = 0; round < rounds; ++round) {
        const unsigned seed = dice();
        const int can = roll(16);
        Before before(seed, can);
        After after(seed, can);
        const auto both = [&](auto &&work) { before.use(), work(before), after.use(), work(after); };
        for (int step = 5 + roll(30); step > 0; --step) {
            switch (roll(7)) {
            case 0:
                both([image = randomImage()](auto &side) { side.upload(image); });
                break;
            case 1:
                both([format = roll(2) ? GL_RGBA8 : GL_RGBA16F, size = QSize(1 + roll(50), 1 + roll(50)), levels = 1 + roll(3)](auto &side) { side.allocate(format, size, levels); });
                break;
            case 2:
                both([which = roll(9), deep = roll(2), size = QSize(roll(99), roll(99))](auto &side) { side.addTarget(which - 1, deep, size); });
                break;
            case 3:
                both([from = roll(9), to = roll(9), source = randomRect(60), destination = randomRect(60), number = roll(48)](auto &side) { side.copy(from, to, source, destination, number); });
                break;
            case 4:
                both([](auto &side) { side.look(); });
                break;
            default:
                both([which = roll(9), what = roll(7), number = int(dice() % 100000), image = randomImage(), region = Region(randomRect(20)) | Region(randomRect(20))](auto &side) {
                    side.change(which, what, number, image, region);
                });
            }
        }
        before.end(), after.end();
        compareLogs("textures", before.gl, after.gl);
        calls += before.gl.log.size();
        const auto count = [&](const char *start) { return std::ranges::count_if(before.gl.log, [&](const std::string &line) { return line.starts_with(start); }); };
        pictures += count("image") + count("part"), copies += count("copy");
    }
    printf("%d rounds, %d calls, %d times pixels, %d copies\n%d differ\n", rounds, calls, pictures, copies, differences);

    printTimesHeader();
    Before before(1, 15);
    After after(1, 15);
    const QImage image = QImage(16, 16, QImage::Format_ARGB32_Premultiplied);
    const auto start = [&](auto &side) {
        side.use();
        side.gl.writes = false;
        side.upload(image), side.addTarget(-1, false, QSize(100, 100)), side.addTarget(-1, false, QSize(100, 100));
    };
    start(before), start(after);
    const Region all = Rect(0, 0, 16, 16);
    const auto time = [&](const char *name, auto &&work) { printTimes(name, nanoseconds([&] { before.use(), work(before); }), nanoseconds([&] { after.use(), work(after); })); };
    time("new pixels", [&](auto &side) { side.textures[0]->update(image, all); });
    time("a copy", [&](auto &side) { side.copy(0, 1, Rect(1, 2, 3, 4), Rect(5, 6, 7, 8), 1); });
    before.end(), after.end();
    return differences != 0;
}
