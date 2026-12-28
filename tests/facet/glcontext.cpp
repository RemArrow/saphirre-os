// Compares how KWin's original and our code get along with a driver: what it can do, which context it is asked for, how it is
// told about buffers of others, which formats programs should use, and what happens when the graphics card is reset. The
// driver is made up, and says and refuses all sorts of things. Both use the same types for formats and versions, which have
// comparisons of their own.
#include "opengl.h"

#include "core/colorspace.h"
#include "core/drm_formats.h"
#include "core/rect.h"
#include "facet/context.h"
#include "facet/import.h"
#include "utils/version.h"

#include <QOpenGLContext>
#include <QSize>
#include <QStack>
#include <drm_fourcc.h>
#include <epoxy/egl.h>
#include <span>
#include <unordered_map>

Q_LOGGING_CATEGORY(KWIN_OPENGL, "opengl")

#undef Q_ASSERT
#define Q_ASSERT(condition)

// What the driver says. A name that is a list comes with spaces between them.
struct Driver
{
    std::map<int, std::optional<std::string>> texts, displayTexts, clientTexts, deviceTexts;
    std::map<uint32_t, std::vector<std::pair<uint64_t, bool>>> formats;
    std::set<std::string> functions;
    int deviceType = 0;
    bool isRobust = false, isDebug = false;
};
static Driver driver;

static const char *textFrom(const std::map<int, std::optional<std::string>> &texts, int name)
{
    const auto it = texts.find(name);
    return it == texts.end() || !it->second ? nullptr : it->second->c_str();
}

#undef glGetString
#undef glGetIntegerv
#undef glDebugMessageCallback
#undef glEnable
#undef glDebugMessageControl
#undef glDebugMessageInsert
#undef glReadPixels
#undef glGetTexImage
#undef glGetUniformfv
#undef glBindFramebuffer
#undef glViewport
#undef eglGetError
#undef eglMakeCurrent
#undef eglDestroyContext
#undef eglCreateContext
#undef eglBindAPI
#undef eglGetProcAddress
#undef eglInitialize
#undef eglTerminate
#undef eglQueryString
#undef eglGetCurrentContext
#undef eglQueryDisplayAttribEXT
#undef eglQueryDeviceAttribEXT
#undef eglQueryDeviceStringEXT
#define glDebugMessageCallback(callback, data) told("callback")
#define glEnable(...) told("enable", __VA_ARGS__)
#define glDebugMessageControl(...) told("debug", __VA_ARGS__)
#define glDebugMessageInsert(source, type, id, severity, length, text) told("insert", source, type, id, severity, length, std::string(text))
#define glReadPixels(...) told("read", __VA_ARGS__)
#define glGetTexImage(...) told("read texture", __VA_ARGS__)
#define glGetUniformfv(...) told("read uniform", __VA_ARGS__)
#define glBindFramebuffer(...) told("bind framebuffer", __VA_ARGS__)
#define glViewport(...) told("viewport", __VA_ARGS__)
#define eglGetProcAddress(name) functionOf(name)
#define epoxy_set_resolver_failure_handler(...)

static const GLubyte *glGetString(GLenum name) { return reinterpret_cast<const GLubyte *>(textFrom(driver.texts, name)); }
static void glGetIntegerv(GLenum name, GLint *value) { *value = name == GL_CONTEXT_FLAGS ? (driver.isDebug ? GL_CONTEXT_FLAG_DEBUG_BIT : 1) : driver.isRobust; }
static EGLint eglGetError()
{
    const EGLint error = card->lucky(3) ? EGL_SUCCESS : EGL_SUCCESS + card->luck() % 18;
    told("error", error);
    return error;
}
static EGLBoolean eglMakeCurrent(EGLDisplay, EGLSurface, EGLSurface, EGLContext context)
{
    const bool works = !card->lucky(20);
    told("make current", context, works);
    return works;
}
static EGLBoolean eglDestroyContext(EGLDisplay, EGLContext context)
{
    told("destroy context", context);
    return true;
}
static EGLContext eglCreateContext(EGLDisplay, EGLConfig config, EGLContext shared, const EGLint *wishes)
{
    std::string all;
    for (; *wishes != EGL_NONE; ++wishes) {
        all += std::to_string(*wishes) + ",";
    }
    const size_t context = card->lucky(3) ? ++card->names : 0;
    told("create context", config, shared, all, context);
    return EGLContext(context);
}
static EGLBoolean eglBindAPI(EGLenum api)
{
    told("api", api);
    return !card->lucky(20);
}
static EGLContext eglGetCurrentContext() { return nullptr; }
static EGLBoolean eglInitialize(EGLDisplay, EGLint *major, EGLint *minor)
{
    *major = 1, *minor = 5;
    return !card->lucky(20);
}
static void eglTerminate(EGLDisplay) { told("terminate"); }
static const char *eglQueryString(EGLDisplay display, EGLint name) { return textFrom(display ? driver.displayTexts : driver.clientTexts, name); }
static EGLBoolean eglQueryDisplayAttribEXT(EGLDisplay, EGLint name, EGLAttrib *value)
{
    told("device", name);
    *value = 77;
    return !card->lucky(10);
}
static EGLBoolean eglQueryDeviceAttribEXT(EGLDeviceEXT device, EGLint name, EGLAttrib *value)
{
    told("device type", device, name);
    *value = driver.deviceType;
    return !card->lucky(10);
}
static const char *eglQueryDeviceStringEXT(EGLDeviceEXT, EGLint name) { return textFrom(driver.deviceTexts, name); }

