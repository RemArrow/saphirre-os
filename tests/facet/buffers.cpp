// Allocates pictures with KWin's original code and with ours: plain memory, memory shared with other programs, memory for a
// graphics card without one, and the driver's. The kernel and the driver are made up. They write down what they are asked for, and
// fail now and then. See tests/facet/compare.sh.
//
// Fixed on purpose, and in the original as well:
// - The size of a picture was counted in 32 bits. Of one that is larger than that, only a part was there, and drawing the rest was
//   a crash. Now there is no such picture, except in memory of the driver, where the size is counted in 64 bits.
// - A picture without any pixels doesn't bother the kernel any more. There was none before either.
// - A driver that has more than four parts for a picture made KWin write behind the end of its list.
#include <QtCore>

#include <climits>
#include <drm_fourcc.h>
#include <fcntl.h>
#include <gbm.h>
#include <memory>
#include <sys/ioctl.h>
#include <linux/dma-buf.h>
#include <sys/mman.h>
#include <unistd.h>
#include <xf86drm.h>

#include "compare.h"
#include "core/drm_formats.h"
#include "facet/buffer.h"

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtFatalMsg)

// What they were asked for, and whether they do it this time. Both sides get the same luck.
static QStringList calls;
static std::mt19937 luck;
static bool isFine() { return luck() % 12; }
template<typename... T>
static void call(const char *name, T... values)
{
    QString text = name;
    ((text += ' ' + QString::number(values)), ...);
    calls << text;
}

struct gbm_bo
{
    int width, height;
    uint32_t format;
    uint64_t modifier;
    int planes;
};
extern "C" {
int gbm_device_get_fd(gbm_device *) { return 77; }
gbm_bo *gbm_bo_create(gbm_device *, uint32_t width, uint32_t height, uint32_t format, uint32_t flags)
{
    call("create", width, height, format, flags);
    return isFine() ? new gbm_bo{int(width), int(height), format, luck() % 3, 1 + int(luck() % 4)} : nullptr;
}
gbm_bo *gbm_bo_create_with_modifiers2(gbm_device *, uint32_t width, uint32_t height, uint32_t format, const uint64_t *modifiers, const unsigned count, uint32_t flags)
{
    call("create from list", width, height, format, flags, count, modifiers[0], modifiers[count - 1]);
    return isFine() ? new gbm_bo{int(width), int(height), format, luck() % 5 ? modifiers[luck() % count] : 99, luck() % 20 ? 1 + int(luck() % 4) : 5} : nullptr;
}
void gbm_bo_destroy(gbm_bo *bo) { delete bo; }
int gbm_bo_get_plane_count(gbm_bo *bo) { return bo->planes; }
uint32_t gbm_bo_get_width(gbm_bo *bo) { return bo->width; }
uint32_t gbm_bo_get_height(gbm_bo *bo) { return bo->height; }
uint32_t gbm_bo_get_format(gbm_bo *bo) { return bo->format; }
uint64_t gbm_bo_get_modifier(gbm_bo *bo) { return bo->modifier; }
int gbm_bo_get_fd_for_plane(gbm_bo *, int plane) { return luck() % 40 ? 10 + plane : -1; }
uint32_t gbm_bo_get_offset(gbm_bo *bo, int plane) { return plane * 1000 + bo->width; }
uint32_t gbm_bo_get_stride_for_plane(gbm_bo *bo, int plane) { return plane * 10 + bo->width * 4; }

int drmIoctl(int, unsigned long request, void *data)
{
    const bool fine = isFine();
    if (request == DRM_IOCTL_MODE_CREATE_DUMB) {
        auto dumb = static_cast<drm_mode_create_dumb *>(data);
        call("dumb", dumb->width, dumb->height, dumb->bpp);
        dumb->handle = 5;
        dumb->pitch = (dumb->width * 4 + 63) & ~63;
    } else {
        call("ioctl", request, *static_cast<uint32_t *>(data));
    }
    return fine ? 0 : -1;
}
int drmPrimeHandleToFD(int, uint32_t handle, uint32_t flags, int *fd)
{
    call("export", handle, flags);
    *fd = 6;
    return isFine() ? 0 : -1;
}
}

static int fakeFile(const char *, unsigned flags) { call("file", flags); return isFine() ? 8 : -1; }
static int fakeTruncate(int fd, off_t size) { call("truncate", fd, size); return isFine() ? 0 : -1; }
static int fakeSeal(int fd, int what, int seals) { call("seal", fd, what, seals); return isFine() ? 0 : -1; }
static void *fakeMap(size_t size) { call("map", size); return isFine() ? reinterpret_cast<void *>(4096) : MAP_FAILED; }
static int fakeSync(int fd, unsigned long, dma_buf_sync *sync) { call("sync", fd, sync->flags); return 0; }

