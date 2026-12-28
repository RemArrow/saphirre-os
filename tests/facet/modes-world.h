// Stand-ins for everything around DrmConnector. modes.cpp includes this twice, once around KWin's original code and once
// around ours.
class DrmGpu
{
public:
    const Card *card;
    int fd() const { return 3; }
    bool atomicModeSetting() const { return card->atomic; }
};
class DrmAtomicCommit;
struct DrmCrtc
{
    int pipeIndex() const { return 0; }
};

struct Freer
{
    void operator()(drmModeConnector *connector) const
    {
        delete[] connector->modes;
        delete connector;
    }
    void operator()(drmModePropertyBlobRes *blob) const { delete blob; }
};
template<typename T> using DrmUniquePtr = std::unique_ptr<T, Freer>;
static const Card *asked = nullptr; // the screen that the library below tells about
static drmModeConnector *drmModeGetConnector(int, uint32_t)
{
    if (asked->gone) {
        return nullptr;
    }
    auto connector = new drmModeConnector{};
    connector->connector_type = asked->type;
    connector->connector_type_id = asked->number;
    connector->connection = drmModeConnection(asked->connection);
    connector->subpixel = drmModeSubPixel(asked->subpixel);
    connector->mmWidth = asked->size.width();
    connector->mmHeight = asked->size.height();
    connector->count_modes = asked->modes.size();
    connector->modes = new drmModeModeInfo[asked->modes.size()];
    std::ranges::copy(asked->modes, connector->modes);
    return connector;
}
static const char *drmModeGetConnectorTypeName(uint32_t type) { return type == 77 ? nullptr : type == DRM_MODE_CONNECTOR_eDP ? "eDP" : "other"; }
static drmModePropertyBlobRes *drmModeGetPropertyBlob(int, uint32_t id)
{
    const QByteArray &data = id % 2 ? asked->edid : asked->path; // another EDID has another number
    return new drmModePropertyBlobRes{id, uint32_t(data.size()), const_cast<char *>(data.data())};
}
static int drmModeObjectSetProperty(int, uint32_t, uint32_t, uint32_t, uint64_t) { return 0; }

struct DrmPropertyList
{
    std::optional<std::pair<std::shared_ptr<drmModePropertyRes>, uint64_t>> takeProperty(const QByteArray &name) const
    {
        const auto it = asked->properties.find(name);
        return it == asked->properties.end() ? std::nullopt : std::optional(std::pair(it->second.kernels, it->second.value));
    }
};
class DrmObject
{
    DrmGpu *m_gpu;
    uint32_t m_id, m_type;

public:
    DrmObject(DrmGpu *gpu, uint32_t id, uint32_t type)
        : m_gpu(gpu)
        , m_id(id)
        , m_type(type)
    {
    }
    virtual ~DrmObject() = default;
    virtual bool updateProperties() = 0;
    virtual void disable(DrmAtomicCommit *commit) = 0;
    DrmGpu *gpu() const { return m_gpu; }
    uint32_t id() const { return m_id; }
    uint32_t type() const { return m_type; }
    DrmPropertyList queryProperties() const { return {}; }
};

#ifdef ORIGINAL
#include "modes-property-old.inc"
#else
#include "modes-property-new.inc"
#endif

class DrmAtomicCommit
{
public:
    void addProperty(const DrmProperty &, uint64_t) { }
};
struct DrmBlob
{
    static std::shared_ptr<DrmBlob> create(DrmGpu *, const void *, size_t) { return std::make_shared<DrmBlob>(); }
};
// An EDID as text: name, serial number, width and height
class Edid
{
    QList<QByteArray> parts;

public:
    Edid() = default;
    Edid(const void *data, uint32_t size) : parts(QByteArray(static_cast<const char *>(data), size).split('/')) { }
    bool isValid() const { return parts.size() == 4; }
    QByteArray raw() const { return parts.join('/'); }
    QByteArray monitorName() const { return parts.value(0); }
    QByteArray serialNumber() const { return parts.value(1); }
    QString nameString() const { return QString::fromUtf8(parts.value(0) + '+' + parts.value(1)); }
    QSize physicalSize() const { return isValid() ? QSize(parts[2].toInt(), parts[3].toInt()) : QSize(); }
};
struct BackendOutput
{
    enum class RgbRange { Automatic, Full, Limited };
    enum class SubPixel { Unknown, None, Horizontal_RGB, Horizontal_BGR, Vertical_RGB, Vertical_BGR };
};

#ifdef ORIGINAL
#include "modes-old.inc"
#else
#include "modes-new.inc"
#endif

// One connector while its screen changes
struct Life
{
    DrmGpu gpu;
    DrmConnector connector{&gpu, 1};
    QList<std::shared_ptr<DrmConnectorMode>> last;

    explicit Life(const Card &card)
        : gpu{&card}
    {
    }
    std::vector<uint64_t> look(const Card &card, bool first)
    {
        gpu.card = asked = &card;
        std::vector<uint64_t> seen{first ? connector.init() : connector.updateProperties()};
        if (!seen[0] && card.gone && first) {
            return seen; // there is nothing to ask
        }
        seen.insert(seen.end(), {connector.isConnected(), connector.isInternal(), connector.isNonDesktop(), connector.m_possibleCrtcs, uint64_t(connector.subpixel())});
        seen.insert(seen.end(), {qHash(connector.connectorName()), qHash(connector.modelName()), qHash(connector.mstPath()), uint64_t(connector.physicalSize().width()), uint64_t(connector.physicalSize().height())});
        const auto modes = connector.modes();
        seen.push_back(modes.size());
        for (qsizetype i = 0; i < modes.size(); ++i) {
            const auto &mode = modes[i];
            seen.insert(seen.end(), {uint64_t(mode->size().width()), uint64_t(mode->size().height()), mode->refreshRate(), uint64_t(mode->flags().toInt()), uint64_t(last.indexOf(mode))});
            seen.push_back(mode->nativeMode()->clock ? mode->vblankTime().count() : 0); // see above
            const auto bytes = reinterpret_cast<const uint8_t *>(mode->nativeMode());
            seen.insert(seen.end(), bytes, bytes + sizeof(drmModeModeInfo));
            const auto &other = *modes[(i * 7 + 3) % modes.size()];
            seen.insert(seen.end(), {*mode == other, other == *mode->nativeMode()});
        }
        for (int i = 0; i < 4; ++i) {
            seen.push_back(DrmConnector::toKWinTransform(DrmConnector::PanelOrientation(i)).kind());
        }
        last = modes;
        return seen;
    }
};