static EGLImageKHR createImage(EGLDisplay, EGLContext, EGLenum target, EGLClientBuffer, const EGLint *attributes)
{
    std::string all;
    for (; *attributes != EGL_NONE; ++attributes) {
        all += std::to_string(*attributes) + ",";
    }
    const size_t image = card->lucky(4) ? 0 : ++card->names;
    told("image", target, all, image);
    return EGLImageKHR(image);
}
static EGLBoolean destroyImage(EGLDisplay, EGLImageKHR image)
{
    told("destroy image", image);
    return true;
}
static EGLBoolean queryFormats(EGLDisplay, EGLint most, EGLint *formats, EGLint *count)
{
    told("formats", most);
    for (const auto &[format, modifiers] : driver.formats) {
        if (most-- > 0) {
            *formats++ = format;
        }
    }
    *count = driver.formats.size();
    return !card->lucky(20);
}
static EGLBoolean queryModifiers(EGLDisplay, EGLint format, EGLint most, EGLuint64KHR *modifiers, EGLBoolean *external, EGLint *count)
{
    const auto &all = driver.formats[format];
    for (const auto &[modifier, isExternal] : all) {
        if (most-- > 0) {
            *modifiers++ = modifier, *external++ = isExternal;
        }
    }
    *count = all.size();
    return !card->lucky(20);
}
static GLenum resetStatus()
{
    const GLenum all[] = {GL_GUILTY_CONTEXT_RESET, GL_INNOCENT_CONTEXT_RESET, GL_UNKNOWN_CONTEXT_RESET, 5};
    return card->lucky(15) ? all[card->luck() % 4] : GL_NO_ERROR;
}
static void readUniform(GLuint program, GLint place, GLsizei size, GLfloat *) { told("read uniform safely", program, place, size); }
static void readPixels(GLint x, GLint y, GLsizei width, GLsizei height, GLenum, GLenum, GLsizei size, void *) { told("read safely", x, y, width, height, size); }
static void readTexture(GLenum, GLint level, GLenum, GLenum, GLsizei size, void *) { told("read texture safely", level, size); }
static void (*functionOf(const char *name))()
{
    using Function = void (*)();
    told("function", std::string(name));
    const std::string_view text = name;
    const Function function = text.contains("CreateImage") ? Function(createImage)
        : text.contains("DestroyImage")                    ? Function(destroyImage)
        : text.contains("DmaBufFormats")                   ? Function(queryFormats)
        : text.contains("DmaBufModifiers")                 ? Function(queryModifiers)
        : text.contains("ResetStatus")                     ? Function(resetStatus)
        : text.contains("Uniform")                         ? Function(readUniform)
        : text.contains("TexImage")                        ? Function(readTexture)
                                                           : Function(readPixels);
    return text.starts_with("eglQuery") && !driver.functions.contains(name) ? nullptr : function;
}