namespace KWin
{

struct FileDescriptor
{
    FileDescriptor() = default;
    explicit FileDescriptor(int fd) : fd(fd) {}
    FileDescriptor(FileDescriptor &&other) : fd(std::exchange(other.fd, -1)) {}
    FileDescriptor &operator=(FileDescriptor &&other) { fd = std::exchange(other.fd, -1); return *this; }
    bool isValid() const { return fd != -1; }
    int get() const { return fd; }
    int fd = -1;
};
#include "buffers-types.inc"

struct GraphicsBufferOptions
{
    QSize size;
    uint32_t format;
    ModifierList modifiers;
    bool software = false;
    bool scanout = false;
    bool render = true;
};

struct GraphicsBuffer
{
    enum MapFlag { Read = 1, Write = 2 };
    Q_DECLARE_FLAGS(MapFlags, MapFlag)
    struct Map
    {
        void *data = nullptr;
        uint32_t stride = 0;
    };
    virtual ~GraphicsBuffer() = default;
    virtual Map map(MapFlags) { return {}; }
    virtual void unmap() {}
    virtual QSize size() const = 0;
    virtual bool hasAlphaChannel() const = 0;
    virtual const DmaBufAttributes *dmabufAttributes() const { return nullptr; }
    virtual const ShmAttributes *shmAttributes() const { return nullptr; }
    virtual const HostMemoryAttributes *hostDataAttributes() const { return nullptr; }
    virtual uint32_t format() const = 0;
    virtual uint64_t modifier() const = 0;
    virtual uint32_t pitch() const = 0;
    static bool alphaChannelFromDrmFormat(uint32_t format)
    {
        const auto info = FormatInfo::get(format);
        return info && info->alphaBits > 0;
    }
};

struct GraphicsBufferAllocator
{
    virtual ~GraphicsBufferAllocator() = default;
    virtual GraphicsBuffer *allocate(const GraphicsBufferOptions &options) = 0;
    static uint64_t align(uint64_t size, uint64_t minimum) { return (size + minimum - 1) / minimum * minimum; }
};

struct MemoryMap
{
    MemoryMap(int size, int, int, int, off_t) : m_data(fakeMap(size)), m_size(size) {}
    MemoryMap(MemoryMap &&other) : m_data(std::exchange(other.m_data, MAP_FAILED)), m_size(other.m_size) {}
    bool isValid() const { return m_data != MAP_FAILED; }
    void *data() const { return m_data; }
    void *m_data;
    int m_size;
};
static void asyncMunmap(void *, size_t size) { call("unmap", size); }

struct DrmDevice
{
    gbm_device *gbmDevice() const { return nullptr; }
    dev_t deviceId() const { return 226; }
    std::optional<int> busType() const { return bus; }
    std::optional<int> bus;
};

struct GpuManager
{
    static GpuManager *self() { static GpuManager all; return &all; }
    const FileDescriptor &udmabuf() const { return device; }
    std::optional<DmaBufAttributes> createUdmabuf(const ShmAttributes *memory)
    {
        call("lend", memory->fd.get(), memory->stride, memory->offset, memory->size.width(), memory->size.height(), memory->format);
        if (!isFine()) {
            return std::nullopt;
        }
        DmaBufAttributes all{.planeCount = 1, .width = memory->size.width(), .height = memory->size.height(), .format = memory->format, .device = 9};
        all.fd[0] = FileDescriptor(12);
        all.pitch[0] = memory->stride;
        return all;
    }
    FileDescriptor device;
};

}
using namespace KWin;

// Whether the size of a picture doesn't fit into a number of 32 bits
static bool isImpossible(const QSize &size, int side, int row, uint32_t bits, uint64_t alignment, uint32_t most)
{
    if (size.isEmpty()) {
        return true;
    }
    const auto align = [](__int128 value, __int128 to) { return (value + to - 1) / to * to; };
    return align(align(align(size.width(), side) * bits / 8, row) * align(size.height(), side), alignment) > most;
}

#define HAVE_MEMFD 1
#define HAVE_GBM_BO_GET_FD_FOR_PLANE 1
#define memfd_create fakeFile
#define ftruncate fakeTruncate
#define fcntl fakeSeal
#define ioctl fakeSync
#define mmap(address, size, ...) fakeMap(size)
namespace Original
{
#include "buffers-old.inc"
}
namespace Ours
{
#include "buffers-new.inc"
}
#undef mmap

template<typename T, size_t N>
static T any(const std::array<T, N> &all) { return all[roll(N)]; }

static int side() { return roll(8) ? 1 + roll(5000) : any(std::array{0, -1, 1, 64, 65, 16384, 32767, 32768, 65536, 1 << 28, INT_MAX, INT_MIN}); }

struct Result
{
    QStringList text;
    bool worked = false;
};

