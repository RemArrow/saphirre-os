// Stand-ins for everything of KWin's that a recording needs, for both sides. See cast.cpp.
#pragma once
#include "cast.h"
#ifdef KWin
#include "original/core/drm_formats.h"
#include "original/core/region.h"
#else
#include "core/drm_formats.h"
#include "core/region.h"
#endif

#include <QLoggingCategory>
#include <QObject>
#include <span>

#undef glFinish
#undef glFlush
#define glFinish() did("finish")
#define glFlush() did("flush")
#define EGL_TRUE 1

Q_DECLARE_LOGGING_CATEGORY(KWIN_SCREENCAST)

namespace KWin
{
struct FileDescriptor
{
    int number = -1;
};
struct DmaBufAttributes
{
    int planeCount, width, height;
    uint32_t format;
    uint64_t modifier;
};
struct GraphicsBufferOptions
{
    QSize size;
    uint32_t format;
    ModifierList modifiers;
    bool software = false;
    bool scanout = false;
    bool render = true;
};
inline void tell(const char *what, const GraphicsBufferOptions &options)
{
    did(what, options.size.width(), options.size.height(), options.format, options.software, options.scanout, options.render);
    for (uint64_t modifier : options.modifiers) {
        did("modifier", QString::number(modifier));
    }
}
struct GraphicsBuffer
{
    std::optional<DmaBufAttributes> attributes;
    const DmaBufAttributes *dmabufAttributes() const { return attributes ? &*attributes : nullptr; }
    void drop() { did("drop"), delete this; }
};
struct GraphicsBufferAllocator
{
    GraphicsBuffer *allocate(const GraphicsBufferOptions &options)
    {
        tell("allocate", options);
        if (!roll(world.stubborn) || options.modifiers.isEmpty()) {
            return nullptr;
        }
        auto buffer = new GraphicsBuffer;
        if (roll(world.stubborn)) {
            buffer->attributes = DmaBufAttributes(1 + roll(4), options.size.width() + !roll(30), options.size.height(), options.format, options.modifiers[roll(options.modifiers.size())]);
        }
        return buffer;
    }
};
struct GLPlatform
{
    bool isNvidia() const { return world.nvidia; }
};
struct GLTexture
{
};
struct GLFramebuffer
{
    bool works = roll(world.stubborn);
    GLFramebuffer(GLTexture *) {}
    bool valid() const { return works; }
};
struct EglContext
{
    GLPlatform platform;
    bool makeCurrent() { return world.current; }
    bool isSoftwareRenderer() const { return world.software; }
    GLPlatform *glPlatform() { return &platform; }
    std::shared_ptr<GLTexture> importDmaBufAsTexture(const DmaBufAttributes &attributes)
    {
        did("import", attributes.width, attributes.height, attributes.format);
        return roll(world.stubborn) ? std::make_shared<GLTexture>() : nullptr;
    }
};
struct EglDisplay
{
};
struct EGLNativeFence
{
    EGLNativeFence(EglDisplay *) { did("fence"); }
    static EGLNativeFence importFence(EglDisplay *, FileDescriptor &&fd)
    {
        did("import fence", fd.number);
        return EGLNativeFence(nullptr);
    }
    int waitSync() { return did("wait"), EGL_TRUE; }
    FileDescriptor takeFileDescriptor() { return {7}; }
};
struct DrmDevice
{
    bool supportsSyncObjTimelines() const { return world.timelines; }
};
struct RenderDevice
{
    GraphicsBufferAllocator buffers;
    EglDisplay display;
    DrmDevice device;
    std::shared_ptr<EglContext> context = std::make_shared<EglContext>();
    GraphicsBufferAllocator *allocator() { return &buffers; }
    EglDisplay *eglDisplay() { return &display; }
    DrmDevice *drmDevice() { return &device; }
    std::shared_ptr<EglContext> eglContext() { return world.context ? context : nullptr; }
};
inline RenderDevice theCard, theOtherCard;

struct SyncTimeline
{
    bool isMaterialized(uint64_t point) { return did("materialized", point), roll(4); }
    FileDescriptor exportSyncFile(uint64_t point) { return did("export", point), FileDescriptor(int(point)); }
    void moveInto(uint64_t point, FileDescriptor &&fd) { did("move into", point, fd.number); }
};
struct ScreenCastBuffer
{
    int m_age = 0;
    virtual ~ScreenCastBuffer() { did("buffer gone"); }
};
struct DmaBufScreenCastBuffer : ScreenCastBuffer
{
    std::unique_ptr<GLFramebuffer> framebuffer = std::make_unique<GLFramebuffer>(nullptr);
    std::unique_ptr<SyncTimeline> synctimeline;
    static DmaBufScreenCastBuffer *create(RenderDevice *, pw_buffer *buffer, const GraphicsBufferOptions &options)
    {
        tell("on the card", options);
        if (!roll(world.stubborn)) {
            return nullptr;
        }
        buffer->buffer->datas[0].type = SPA_DATA_DmaBuf;
        auto made = new DmaBufScreenCastBuffer;
        if (spa_buffer_find_meta(buffer->buffer, SPA_META_SyncTimeline)) {
            made->synctimeline = std::make_unique<SyncTimeline>();
        }
        return made;
    }
};
struct MemFdScreenCastBuffer : ScreenCastBuffer
{
    struct
    {
        QImage *image() { return nullptr; }
    } view;
    static MemFdScreenCastBuffer *create(pw_buffer *buffer, const GraphicsBufferOptions &options)
    {
        tell("in memory", options);
        if (!roll(world.stubborn)) {
            return nullptr;
        }
        buffer->buffer->datas[0].type = SPA_DATA_MemFd;
        return new MemFdScreenCastBuffer;
    }
};

struct RenderBackend
{
    FormatModifierMap supportedFormats() const
    {
        FormatModifierMap map;
        for (const auto &[format, modifiers] : world.formats) {
            map[format] = QList<uint64_t>(modifiers.begin(), modifiers.end());
        }
        return map;
    }
};
struct Compositor
{
    RenderBackend render;
    static Compositor *self()
    {
        static Compositor compositor;
        return &compositor;
    }
    RenderDevice *primaryDevice() { return &theCard; }
    RenderBackend *backend() { return &render; }
};
struct Cursor
{
    QPointF pos() const { return world.pointerAt; }
    QPointF hotspot() const { return world.tip; }
    RectF rect() const { return RectF({0, 0}, world.pointerSize); }
};
struct Application
{
    Application cursorImage() const { return {}; }
    QImage image() const { return world.image; }
};
inline Application *kwinApp()
{
    static Application application;
    return &application;
}
struct LogicalOutput
{
    Screen screen;
    Rect geometry() const { return Rect(screen.place); }
    uint32_t refreshRate() const { return screen.refresh; }
    double scale() const { return screen.scale; }
};
struct Workspace
{
    QList<LogicalOutput *> outputs() const
    {
        static std::vector<LogicalOutput> all;
        all.clear();
        for (const Screen &screen : world.screens) {
            all.push_back({screen});
        }
        QList<LogicalOutput *> list;
        for (LogicalOutput &output : all) {
            list.push_back(&output);
        }
        return list;
    }
};
inline Workspace *workspace()
{
    static Workspace workspace;
    return &workspace;
}

class Cursors : public QObject
{
    Q_OBJECT
public:
    Cursor cursor;
    static Cursors *self()
    {
        static Cursors cursors;
        return &cursors;
    }
    Cursor *currentCursor() { return world.pointer ? &cursor : nullptr; }
Q_SIGNALS:
    void currentCursorChanged();
    void positionChanged();
};
class GpuManager : public QObject
{
    Q_OBJECT
public:
    static GpuManager *self()
    {
        static GpuManager manager;
        return &manager;
    }
Q_SIGNALS:
    void renderDeviceRemoved(RenderDevice *device);
};
class PipeWireCore : public QObject
{
    Q_OBJECT
public:
    QString m_error;
    pw_core *pwCore = nullptr;
Q_SIGNALS:
    void pipewireFailed(const QString &message);
};
class VsyncSource : public QObject
{
    Q_OBJECT
public:
    static inline VsyncSource *last = nullptr;
    VsyncSource() { last = this; }
    void setRefreshRate(int rate) { did("rate", rate); }
    void arm(std::chrono::nanoseconds) { world.armed = true, did("arm"); }
    void disarm() { world.armed = false, did("disarm"); }
Q_SIGNALS:
    void vblankOccurred(std::chrono::nanoseconds timestamp);
};
struct ScreencastV1Interface
{
    enum CursorMode {
        Hidden = 1,
        Embedded = 2,
        Metadata = 4,
    };
};
}