namespace KWin
{

struct FakeFile
{
    int number = -1;
    int get() const { return number; }
};
struct DmaBufAttributes
{
    int planeCount = 0;
    int width = 0;
    int height = 0;
    uint32_t format = 0;
    uint64_t modifier = 0;
    std::array<FakeFile, 4> fd;
    std::array<uint32_t, 4> offset{};
    std::array<uint32_t, 4> pitch{};
};
struct GraphicsBuffer
{
    std::optional<DmaBufAttributes> normal, shared;
    std::vector<std::function<void()>> last;
    const DmaBufAttributes *dmabufAttributes() const { return normal ? &*normal : nullptr; }
    const DmaBufAttributes *udmabufAttributes() const { return shared ? &*shared : nullptr; }
};
static void whenDestroyed(GraphicsBuffer *buffer, std::function<void()> &&work) { buffer->last.push_back(std::move(work)); }
struct DrmDevice
{
    size_t number;
    bool nvidia = false, i915 = false;
    dev_t deviceId() const { return number; }
    bool isNvidia() const { return nvidia; }
    bool isI915() const { return i915; }
    static std::unique_ptr<DrmDevice> open(const QString &path)
    {
        told("open", path.toStdString());
        return path.size() % 3 == 0 ? nullptr : std::make_unique<DrmDevice>(path.size());
    }
};
struct VulkanDevice
{
    bool software;
    FormatModifierMap formats;
    bool isSoftwareRenderer() const { return software; }
    const FormatModifierMap &transferFormats() const { return formats; }
};
struct LinuxDmaBufV1Feedback
{
    enum class TrancheFlag { Scanout = 1, Sampling = 2 };
    struct Tranche
    {
        dev_t device;
        TrancheFlag flags;
        FormatModifierMap formatTable;
    };
};
struct LinuxDmaBufV1ClientBufferIntegration
{
    void setRenderBackend(const void *) { }
    void setSupportedFormatsWithModifiers(const QList<LinuxDmaBufV1Feedback::Tranche> &) { }
    LinuxDmaBufV1ClientBufferIntegration *linuxDmabuf() { return this; }
};
static LinuxDmaBufV1ClientBufferIntegration *waylandServer()
{
    static LinuxDmaBufV1ClientBufferIntegration server;
    return &server;
}
struct FormatsOf
{
    FormatModifierMap all, usual;
    const FormatModifierMap &allSupportedDrmFormats() const { return all; }
    const FormatModifierMap &nonExternalOnlySupportedDrmFormats() const { return usual; }
};
struct RenderDevice
{
    dev_t id;
    FormatsOf egl;
    std::optional<VulkanDevice> vulkan;
    dev_t deviceId() const { return id; }
    const FormatsOf *eglDisplay() const { return &egl; }
    VulkanDevice *vulkanDevice() { return vulkan ? &*vulkan : nullptr; }
};
struct GpuManager
{
    std::vector<std::unique_ptr<RenderDevice>> all;
    static inline GpuManager *s_self = nullptr;
    const std::vector<std::unique_ptr<RenderDevice>> &renderDevices() const { return all; }
};

enum class ShaderTrait { MapTexture = 1, UniformColor = 2, Modulate = 4, AdjustSaturation = 8, TransformColorspace = 16 };
Q_DECLARE_FLAGS(ShaderTraits, ShaderTrait)
Q_DECLARE_OPERATORS_FOR_FLAGS(ShaderTraits)
struct ShaderManager
{
    bool shader(ShaderTraits traits) const
    {
        told("shader", traits.toInt());
        return !card->lucky(10);
    }
};
struct GLVertexBuffer
{
    enum UsageHint { Dynamic, Static, Stream };
    GLVertexBuffer(UsageHint) { told("vertices"); }
    void setPersistent() { told("stay mapped"); }
};
struct IndexBuffer
{
};
struct GLPlatform
{
    GLPlatform(QByteArrayView a, QByteArrayView b, QByteArrayView c, QByteArrayView d) { told("platform", (a.toByteArray() + "|" + b + "|" + c + "|" + d).toStdString()); }
};
struct GLFramebuffer
{
    unsigned number;
    unsigned handle() const { return number; }
    QSize size() const { return QSize(number * 10, number * 7); }
};
class GLTexture
{
};
struct EGLImageTexture
{
    static std::shared_ptr<GLTexture> create(const void *, EGLImageKHR image, int format, const QSize &size, bool external)
    {
        told("texture", image, format, size.width(), size.height(), external);
        return nullptr;
    }
};
using glGetGraphicsResetStatus_func = GLenum (*)();
using glReadnPixels_func = void (*)(GLint x, GLint y, GLsizei width, GLsizei height, GLenum format, GLenum type, GLsizei bufSize, GLvoid *data);
using glGetnTexImage_func = void (*)(GLenum target, GLint level, GLenum format, GLenum type, GLsizei bufSize, void *pixels);
using glGetnUniformfv_func = void (*)(GLuint program, GLint location, GLsizei bufSize, GLfloat *params);

}
static std::optional<bool> udmabufSetting, dmabufSetting;