template<typename Allocate>
static Result run(uint32_t seed, Allocate &&allocate)
{
    calls.clear();
    luck.seed(seed);
    Result result;
    if (const std::unique_ptr<GraphicsBuffer> buffer(allocate()); buffer) {
        result.worked = true;
        call("buffer", buffer->size().width(), buffer->size().height(), buffer->hasAlphaChannel(), buffer->format(), buffer->modifier(), buffer->pitch());
        if (auto attributes = buffer->dmabufAttributes()) {
            call("driver", attributes->planeCount, attributes->width, attributes->height, attributes->format, attributes->modifier, uint64_t(attributes->device));
            for (int i = 0; i < 4; ++i) {
                call("part", attributes->fd[i].get(), attributes->offset[i], attributes->pitch[i]);
            }
        } else if (auto attributes = buffer->shmAttributes()) {
            call("shared", attributes->fd.get(), attributes->stride, attributes->offset, attributes->size.width(), attributes->size.height(), attributes->format);
        } else if (auto attributes = buffer->hostDataAttributes()) {
            call("plain", attributes->size.width(), attributes->size.height(), attributes->stride, attributes->format, attributes->sizeInBytes);
            // All of it has to be there.
            for (size_t i = 0; i < attributes->sizeInBytes; i += 4096) {
                attributes->data[i] = std::byte(1);
            }
        }
        const auto map = buffer->map(GraphicsBuffer::Read);
        call("mapped", quintptr(map.data), map.stride);
    }
    result.text = calls;
    return result;
}

int main(int argc, char **argv)
{
    qInstallMessageHandler([](QtMsgType type, const QMessageLogContext &, const QString &text) {
        if (type == QtInfoMsg) {
            printf("%s\n", qPrintable(text));
        }
    });
    const int rounds = argc > 1 ? atoi(argv[1]) : 400000;
    std::vector<uint32_t> formats{0, 1234, DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888};
    for (const auto &[format, info] : FormatInfo::s_knownFormats) {
        formats.push_back(format);
    }
    std::ranges::sort(formats);
    int worked[4] = {}, wrong[4] = {};
    for (int round = 0; round < rounds; ++round) {
        const int kind = roll(4);
        GraphicsBufferOptions options{.size = QSize(side(), side()), .format = formats[roll(formats.size())], .software = kind == 0 || roll(3) == 0, .scanout = roll(2) == 0, .render = roll(2) == 0};
        if (kind == 2 && roll(20)) {
            options.size = QSize(roll(300), roll(300)); // this one is really there
        }
        for (int i = roll(4); i > 0; --i) {
            options.modifiers.insert(any(std::array<uint64_t, 5>{DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_INVALID, 7, 8}));
        }
        DrmDevice device{.bus = any(std::array<std::optional<int>, 4>{std::nullopt, DRM_BUS_PCI, DRM_BUS_FAUX, DRM_BUS_PLATFORM})};
        GpuManager::self()->device = FileDescriptor(roll(5) ? 3 : -1);
        const size_t alignment = any(std::array<size_t, 3>{16, 64, 4096});
        const uint32_t seed = dice();
        const auto both = [&](auto &&before, auto &&after) {
            // Gigabytes of plain memory are nothing for this computer. More than that is refused.
            const qint64 pixels = qint64(options.size.width()) * options.size.height();
            if (kind == 2 && pixels > 1 << 24 && pixels < 1ll << 33) {
                return;
            }
            const Result old = run(seed, [&] { return before.allocate(options); });
            const Result now = run(seed, [&] { return after.allocate(options); });
            worked[kind] += old.worked;
            if (old.text != now.text && ++wrong[kind] < 3) {
                qInfo() << kind << options.size << options.format << options.modifiers << "\n" << old.text << "\n" << now.text;
            }
        };
        switch (kind) {
        case 0: both(Original::ShmGraphicsBufferAllocator(), Ours::ShmGraphicsBufferAllocator()); break;
        case 1: both(Original::UDmabufAllocator(), Ours::UDmabufAllocator()); break;
        case 2: both(Original::HostMemoryGraphicsBufferAllocator(alignment), Ours::HostMemoryGraphicsBufferAllocator(alignment)); break;
        case 3: both(Original::GbmGraphicsBufferAllocator(&device), Ours::GbmGraphicsBufferAllocator(&device)); break;
        }
    }
    for (int kind = 0; kind < 4; ++kind) {
        printf("%s: %d of %d pictures worked, %d differ\n", std::array{"shared", "lent", "plain", "of a driver"}[kind], worked[kind], rounds / 4, wrong[kind]);
    }

    GpuManager::self()->device = FileDescriptor(3);
    DrmDevice device;
    const auto time = [&](auto &&allocator) {
        const GraphicsBufferOptions options{.size = QSize(1920, 1200), .format = DRM_FORMAT_ARGB8888, .modifiers = {DRM_FORMAT_MOD_LINEAR, 7}};
        return nanoseconds([&] {
            luck.seed(1);
            calls.clear();
            delete allocator.allocate(options);
        });
    };
    printTimesHeader();
    printTimes("ask for shared memory", time(Original::UDmabufAllocator()), time(Ours::UDmabufAllocator()));
    printTimes("ask the driver", time(Original::GbmGraphicsBufferAllocator(&device)), time(Ours::GbmGraphicsBufferAllocator(&device)));
    return std::ranges::any_of(wrong, std::identity());
}