// Without Qt's objects
struct Thing
{
};
#define SIGNALS \
    void EglContext::resetDetected() { told("reset detected"); } \
    struct EglBackend \
    { \
        RenderDevice *m_renderDevice; \
        QList<LinuxDmaBufV1Feedback::Tranche> m_tranches; \
        void updateDmabufTranches(); \
    };

#include "glcontext-errors.inc"
namespace KWin::Original
{
#include "glcontext-old-types.inc"
SIGNALS
#include "glcontext-old.inc"
}
namespace KWin
{
#include "glcontext-new-types.inc"
SIGNALS
#include "glcontext-new.inc"
}
using namespace KWin;

static std::string someOf(std::initializer_list<const char *> names, int one, int of)
{
    std::string text;
    for (const char *name : names) {
        if (roll(of) < one) {
            text += (text.empty() ? "" : roll(20) ? " " : "  ") + std::string(name) + (roll(40) ? "" : "x");
        }
    }
    return text;
}
static std::optional<std::string> maybe(std::string &&text) { return roll(30) ? std::optional(std::move(text)) : std::nullopt; }

static uint32_t randomFormat()
{
    static const std::vector<uint32_t> known = [] {
        std::vector<uint32_t> all;
        for (const auto &[format, info] : FormatInfo::s_knownFormats) {
            all.push_back(format);
        }
        std::ranges::sort(all);
        return all;
    }();
    return roll(10) ? known[roll(known.size())] : roll(5) + 1;
}
static uint64_t randomModifier() { return roll(5) == 0 ? DRM_FORMAT_MOD_INVALID : roll(4) == 0 ? DRM_FORMAT_MOD_LINEAR : (uint64_t(dice() % 3) << 56) + roll(6); }

static void changeDriver()
{
    driver = {};
    const char *const versions[] = {"OpenGL ES 2.0 Mesa 25.1", "OpenGL ES 3.0", "OpenGL ES 3.2 Mesa 26.0.1-arch1.1", "OpenGL ES 3.1 NVIDIA 590.1", "nothing", ""};
    driver.texts[GL_VERSION] = maybe(versions[roll(6)]);
    driver.texts[GL_SHADING_LANGUAGE_VERSION] = maybe(roll(2) ? "OpenGL ES GLSL ES 3.20" : "OpenGL ES GLSL ES 1.0.16");
    driver.texts[GL_VENDOR] = maybe("Mesa");
    driver.texts[GL_RENDERER] = maybe(roll(2) ? "llvmpipe (LLVM 21.1.5, 256 bits)" : "Mesa Intel(R) UHD Graphics 620 (KBL GT2)");
    driver.texts[GL_EXTENSIONS] = maybe(someOf({"GL_EXT_texture_storage", "GL_EXT_texture_format_BGRA8888", "GL_ARB_texture_rg", "GL_EXT_texture_rg", "GL_EXT_texture_norm16", "GL_OES_packed_depth_stencil",
                                                "GL_ARB_framebuffer_object", "GL_EXT_packed_depth_stencil", "GL_OES_depth24", "GL_EXT_map_buffer_range", "GL_ARB_map_buffer_range", "GL_ARB_buffer_storage",
                                                "GL_EXT_buffer_storage", "GL_MESA_pack_invert", "GL_OES_draw_elements_base_vertex", "GL_EXT_disjoint_timer_query", "GL_KHR_debug", "GL_ARB_debug_output",
                                                "GL_ARB_robustness", "GL_EXT_robustness"},
                                               1, 2)
                                        + " " + someOf({"GL_OES_texture_3D", "GL_EXT_unpack_subimage", "GL_EXT_read_format_bgra"}, 9, 10));
    driver.isRobust = roll(3), driver.isDebug = roll(2);
    driver.displayTexts[EGL_EXTENSIONS] = maybe(someOf({"EGL_KHR_no_config_context", "EGL_KHR_surfaceless_context"}, 19, 20) + " "
                                                + someOf({"EGL_EXT_create_context_robustness", "EGL_KHR_create_context", "EGL_IMG_context_priority", "EGL_NV_context_priority_realtime",
                                                          "EGL_NV_robustness_video_memory_purge", "EGL_EXT_buffer_age", "EGL_ANDROID_native_fence_sync", "EGL_KHR_wait_sync", "EGL_EXT_device_query",
                                                          "EGL_EXT_image_dma_buf_import", "EGL_EXT_image_dma_buf_import_modifiers"},
                                                         3, 4));
    driver.clientTexts[EGL_EXTENSIONS] = maybe(someOf({"EGL_EXT_device_query_name", "EGL_EXT_device_query", "EGL_EXT_platform_base"}, 3, 4));
    driver.deviceTexts[EGL_EXTENSIONS] = maybe(someOf({"EGL_EXT_device_drm_render_node", "EGL_EXT_device_drm", "EGL_MESA_device_software"}, 1, 2));
    driver.deviceTexts[0x3377] = maybe("/dev/dri/renderD128");
    driver.deviceTexts[EGL_DRM_DEVICE_FILE_EXT] = maybe("/dev/dri/card12");
    driver.deviceType = 0x3590 + roll(6);
    for (int i = roll(12); i > 0; --i) {
        auto &modifiers = driver.formats[randomFormat()];
        for (int j = roll(6); j > 0; --j) {
            modifiers.emplace_back(randomModifier(), roll(3) == 0);
        }
    }
    for (const char *name : {"eglQueryDmaBufFormatsEXT", "eglQueryDmaBufModifiersEXT"}) {
        if (roll(20)) {
            driver.functions.insert(name);
        }
    }
}

static DmaBufAttributes randomBuffer()
{
    DmaBufAttributes buffer{.planeCount = roll(6), .width = roll(5000), .height = roll(5000), .format = randomFormat(), .modifier = roll(2) ? randomModifier() : dice() * uint64_t(dice()), .fd = {}};
    for (int i = 0; i < 4; ++i) {
        buffer.fd[i].number = roll(50), buffer.offset[i] = dice(), buffer.pitch[i] = roll(20000);
    }
    return buffer;
}

static std::string formatsAsText(const FormatModifierMap &formats)
{
    std::map<uint32_t, std::string> sorted;
    for (const auto &[format, modifiers] : formats.asKeyValueRange()) {
        for (const uint64_t modifier : modifiers) {
            sorted[format] += std::to_string(modifier) + ",";
        }
        sorted[format] += ";";
    }
    std::string text;
    for (const auto &[format, modifiers] : sorted) {
        text += std::to_string(format) + ":" + modifiers;
    }
    return text;
}

template<typename Context, typename Display>
struct Side
{
    Card gl;
    DrmDevice device;
    std::unique_ptr<Display> display;
    std::vector<std::shared_ptr<Context>> contexts;
    std::vector<std::unique_ptr<GraphicsBuffer>> buffers;
    std::vector<std::unique_ptr<GLFramebuffer>> targets;

    Side(unsigned seed, const DrmDevice &from)
        : device(from)
    {
        gl.luck.seed(seed);
        card = &gl;
        for (unsigned i = 1; i < 4; ++i) {
            targets.push_back(std::make_unique<GLFramebuffer>(i));
        }
        display = Display::create(EGLDisplay(5), &device);
        told("display", display != nullptr);
        if (display) {
            const auto type = display->type();
            told("it is", type ? int(*type) : -1, display->isSoftwareRenderer(), display->supportsBufferAge(), display->supportsNativeFence(), display->renderNode().toStdString(),
                 display->renderDevNode().value_or(0), display->extensions().join('|').toStdString());
            told("all formats", formatsAsText(display->allSupportedDrmFormats()));
            told("usual formats", formatsAsText(display->nonExternalOnlySupportedDrmFormats()));
        }
    }
    void end()
    {
        card = &gl;
        for (auto &context : contexts) {
            context.reset();
        }
        // Both forget images in the order of the addresses of their buffers.
        const size_t rest = gl.log.size();
        display.reset();
        std::sort(gl.log.begin() + rest, gl.log.end());
        Context::s_currentContext = nullptr;
        card = nullptr;
    }
    void addContext(bool shares)
    {
        const auto context = Context::create(display.get(), EGLConfig(9), shares && !contexts.empty() ? contexts[0] : nullptr);
        told("context", context != nullptr);
        if (!context) {
            return;
        }
        contexts.push_back(context);
        told("it can", context->supportsTimerQueries(), context->supportsTextureStorage(), context->supportsTextureSwizzle(), context->supportsARGB32Textures(), context->supportsRGTextures(),
             context->supports16BitTextures(), context->supportsBlits(), context->supportsGLES24BitDepthBuffers(), context->hasMapBufferRange(), context->haveBufferStorage(), context->haveSyncFences(),
             context->supportsPackInvert(), context->m_supportsPackedDepthStencil, context->m_supportsIndexedQuads, context->isSoftwareRenderer(), context->hasOpenglExtension("GL_KHR_debug"));
        told("versions", context->openglVersion().toString().toStdString(), context->glslVersion().toString().toStdString(), context->openglExtensions().size());
        for (const auto &other : contexts) {
            told("fits", other->isCompatibleWith(context.get()), context->isCompatibleWith(other.get()));
        }
    }
    void use(int which, int what, int number)
    {
        if (contexts.empty()) {
            return;
        }
        auto &context = contexts[which % contexts.size()];
        const auto show = [](const char *name, GLFramebuffer *target) { told(name, target ? target->handle() : 0); };
        switch (what) {
        case 0:
            told("current", context->makeCurrent(), context->isFailed(), Context::currentContext() == context.get());
            break;
        case 1:
            context->doneCurrent();
            break;
        case 2:
            context->glReadnPixels(1, 2, 3, 4, 5, 6, number, nullptr);
            context->glGetnTexImage(1, 2, 3, 4, number, nullptr);
            context->glGetnUniformfv(1, 2, number, nullptr);
            break;
        case 3:
        case 4:
            context->pushFramebuffer(targets[number % 3].get());
            show("target", context->currentFramebuffer());
            break;
        case 5:
            if (context->currentFramebuffer()) { // see framebuffers.cpp
                show("was", context->popFramebuffer());
            }
            show("target", context->currentFramebuffer());
            break;
        }
    }
    void import(const DmaBufAttributes &buffer) { contexts.empty() ? void() : void(contexts[0]->importDmaBufAsTexture(buffer)); }
    void import(int which, YUVMatrixCoefficients colors, EncodingRange range) { told("imported", display->importBufferAsImage(buffers[which].get(), colors, range)); }
    void lose(int which)
    {
        for (const auto &work : buffers[which]->last) {
            work();
        }
        buffers[which]->last.clear();
    }
};
using Before = Side<Original::EglContext, Original::EglDisplay>;
using After = Side<KWin::EglContext, KWin::EglDisplay>;

static std::string tranchesAsText(const QList<LinuxDmaBufV1Feedback::Tranche> &tranches)
{
    std::string text;
    for (const auto &tranche : tranches) {
        text += std::to_string(tranche.device) + "/" + std::to_string(int(tranche.flags)) + " " + formatsAsText(tranche.formatTable) + "\n";
    }
    return text;
}
static FormatModifierMap randomFormats(int most)
{
    FormatModifierMap formats;
    for (int i = roll(most); i > 0; --i) {
        ModifierList &modifiers = formats[randomFormat()];
        for (int j = roll(6); j > 0; --j) {
            roll(20) ? modifiers.insert(randomModifier()) : modifiers.push_back(randomModifier());
        }
    }
    return formats;
}
static std::unique_ptr<RenderDevice> randomDevice(int most)
{
    auto device = std::make_unique<RenderDevice>(roll(4), FormatsOf{randomFormats(most), {}}, std::nullopt);
    for (const auto &[format, modifiers] : device->egl.all.asKeyValueRange()) {
        if (roll(5)) {
            std::ranges::copy_if(modifiers, std::back_inserter(device->egl.usual[format]), [](uint64_t) { return roll(3); });
        }
    }
    if (roll(2)) {
        device->vulkan = VulkanDevice{roll(5) == 0, device->egl.all};
        device->vulkan->formats.removeIf([](auto) { return roll(4) == 0; });
    }
    return device;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 6000;
    listen();
    QLoggingCategory::setFilterRules(QStringLiteral("opengl.debug=true"));
    int calls = 0, displays = 0, contexts = 0, resets = 0;
    for (int round = 0; round < rounds; ++round) {
        changeDriver();
        for (const char *name : {"KWIN_NO_TIMER_QUERY", "KWIN_PERSISTENT_VBO", "KWIN_GL_DEBUG", "KWIN_USE_BUFFER_AGE"}) {
            roll(4) ? qunsetenv(name) : qputenv(name, roll(2) ? "0" : "1");
        }
        udmabufSetting = roll(3) ? std::nullopt : std::optional<bool>(roll(2));
        const unsigned seed = dice();
        const DrmDevice device{1, roll(3) == 0, roll(3) == 0};
        Before before(seed, device);
        After after(seed, device);
        const auto both = [&](auto &&work) { card = &before.gl, work(before), card = &after.gl, work(after); };
        for (int i = 0; i < 4; ++i) {
            GraphicsBuffer buffer;
            (roll(2) ? buffer.normal : buffer.shared) = randomBuffer();
            both([&](auto &side) { side.buffers.push_back(std::make_unique<GraphicsBuffer>(buffer)); });
        }
        if (before.display && after.display) {
            ++displays;
            for (int step = 5 + roll(40); step > 0; --step) {
                switch (roll(6)) {
                case 0:
                    both([shares = roll(2)](auto &side) { side.addContext(shares); });
                    break;
                case 1:
                    both([buffer = randomBuffer()](auto &side) { side.import(buffer); });
                    break;
                case 2:
                    both([which = roll(4), colors = YUVMatrixCoefficients(roll(4)), range = EncodingRange(roll(2))](auto &side) { side.import(which, colors, range); });
                    break;
                case 3:
                    both([which = roll(4)](auto &side) { side.lose(which); });
                    break;
                default:
                    both([which = roll(10), what = roll(6), number = roll(100)](auto &side) { side.use(which, what, number); });
                }
            }
        }
        contexts += before.contexts.size();
        before.end(), after.end();
        compareLogs("driver", before.gl, after.gl);
        calls += before.gl.log.size();
        resets += std::ranges::count(before.gl.log, "reset detected");
    }
    printf("%d drivers, %d displays, %d contexts, %d of them failed later, %d calls\n", rounds, displays, contexts, resets, calls);

    int tranches = 0;
    GpuManager manager;
    GpuManager::s_self = &manager;
    Card quiet;
    card = &quiet;
    for (int round = 0; round < rounds; ++round) {
        manager.all.clear();
        for (int i = 1 + roll(4); i > 0; --i) {
            manager.all.push_back(randomDevice(30));
        }
        dmabufSetting = roll(5) ? std::nullopt : std::optional<bool>(roll(2));
        RenderDevice *main = manager.all[roll(manager.all.size())].get();
        Original::EglBackend before{main, {}};
        KWin::EglBackend after{main, {}};
        for (int again = roll(2); again >= 0; --again) {
            before.updateDmabufTranches(), after.updateDmabufTranches();
        }
        const std::string a = tranchesAsText(before.m_tranches), b = tranchesAsText(after.m_tranches);
        tranches += before.m_tranches.size();
        if (a != b && ++differences <= 10) {
            printf("formats for programs: original\n%s ours\n%s", a.substr(0, 1000).c_str(), b.substr(0, 1000).c_str());
        }
    }
    printf("%d groups of formats for programs\n%d differ\n", tranches, differences);

    printTimesHeader();
    manager.all.clear();
    for (int i = 0; i < 2; ++i) {
        manager.all.push_back(randomDevice(200));
    }
    quiet.writes = false;
    Original::EglBackend before{manager.all[0].get(), {}};
    KWin::EglBackend after{manager.all[0].get(), {}};
    printTimes("formats for programs", nanoseconds([&] { before.updateDmabufTranches(); }), nanoseconds([&] { after.updateDmabufTranches(); }));
    changeDriver();
    std::unique_ptr<Original::EglDisplay> oldDisplay;
    std::unique_ptr<KWin::EglDisplay> newDisplay;
    driver.displayTexts[EGL_EXTENSIONS] = "EGL_KHR_no_config_context EGL_KHR_surfaceless_context";
    while (!oldDisplay) {
        oldDisplay = Original::EglDisplay::create(EGLDisplay(5), nullptr);
    }
    while (!newDisplay) {
        newDisplay = KWin::EglDisplay::create(EGLDisplay(5), nullptr);
    }
    const DmaBufAttributes buffer = randomBuffer();
    printTimes("telling EGL about a buffer", nanoseconds([&] { keep(oldDisplay->importDmaBufAsImage(buffer)); }), nanoseconds([&] { keep(newDisplay->importDmaBufAsImage(buffer)); }));
    return differences != 0;
}
