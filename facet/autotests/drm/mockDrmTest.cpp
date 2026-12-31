/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include <QElapsedTimer>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QSize>
#include <QTest>

#include "mock_drm.h"

#include "core/gpumanager.h"
#include "core/graphicsbuffer.h"
#include "core/outputconfiguration.h"
#include "core/outputlayer.h"
#include "core/renderbackend.h"
#include "core/renderloop_p.h"
#include "core/session.h"
#include "drm_backend.h"
#include "drm_buffer.h"
#include "drm_connector.h"
#include "drm_crtc.h"
#include "drm_egl_backend.h"
#include "drm_gpu.h"
#include "drm_layer.h"
#include "drm_output.h"
#include "drm_pipeline.h"
#include "drm_plane.h"
#include "drm_pointer.h"
#include "drm_render_backend.h"
#include "wayland/clientconnection.h"
#include "wayland/display.h"
#include "wayland/drmlease_v1.h"
#include "wayland/drmlease_v1_p.h"

#include <drm_fourcc.h>
#include <fcntl.h>
#include <numeric>
#include <sys/socket.h>
#include <sys/utsname.h>

using namespace KWin;
using namespace std::chrono_literals;

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtWarningMsg)
Q_LOGGING_CATEGORY(KWIN_OPENGL, "kwin_scene_opengl", QtWarningMsg)
Q_LOGGING_CATEGORY(KWIN_VIRTUALKEYBOARD, "kwin_virtualkeyboard", QtWarningMsg)

// The render node: it draws and cannot drive a screen. Every mode-setting call goes to the mock.
static std::unique_ptr<MockGpu> findPrimaryDevice(int crtcCount)
{
    const int deviceCount = drmGetDevices2(0, nullptr, 0);
    if (deviceCount <= 0) {
        return nullptr;
    }

    QList<drmDevice *> devices(deviceCount);
    if (drmGetDevices2(0, devices.data(), devices.size()) < 0) {
        return nullptr;
    }
    auto deviceCleanup = qScopeGuard([&devices]() {
        drmFreeDevices(devices.data(), devices.size());
    });

    for (drmDevice *device : std::as_const(devices)) {
        if (device->available_nodes & (1 << DRM_NODE_RENDER)) {
            int fd = open(device->nodes[DRM_NODE_RENDER], O_RDWR | O_CLOEXEC);
            if (fd != -1) {
                return std::make_unique<MockGpu>(fd, device->nodes[DRM_NODE_RENDER], crtcCount);
            }
        }
    }

    return nullptr;
}

// Layers with pictures that nobody has painted, so that no graphics card is needed.
class BlankBuffer : public GraphicsBuffer
{
public:
    explicit BlankBuffer(const QSize &size)
        : m_size(size)
    {
    }
    QSize size() const override
    {
        return m_size;
    }
    bool hasAlphaChannel() const override
    {
        return false;
    }
    const DmaBufAttributes *dmabufAttributes() const override
    {
        return &m_attributes;
    }
    uint32_t format() const override
    {
        return DRM_FORMAT_XRGB8888;
    }
    uint64_t modifier() const override
    {
        return DRM_FORMAT_MOD_LINEAR;
    }
    uint32_t pitch() const override
    {
        return 4 * m_size.width();
    }

private:
    QSize m_size;
    DmaBufAttributes m_attributes;
};

class BlankLayer : public DrmPipelineLayer
{
public:
    using DrmPipelineLayer::DrmPipelineLayer;

    bool preparePresentationTest() override
    {
        const uint32_t none[4]{};
        uint32_t id = 0;
        m_formats = chooseDrawnFormats();
        const QSize size = targetRect().size();
        if (drmModeAddFB2(gpu()->fd(), size.width(), size.height(), DRM_FORMAT_XRGB8888, none, none, none, &id, 0) != 0) {
            return false;
        }
        const auto buffer = new BlankBuffer(size);
        m_buffer = std::make_shared<DrmFramebuffer>(std::make_shared<DrmFramebufferData>(gpu(), id, buffer), buffer, FileDescriptor{});
        buffer->drop();
        return true;
    }
    std::shared_ptr<DrmFramebuffer> currentBuffer() const override
    {
        return m_buffer;
    }
    std::optional<OutputLayerBeginFrameInfo> beginFrame(OutputFrame *) override
    {
        return std::nullopt;
    }
    bool endFrame(const Region &, const Region &, OutputFrame *) override
    {
        return false;
    }
    void releaseBuffers() override
    {
        m_buffer.reset();
    }
    BackendOutput *shownOn() const
    {
        return m_output;
    }
    // the ones that the last test was with, and that the picture after it has to be drawn with
    const FormatModifierMap &testedFormats() const
    {
        return m_formats;
    }

private:
    FormatModifierMap m_formats;
    std::shared_ptr<DrmFramebuffer> m_buffer;
};

class BlankBackend : public DrmRenderBackend
{
public:
    explicit BlankBackend(DrmBackend *backend)
        : m_backend(backend)
    {
        backend->setRenderBackend(this);
    }
    ~BlankBackend() override
    {
        m_backend->setRenderBackend(nullptr);
    }
    std::unique_ptr<DrmPipelineLayer> createDrmPlaneLayer(DrmPlane *plane) override
    {
        return std::make_unique<BlankLayer>(plane);
    }
    std::unique_ptr<DrmPipelineLayer> createDrmPlaneLayer(DrmGpu *, DrmPlane::TypeIndex type) override
    {
        return std::make_unique<BlankLayer>(type);
    }
    std::unique_ptr<DrmOutputLayer> createLayer(DrmVirtualOutput *) override
    {
        return nullptr;
    }

private:
    DrmBackend *const m_backend;
};

class DrmTest : public QObject
{
    Q_OBJECT
private Q_SLOTS:
    void init();
    void cleanup();

    void testAmsDetection();
    void testOutputDetection_data();
    void testOutputDetection();
    void testZeroModesHandling();
    void testModeFiltering_data();
    void testModeFiltering();
    void testModeGeneration_data();
    void testModeGeneration();
    void testConnectorLifetime();
    void testModeset_data();
    void testModeset();
    void testVrrChange();
    void testLeaseDisconnectReconnect();
    void testLeaseAvailableWhenClientExitsBeforeQueuedReoffer();
    void testOtherScreen();
    void testImpossibleModes();
    void testRefusals_data();
    void testRefusals();
    void testLeaseMovesOthers();
    void testLostPageflip_data();
    void testLostPageflip();
    void testModesetRefusedAfterTest();
    void testTearingFormats();
    void testRefusedPictures();
    void testRefusedBeforeModeset();
    void testSlowMode();
    void testLegacyRollback_data();
    void testLegacyRollback();
    void testLegacySwitchOff();
    void testLegacyHdr();
};

// A card with a backend that needs no real one. The first output shows a picture, with nothing on its way.
struct BlankScreens
{
    explicit BlankScreens(MockGpu *mockGpu)
        : session(Session::create(Session::Type::Noop))
        , backend(std::make_unique<DrmBackend>(session.get()))
        , renderBackend(std::make_unique<BlankBackend>(backend.get()))
        , gpu(std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode)))
    {
        gpu->updateOutputs();
        outputs = gpu->drmOutputs();
        for (DrmOutput *output : std::as_const(outputs)) {
            output->renderLoop()->inhibit(); // there is no compositor
        }
        gpu->createLayers();
        outputs[0]->pipeline()->setEnable(true);
        works = gpu->testPendingConfiguration().has_value();
        for (DrmOutput *output : std::as_const(outputs)) {
            output->pipeline()->applyPendingChanges();
        }
        outputs[0]->pipeline()->maybeModeset(frame(PresentationMode::VSync));
        works = works && QTest::qWaitFor([this]() {
            return !gpu->needsModeset();
        });
    }

    std::shared_ptr<OutputFrame> frame(PresentationMode mode, int output = 0)
    {
        outputs[output]->renderLoop()->prepareNewFrame();
        const auto frame = std::make_shared<OutputFrame>(outputs[output]->renderLoop(), 16ms);
        frame->setPresentationMode(mode);
        return frame;
    }

    BlankLayer *layer(int output) const
    {
        return static_cast<BlankLayer *>(outputs[output]->pipeline()->layers().front());
    }

    std::unique_ptr<Session> session;
    std::unique_ptr<DrmBackend> backend;
    std::unique_ptr<BlankBackend> renderBackend;
    std::unique_ptr<DrmGpu> gpu;
    QList<DrmOutput *> outputs;
    bool works = false;
};

// Of a display that can show HDR
static QByteArray makeEdid(char serial)
{
    QByteArray edid = QByteArray::fromHex("00ffffffffffff00") + QByteArray(120, 0) + QByteArray::fromHex("02030c00e3060401e3058000");
    edid.resize(256, 0);
    edid[12] = serial;
    edid[18] = 1; // the version
    edid[19] = 4;
    for (const int entry : {54, 72, 90, 108}) {
        edid[entry + 3] = 0x10; // nothing in there
    }
    edid[126] = 1; // how many more blocks there are
    edid[127] = -std::accumulate(edid.cbegin(), edid.cbegin() + 127, 0);
    return edid;
}

static void verifyCleanup(MockGpu *mockGpu)
{
    QVERIFY(mockGpu->drmConnectors.isEmpty());
    QVERIFY(mockGpu->drmEncoders.isEmpty());
    QVERIFY(mockGpu->drmCrtcs.isEmpty());
    QVERIFY(mockGpu->drmPlanes.isEmpty());
    QVERIFY(mockGpu->drmPlaneRes.isEmpty());
    QVERIFY(mockGpu->fbs.isEmpty());
    QVERIFY(mockGpu->drmProps.isEmpty());
    QVERIFY(mockGpu->drmObjectProperties.isEmpty());
    QVERIFY(mockGpu->drmPropertyBlobs.isEmpty());
}

void DrmTest::init()
{
    // as this is not an integration test, we need to initialize it manually
    GpuManager::s_self = std::make_unique<GpuManager>();
}

void DrmTest::cleanup()
{
    GpuManager::s_self.reset();
}

void DrmTest::testAmsDetection()
{
    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());

    // gpu without planes should use legacy mode
    {
        const auto mockGpu = findPrimaryDevice(0);
        auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
        QVERIFY(!gpu->atomicModeSetting());
    }

    // gpu with planes should use AMS
    {
        const auto mockGpu = findPrimaryDevice(0);
        mockGpu->planes << std::make_shared<MockPlane>(mockGpu.get(), PlaneType::Primary, 0);
        auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
        gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
        QVERIFY(gpu->atomicModeSetting());
    }

    // but not if the kernel doesn't allow it
    {
        const auto mockGpu = findPrimaryDevice(0);
        mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = 0;
        auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
        QVERIFY(!gpu->atomicModeSetting());
        gpu.reset();
        verifyCleanup(mockGpu.get());
    }
}

void DrmTest::testOutputDetection_data()
{
    QTest::addColumn<bool>("atomicModeSetting");

    QTest::addRow("AMS") << true;
    QTest::addRow("legacy") << false;
}

void DrmTest::testOutputDetection()
{
    const auto mockGpu = findPrimaryDevice(5);
    QFETCH(bool, atomicModeSetting);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = atomicModeSetting;

    const auto one = std::make_shared<MockConnector>(mockGpu.get());
    const auto two = std::make_shared<MockConnector>(mockGpu.get());
    const auto vr = std::make_shared<MockConnector>(mockGpu.get(), true);
    mockGpu->connectors.push_back(one);
    mockGpu->connectors.push_back(two);
    mockGpu->connectors.push_back(vr);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    QVERIFY(gpu->updateOutputs());
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    // 3 outputs should be detected, one of them non-desktop
    const auto outputs = gpu->drmOutputs();
    QCOMPARE(outputs.size(), 3);
    const auto vrOutput = std::find_if(outputs.begin(), outputs.end(), [](const auto &output) {
        return output->isNonDesktop();
    });
    QVERIFY(vrOutput != outputs.end());
    QVERIFY(static_cast<DrmOutput *>(*vrOutput)->connector()->id() == vr->id);

    // test hotunplugging
    mockGpu->connectors.removeOne(one);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 2);

    // test hotplugging
    mockGpu->connectors.push_back(one);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 3);

    // connector state changing to disconnected should count as a hotunplug
    one->connection = DRM_MODE_DISCONNECTED;
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 2);

    // don't crash if all connectors are disconnected
    two->connection = DRM_MODE_DISCONNECTED;
    vr->connection = DRM_MODE_DISCONNECTED;
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testZeroModesHandling()
{
    const auto mockGpu = findPrimaryDevice(5);

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    // connector with zero modes should be ignored
    conn->modes.clear();
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    // once it has modes, it should be detected
    conn->addMode(1920, 1080, 60);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);

    // if an update says it has no modes anymore but it's still connected, ignore that
    conn->modes.clear();
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    QVERIFY(!gpu->drmOutputs().constFirst()->modes().empty());

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testModeFiltering_data()
{
    QTest::addColumn<QSize>("smallModeSize");
    QTest::addColumn<bool>("preferredMode");
    QTest::addColumn<bool>("expectSmallMode");

    QTest::newRow("preferred-small")
        << QSize(320, 240) << true << true;

    QTest::newRow("non-preferred-small")
        << QSize(320, 240) << false << false;

    QTest::newRow("minimum-size")
        << QSize(640, 480) << false << true;
}

void DrmTest::testModeFiltering()
{
    QFETCH(QSize, smallModeSize);
    QFETCH(bool, preferredMode);
    QFETCH(bool, expectSmallMode);

    const auto mockGpu = findPrimaryDevice(5);

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->modes.clear();
    conn->addMode(1920, 1080, 60);
    conn->addMode(smallModeSize.width(), smallModeSize.height(), 60, preferredMode);
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(
        backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);

    const auto modes = gpu->drmOutputs().front()->modes();
    QCOMPARE(modes.size(), expectSmallMode ? 2 : 1);

    bool foundNormalMode = false;
    bool foundSmallMode = false;
    for (const auto &mode : modes) {
        if (mode->size() == QSize(1920, 1080)) {
            foundNormalMode = true;
        }
        if (mode->size() == smallModeSize) {
            foundSmallMode = true;
        }
    }

    QVERIFY(foundNormalMode);
    QCOMPARE(foundSmallMode, expectSmallMode);

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

// because QFETCH as a macro doesn't like commas in the type name
using Mode = std::pair<QSize, uint32_t>;

void DrmTest::testModeGeneration_data()
{
    QTest::addColumn<Mode>("nativeMode");
    QTest::addColumn<QList<Mode>>("expectedModes");

    QTest::newRow("2160p") << std::make_pair(QSize(3840, 2160), 60u) << QList<Mode>{
        std::make_pair(QSize(1600, 1200), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(2560, 1600), 60),
        std::make_pair(QSize(1920, 1200), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(3840, 2160), 60),
        std::make_pair(QSize(3200, 1800), 60),
        std::make_pair(QSize(2880, 1620), 60),
        std::make_pair(QSize(2560, 1440), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };

    QTest::newRow("2160p") << std::make_pair(QSize(3840, 2160), 120u) << QList<Mode>{
        std::make_pair(QSize(1600, 1200), 120),
        std::make_pair(QSize(1280, 1024), 120),
        std::make_pair(QSize(1024, 768), 120),
        std::make_pair(QSize(2560, 1600), 120),
        std::make_pair(QSize(1920, 1200), 120),
        std::make_pair(QSize(1280, 800), 120),
        std::make_pair(QSize(3840, 2160), 120),
        std::make_pair(QSize(3200, 1800), 120),
        std::make_pair(QSize(2880, 1620), 120),
        std::make_pair(QSize(2560, 1440), 120),
        std::make_pair(QSize(1920, 1080), 120),
        std::make_pair(QSize(1600, 900), 120),
        std::make_pair(QSize(1368, 768), 120),
        std::make_pair(QSize(1280, 720), 120),
        std::make_pair(QSize(1600, 1200), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(2560, 1600), 60),
        std::make_pair(QSize(1920, 1200), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(3840, 2160), 60),
        std::make_pair(QSize(3200, 1800), 60),
        std::make_pair(QSize(2880, 1620), 60),
        std::make_pair(QSize(2560, 1440), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };

    QTest::newRow("1440p") << std::make_pair(QSize(2560, 1440), 60u) << QList<Mode>{
        std::make_pair(QSize(1600, 1200), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(1920, 1200), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(2560, 1440), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };
    QTest::newRow("1080p") << std::make_pair(QSize(1920, 1080), 60u) << QList<Mode>{
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };

    QTest::newRow("2160p 21:9") << std::make_pair(QSize(5120, 2160), 60u) << QList<Mode>{
        std::make_pair(QSize(5120, 2160), 60),
        std::make_pair(QSize(1600, 1200), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(2560, 1600), 60),
        std::make_pair(QSize(1920, 1200), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(3840, 2160), 60),
        std::make_pair(QSize(3200, 1800), 60),
        std::make_pair(QSize(2880, 1620), 60),
        std::make_pair(QSize(2560, 1440), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };
    QTest::newRow("1440p 21:9") << std::make_pair(QSize(3440, 1440), 60u) << QList<Mode>{
        std::make_pair(QSize(3440, 1440), 60),
        std::make_pair(QSize(1600, 1200), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(1920, 1200), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(2560, 1440), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };
    QTest::newRow("1080p 21:9") << std::make_pair(QSize(2560, 1080), 60u) << QList<Mode>{
        std::make_pair(QSize(2560, 1080), 60),
        std::make_pair(QSize(1280, 1024), 60),
        std::make_pair(QSize(1024, 768), 60),
        std::make_pair(QSize(1280, 800), 60),
        std::make_pair(QSize(1920, 1080), 60),
        std::make_pair(QSize(1600, 900), 60),
        std::make_pair(QSize(1368, 768), 60),
        std::make_pair(QSize(1280, 720), 60),
    };
}

void DrmTest::testModeGeneration()
{
    const auto mockGpu = findPrimaryDevice(5);

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->type = DRM_MODE_CONNECTOR_eDP;
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QFETCH(Mode, nativeMode);
    QFETCH(QList<Mode>, expectedModes);

    const auto &[nativeSize, nativeRefreshHz] = nativeMode;

    conn->modes.clear();
    conn->addMode(nativeSize.width(), nativeSize.height(), nativeRefreshHz);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    // no mode generation without the scaling property
    QCOMPARE(gpu->drmOutputs().front()->modes().size(), 1);

    mockGpu->connectors.removeAll(conn);
    QVERIFY(gpu->updateOutputs());

    conn->props.emplace_back(conn.get(), QStringLiteral("scaling mode"), 0, DRM_MODE_PROP_ENUM, QList<QByteArray>{"None", "Full", "Center", "Full aspect"});
    mockGpu->connectors.push_back(conn);
    QVERIFY(gpu->updateOutputs());

    DrmOutput *const output = gpu->drmOutputs().front();
    QCOMPARE(output->modes().size(), expectedModes.size());
    for (const auto &mode : output->modes()) {
        const auto it = std::ranges::find_if(expectedModes, [mode](const auto &expectedMode) {
            return mode->size() == expectedMode.first
                && std::round(mode->refreshRate() / 1000.0) == expectedMode.second;
        });
        QVERIFY(it != expectedModes.end());
        QVERIFY(mode->size().width() <= nativeSize.width());
        QVERIFY(mode->size().height() <= nativeSize.height());
        QCOMPARE_LE(mode->refreshRate(), nativeRefreshHz * 1000);
    }

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testConnectorLifetime()
{
    // don't crash if output lifetime is extended beyond the connector
    const auto mockGpu = findPrimaryDevice(5);

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);

    DrmOutput *const output = gpu->drmOutputs().front();

    output->ref();
    mockGpu->connectors.clear();
    QVERIFY(gpu->updateOutputs());
    output->unref();

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testModeset_data()
{
    QTest::addColumn<int>("AMS");
    // TODO to uncomment this, implement page flip callbacks
    // QTest::newRow("disabled") << 0;
    QTest::newRow("enabled") << 1;
}

void DrmTest::testModeset()
{
    // to reenable, make this part of an integration test, so that kwinApp() isn't nullptr
    QSKIP("this test needs output pipelines to be enabled by default, which is no longer the case");
    // test if doing a modeset would succeed
    QFETCH(int, AMS);
    const auto mockGpu = findPrimaryDevice(5);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = AMS;

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    const auto output = gpu->drmOutputs().front();
    const auto layer = renderBackend->compatibleOutputLayers(output).front();
    output->renderLoop()->prepareNewFrame();
    const auto frame = std::make_shared<OutputFrame>(output->renderLoop(), std::chrono::nanoseconds(1'000'000'000'000 / output->refreshRate()));
    layer->beginFrame(frame.get());
    layer->endFrame(Region::infinite(), Region::infinite(), frame.get());
    QVERIFY(output->present({layer}, frame));

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testVrrChange()
{
    const auto mockGpu = findPrimaryDevice(5);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = 1;

    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->setVrrCapable(false);
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    const auto output = gpu->drmOutputs().front();
    QVERIFY(!(output->capabilities() & BackendOutput::Capability::Vrr));

    QSignalSpy capsChanged(output, &BackendOutput::capabilitiesChanged);

    conn->setVrrCapable(true);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().front(), output);
    QCOMPARE(capsChanged.count(), 1);
    QVERIFY(output->capabilities() & BackendOutput::Capability::Vrr);
}

void DrmTest::testLeaseDisconnectReconnect()
{
    const auto mockGpu = findPrimaryDevice(1);
    const auto nonDesktop = std::make_shared<MockConnector>(mockGpu.get(), true);
    mockGpu->connectors.push_back(nonDesktop);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    const auto outputs = gpu->drmOutputs();
    QCOMPARE(outputs.size(), 1);
    DrmOutput *nonDesktopOutput = outputs.front();
    QVERIFY(nonDesktopOutput->isNonDesktop());

    KWin::Display display;
    const QString socketName = QStringLiteral("kwin-test-mockdrm-lease-%1").arg(QCoreApplication::applicationPid());
    QVERIFY(display.addSocketName(socketName));
    QVERIFY(display.start());
    auto leaseManager = std::make_unique<DrmLeaseManagerV1>(backend.get(), &display);
    Q_EMIT backend->gpuAdded(gpu.get());
    auto *leaseDevice = leaseManager->leaseDeviceForGpu(gpu.get());
    QVERIFY(leaseDevice);

    int sv[2];
    QVERIFY(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv) == 0);
    ClientConnection *client = display.createClient(sv[0]);
    QVERIFY(client);
    close(sv[1]);

    QVERIFY(leaseDevice->add(client->client(), 2, 1));
    auto *connector = leaseDevice->connectorForOutput(nonDesktopOutput);
    QVERIFY(connector);
    const int advertisedBeforeLease = connector->resourceMap().size();
    QVERIFY(advertisedBeforeLease >= 1);

    auto drmLease = std::make_unique<DrmLease>(gpu.get(), FileDescriptor{dup(gpu->fd())}, 4242, QList<DrmOutput *>{nonDesktopOutput});
    wl_resource *leaseResource = wl_resource_create(client->client(), &wp_drm_lease_v1_interface, 1, 3);
    QVERIFY(leaseResource);
    auto *lease = new DrmLeaseV1Interface(leaseDevice, QList<DrmLeaseConnectorV1Interface *>{connector}, leaseResource);
    leaseDevice->addLease(lease);

    // Simulate an active lease: the connector must become withdrawn.
    lease->grant(std::move(drmLease));
    QVERIFY(connector->withdrawn());

    // Hot-unplug while leased: revoke must not immediately re-advertise.
    nonDesktop->connection = DRM_MODE_DISCONNECTED;
    QVERIFY(nonDesktopOutput->connector()->updateProperties());
    const int advertisedBeforeRevoke = connector->resourceMap().size();
    lease->revoke();
    QCOMPARE(connector->resourceMap().size(), advertisedBeforeRevoke);
    QVERIFY(connector->withdrawn());

    // After reconnect, outputsQueried should re-offer available connectors.
    nonDesktop->connection = DRM_MODE_CONNECTED;
    QVERIFY(nonDesktopOutput->connector()->updateProperties());
    Q_EMIT backend->outputsQueried();
    QCOMPARE(connector->resourceMap().size(), advertisedBeforeRevoke + 1);
    QVERIFY(!connector->withdrawn());

    // Explicitly destroy the lease resource so the lease object is removed
    // before backend teardown. This avoids a second revoke during cleanup.
    wl_resource_destroy(leaseResource);
    leaseManager.reset();

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLeaseAvailableWhenClientExitsBeforeQueuedReoffer()
{
    const auto mockGpu = findPrimaryDevice(1);
    const auto nonDesktop = std::make_shared<MockConnector>(mockGpu.get(), true);
    mockGpu->connectors.push_back(nonDesktop);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    const auto renderBackend = backend->createOpenGLBackend(gpu->renderDevice());

    QVERIFY(gpu->updateOutputs());
    const auto outputs = gpu->drmOutputs();
    QCOMPARE(outputs.size(), 1);
    DrmOutput *nonDesktopOutput = outputs.front();
    QVERIFY(nonDesktopOutput->isNonDesktop());

    KWin::Display display;
    const QString socketName = QStringLiteral("kwin-test-mockdrm-lease-client-exit-%1").arg(QCoreApplication::applicationPid());
    QVERIFY(display.addSocketName(socketName));
    QVERIFY(display.start());
    auto leaseManager = std::make_unique<DrmLeaseManagerV1>(backend.get(), &display);
    Q_EMIT backend->gpuAdded(gpu.get());
    auto *leaseDevice = leaseManager->leaseDeviceForGpu(gpu.get());
    QVERIFY(leaseDevice);

    int sv[2];
    QVERIFY(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv) == 0);
    ClientConnection *client = display.createClient(sv[0]);
    QVERIFY(client);
    close(sv[1]);

    auto *deviceResource = leaseDevice->add(client->client(), 2, 1);
    QVERIFY(deviceResource);

    auto *connector = leaseDevice->connectorForOutput(nonDesktopOutput);
    QVERIFY(connector);
    QVERIFY(!connector->resourceMap().empty());

    wl_resource *leaseResource = wl_resource_create(client->client(), &wp_drm_lease_v1_interface, 1, 3);
    QVERIFY(leaseResource);
    auto *lease = new DrmLeaseV1Interface(leaseDevice, QList<DrmLeaseConnectorV1Interface *>{connector}, leaseResource);
    leaseDevice->addLease(lease);
    auto drmLease = std::make_unique<DrmLease>(gpu.get(), FileDescriptor{dup(gpu->fd())}, 4242, QList<DrmOutput *>{nonDesktopOutput});

    lease->grant(std::move(drmLease));
    QVERIFY(connector->withdrawn());

    // Disconnect the client before processing events.
    // Lease resource destruction triggers DrmLeaseV1Interface teardown,
    // which revokes the lease. Connectors stay withdrawn until re-offered.
    client->destroy();
    QCoreApplication::processEvents();
    QVERIFY(connector->resourceMap().empty());

    // Trigger outputsQueried -> handleOutputsQueried() which calls
    // offerAvailableConnectors() to re-offer withdrawn connected connectors.
    Q_EMIT backend->outputsQueried();
    QVERIFY(!connector->withdrawn());

    // A newly connecting client should receive the connector again.
    int sv2[2];
    QVERIFY(socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, sv2) == 0);
    ClientConnection *client2 = display.createClient(sv2[0]);
    QVERIFY(client2);
    close(sv2[1]);
    auto *deviceResource2 = leaseDevice->add(client2->client(), 2, 5);
    QVERIFY(deviceResource2);
    QVERIFY(!connector->resourceMap().empty());
    QVERIFY(!connector->withdrawn());

    leaseManager.reset();
    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testOtherScreen()
{
    // the modes of a screen go with it, and the next one doesn't get them
    const auto mockGpu = findPrimaryDevice(5);
    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);

    conn->connection = DRM_MODE_DISCONNECTED;
    conn->modes.clear();
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    // the kernel may know that there is one before it knows what it can show
    conn->connection = DRM_MODE_CONNECTED;
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    conn->addMode(1280, 1024, 60);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    QCOMPARE(gpu->drmOutputs().front()->modes().size(), 1);
    QCOMPARE(gpu->drmOutputs().front()->modes().front()->size(), QSize(1280, 1024));

    // nobody has to say that the old one is gone, but the next one says who it is
    conn->setEdid(makeEdid(1));
    QVERIFY(gpu->updateOutputs());
    conn->modes.clear();
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    conn->setEdid(makeEdid(2));
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    // what is offered without a screen isn't for the next one
    conn->addMode(1920, 1080, 60);
    conn->connection = DRM_MODE_DISCONNECTED;
    QVERIFY(gpu->updateOutputs());
    conn->modes.clear();
    conn->connection = DRM_MODE_CONNECTED;
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testImpossibleModes()
{
    // nobody can divide by the refresh rate of these
    const auto mockGpu = findPrimaryDevice(5);
    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->addMode(1920, 1200, 60);
    conn->modes[0].clock = 0;
    conn->modes[1].vtotal = 0;
    // 4294967296 mHz, which doesn't fit into 32 bits
    conn->modes.push_back({.clock = 1 << 26, .hdisplay = 100, .htotal = 125, .vdisplay = 100, .vtotal = 125, .type = DRM_MODE_TYPE_PREFERRED});
    mockGpu->connectors.push_back(conn);

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    QVERIFY(gpu->updateOutputs());
    QVERIFY(gpu->drmOutputs().empty());

    conn->addMode(1280, 1024, 60);
    QVERIFY(gpu->updateOutputs());
    QCOMPARE(gpu->drmOutputs().size(), 1);
    QCOMPARE(gpu->drmOutputs().front()->modes().size(), 1);
    QVERIFY(gpu->drmOutputs().front()->modes().front()->refreshRate() > 0);

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testRefusals_data()
{
    QTest::addColumn<int>("refused");
    QTest::newRow("another screen") << 0;
    QTest::newRow("the CRTC for a lease") << 1;
    QTest::newRow("a lease") << 2;
    QTest::newRow("a picture after a test that worked") << 3;
}

void DrmTest::testRefusals()
{
    // whatever the driver refuses, the built-in panel keeps what it needs for its picture
    QFETCH(int, refused);
    const auto mockGpu = findPrimaryDevice(2);
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get(), true));

    const auto session = Session::create(Session::Type::Noop);
    const auto backend = std::make_unique<DrmBackend>(session.get());
    const auto renderBackend = std::make_unique<BlankBackend>(backend.get());
    auto gpu = std::make_unique<DrmGpu>(backend.get(), mockGpu->fd, DrmDevice::open(mockGpu->devNode));
    QVERIFY(gpu->atomicModeSetting());
    QVERIFY(gpu->updateOutputs());
    const auto outputs = gpu->drmOutputs();
    QCOMPARE(outputs.size(), 2);
    for (DrmOutput *output : outputs) {
        output->renderLoop()->inhibit(); // there is no compositor
    }
    gpu->createLayers();
    DrmPipeline *const panel = outputs[0]->pipeline();
    DrmPipeline *const headset = outputs[1]->pipeline();

    panel->setEnable(true);
    const auto works = gpu->testPendingConfiguration();
    QVERIFY2(works, works ? "" : qPrintable(works.error().message));
    panel->applyPendingChanges();
    headset->applyPendingChanges();
    DrmCrtc *const crtc = panel->crtc();
    QVERIFY(crtc);
    QVERIFY(!headset->crtc());
    const auto layers = panel->layers();
    QCOMPARE(layers.size(), 1);
    const auto layer = static_cast<BlankLayer *>(layers.front());
    const auto isUnchanged = [&]() {
        return panel->enabled() && panel->crtc() == crtc && panel->layers() == layers && layer->shownOn() == outputs[0] && !headset->enabled() && !headset->crtc();
    };

    mockGpu->refusesLeases = refused == 2;
    mockGpu->refuses = [refused](uint32_t flags, const auto &) {
        return refused < 2 || (refused == 3 && !(flags & DRM_MODE_ATOMIC_TEST_ONLY));
    };
    switch (refused) {
    case 0:
        headset->setEnable(true);
        QVERIFY(!gpu->testPendingConfiguration());
        gpu->revertPendingConfiguration();
        break;
    case 1:
    case 2:
        QVERIFY(!gpu->leaseOutputs({outputs[1]}));
        break;
    case 3:
        layer->resetRepaints();
        QVERIFY(!layer->needsRepaint());
        QVERIFY(panel->present({layer}, nullptr));
        // the commit thread hears of it, and the picture has to be painted again
        QTRY_VERIFY_WITH_TIMEOUT(layer->needsRepaint(), 5000);
    }
    QVERIFY(isUnchanged());

    gpu.reset();
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLeaseMovesOthers()
{
    // the panel has the only CRTC that the headset can use, and has to move to another one for a lease
    const auto mockGpu = findPrimaryDevice(2);
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get(), true));
    mockGpu->connectors[1]->encoder->possible_crtcs = 1;
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        DrmPipeline *const panel = screens.outputs[0]->pipeline();
        DrmPipeline *const headset = screens.outputs[1]->pipeline();
        DrmCrtc *const crtc = panel->crtc();
        QCOMPARE(crtc->pipeIndex(), 0);

        const auto showsPicture = [&]() {
            panel->maybeModeset(screens.frame(PresentationMode::VSync));
            return QTest::qWaitFor([&]() {
                return !screens.gpu->needsModeset();
            }, 1000) && mockGpu->connectors[0]->getProp(QStringLiteral("CRTC_ID")) == panel->crtc()->id();
        };

        // as long as it's there, nobody else can have the CRTC, so the first request only makes it go
        auto lease = screens.gpu->leaseOutputs({screens.outputs[1]});
        if (!lease) {
            QVERIFY(!headset->enabled() && !headset->crtc());
            QVERIFY(screens.layer(0)->needsRepaint());
            // some programs ask again right away, but the panel is still there
            QCOMPARE_NE(panel->crtc(), crtc);
            QVERIFY(!screens.gpu->leaseOutputs({screens.outputs[1]}));
            QVERIFY(mockGpu->leases.isEmpty());
            QVERIFY(showsPicture());
            lease = screens.gpu->leaseOutputs({screens.outputs[1]});
        }
        QVERIFY(lease);
        QCOMPARE(headset->crtc(), crtc);
        QCOMPARE_NE(mockGpu->connectors[0]->getProp(QStringLiteral("CRTC_ID")), crtc->id());
        DrmCrtc *const other = panel->crtc();
        QVERIFY(other && other != crtc);
        screens.gpu->startOver();
        QVERIFY(showsPicture());

        // what is in the lease isn't for the desktop, also not in tests
        const auto leased = mockGpu->leases.constLast().objects;
        mockGpu->refuses = [&leased](uint32_t, const QList<Prop> &props) {
            return std::ranges::any_of(props, [&leased](const Prop &prop) {
                return leased.contains(prop.obj);
            });
        };
        const auto works = screens.gpu->testPendingConfiguration();
        QVERIFY2(works, works ? "" : qPrintable(works.error().message));

        // when the next change doesn't work, the panel doesn't get back what is in the lease now
        mockGpu->refuses = [](uint32_t, const auto &) {
            return true;
        };
        QVERIFY(!screens.gpu->testPendingConfiguration());
        screens.gpu->revertPendingConfiguration();
        QCOMPARE(panel->crtc(), other);
        QCOMPARE(headset->crtc(), crtc);
        QCOMPARE(screens.layer(0)->plane(), other->primaryPlane());
        QCOMPARE(screens.layer(0)->shownOn(), screens.outputs[0]);
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLostPageflip_data()
{
    QTest::addColumn<int>("AMS");
    QTest::newRow("atomic") << 1;
    QTest::newRow("legacy") << 0;
}

void DrmTest::testLostPageflip()
{
    // the mock never says that a picture is on the screen, like some broken drivers
    QFETCH(int, AMS);
    const auto mockGpu = findPrimaryDevice(1);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = AMS;
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        DrmPipeline *const panel = screens.outputs[0]->pipeline();
        BlankLayer *const layer = screens.layer(0);
        const auto &waiting = RenderLoopPrivate::get(screens.outputs[0]->renderLoop())->loop.pending;
        QCOMPARE(waiting, 0);

        layer->resetRepaints();
        const std::weak_ptr<DrmFramebuffer> lost = layer->currentBuffer();
        QVERIFY(panel->present({layer}, screens.frame(PresentationMode::VSync)));
        QVERIFY(layer->preparePresentationTest()); // the next one
        QCOMPARE(waiting, 1);
        // nothing happens as long as the page flip may still come
        QVERIFY(!QTest::qWaitFor([&]() {
            return layer->needsRepaint() || screens.gpu->needsModeset() || waiting != 1;
        }, 10000));
        QVERIFY(!screens.gpu->isIdle());
        // then the picture is painted again, and shown with a modeset
        QTRY_VERIFY_WITH_TIMEOUT(layer->needsRepaint(), 10000);
        QVERIFY(screens.gpu->needsModeset());
        QVERIFY(screens.gpu->isIdle());
        QCOMPARE(waiting, 0);
        QVERIFY(!lost.expired()); // it may be on the screen

        std::atomic<int> modesets = 0;
        mockGpu->refuses = [&modesets](uint32_t flags, const auto &) {
            modesets += (flags & (DRM_MODE_ATOMIC_ALLOW_MODESET | DRM_MODE_ATOMIC_TEST_ONLY)) == DRM_MODE_ATOMIC_ALLOW_MODESET;
            return false;
        };
        panel->maybeModeset(screens.frame(PresentationMode::VSync));
        QTRY_VERIFY(!screens.gpu->needsModeset());
        QCOMPARE(modesets, 1);
        QCOMPARE(waiting, 0);
        // nobody needs the old one anymore, also if it says now that it's there
        QVERIFY(lost.expired());
        mockGpu->reportsFlips = true;
        QCOMPARE(mockGpu->flips.size(), 1);
        screens.gpu->dispatchEvents();
        QVERIFY(mockGpu->flips.isEmpty() && screens.gpu->isIdle() && waiting == 0);
        // and everything goes on
        QVERIFY(panel->present({layer}, screens.frame(PresentationMode::VSync)));
        QVERIFY(!screens.gpu->isIdle());
        screens.gpu.reset(); // while the thread uses what is above
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testModesetRefusedAfterTest()
{
    // the driver says in a test that a mode works, and refuses it when it matters
    const auto mockGpu = findPrimaryDevice(1);
    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->addMode(1280, 1024, 60);
    mockGpu->connectors.push_back(conn);
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        auto &gpus = const_cast<std::vector<std::unique_ptr<DrmGpu>> &>(screens.backend->gpus());
        gpus.push_back(std::move(screens.gpu));
        const auto cleanup = qScopeGuard([&gpus]() {
            gpus.clear();
        });
        DrmGpu *const gpu = gpus.front().get();
        DrmOutput *const output = screens.outputs[0];
        const auto &crtc = mockGpu->crtcs[0];
        const QSignalSpy worked(screens.backend.get(), &DrmBackend::configurationWorked);
        const QSignalSpy refused(screens.backend.get(), &DrmBackend::configurationRefused);

        std::atomic<bool> isRefusing = false;
        mockGpu->refuses = [&, modeId = crtc->getPropId(QStringLiteral("MODE_ID")), old = crtc->getProp(QStringLiteral("MODE_ID"))](uint32_t flags, const QList<Prop> &props) {
            const auto mode = std::ranges::find(props, modeId, &Prop::prop);
            if (mode == props.end() || !mode->value) {
                return false;
            }
            const bool isModeset = flags & DRM_MODE_ATOMIC_ALLOW_MODESET;
            return isModeset ? isRefusing && !(flags & DRM_MODE_ATOMIC_TEST_ONLY) && mode->value != old : mode->value != crtc->getProp(QStringLiteral("MODE_ID"));
        };
        const auto choose = [&](int mode, BackendOutput::DpmsMode dpms = BackendOutput::DpmsMode::On) {
            OutputConfiguration config;
            const auto changes = config.changeSet(output);
            changes->enabled = true;
            changes->currentMode = changes->desiredMode = output->modes()[mode]->modeline();
            changes->scale = 1 + mode;
            changes->dpmsMode = dpms;
            return static_cast<OutputBackend *>(screens.backend.get())->applyOutputChanges(config).has_value();
        };
        const auto paint = [&]() {
            output->pipeline()->maybeModeset(screens.frame(PresentationMode::VSync));
        };
        const auto shows = [&](int mode) {
            return output->currentMode() == output->modes()[mode] && output->pipeline()->mode() == output->currentMode() && output->scale() == 1 + mode && crtc->getProp(QStringLiteral("ACTIVE"));
        };

        QVERIFY(choose(0));
        QVERIFY(!screens.backend->isOnTrial()); // it's already there
        QVERIFY(shows(0));

        isRefusing = true;
        QVERIFY(choose(1));
        QVERIFY(screens.backend->isOnTrial() && gpu->needsModeset());
        paint();
        QTRY_COMPARE(refused.count(), 1);
        QVERIFY(shows(0));
        QVERIFY(!screens.backend->isOnTrial() && !gpu->needsModeset());

        // while the screen is off, nobody can know, and what worked before that isn't forgotten
        QVERIFY(choose(1, BackendOutput::DpmsMode::Off));
        QTRY_VERIFY(!gpu->needsModeset());
        QVERIFY(screens.backend->isOnTrial());
        QCOMPARE(crtc->getProp(QStringLiteral("ACTIVE")), 0u);
        QVERIFY(choose(1));
        paint();
        QTRY_COMPARE(refused.count(), 2);
        QCOMPARE(worked.count(), 0);
        QVERIFY(screens.backend->isOnTrial() && gpu->needsModeset());
        paint();
        QTRY_COMPARE(worked.count(), 1);
        QVERIFY(shows(0));

        isRefusing = false;
        QVERIFY(choose(1));
        QCOMPARE(worked.count(), 1);
        paint();
        QTRY_COMPARE(worked.count(), 2);
        QVERIFY(shows(1));
        QVERIFY(!screens.backend->isOnTrial());
        QCOMPARE(refused.count(), 2);
    }
    verifyCleanup(mockGpu.get());
}

static void addFormats(MockPlane *plane, const QString &property, uint64_t modifier)
{
    const struct
    {
        drm_format_modifier_blob head{
            .version = FORMAT_BLOB_CURRENT,
            .count_formats = 1,
            .formats_offset = sizeof(drm_format_modifier_blob),
            .count_modifiers = 1,
            .modifiers_offset = sizeof(drm_format_modifier_blob) + 2 * sizeof(uint32_t),
        };
        uint32_t formats[2]{DRM_FORMAT_XRGB8888, 0};
        drm_format_modifier modifier;
    } blob{.modifier = {.formats = 1, .modifier = modifier}};
    plane->gpu->propertyBlobs.push_back(std::make_unique<MockPropertyBlob>(plane->gpu, &blob, sizeof(blob)));
    plane->props << MockProperty(plane, property, plane->gpu->propertyBlobs.back()->id, DRM_MODE_PROP_BLOB | DRM_MODE_PROP_IMMUTABLE);
}

void DrmTest::testTearingFormats()
{
    // what is drawn has the format that was tested, also if the driver doesn't want to tear in the end
    const auto mockGpu = findPrimaryDevice(1);
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    mockGpu->deviceCaps[0x15 /* DRM_CAP_ATOMIC_ASYNC_PAGE_FLIP */] = 1;
    addFormats(mockGpu->planes[0].get(), QStringLiteral("IN_FORMATS"), I915_FORMAT_MOD_Y_TILED);
    addFormats(mockGpu->planes[0].get(), QStringLiteral("IN_FORMATS_ASYNC"), I915_FORMAT_MOD_X_TILED);
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        DrmOutput *const output = screens.outputs[0];
        BlankLayer *const layer = screens.layer(0);
        const FormatModifierMap normal{{DRM_FORMAT_XRGB8888, {I915_FORMAT_MOD_Y_TILED}}};
        const FormatModifierMap tearing{{DRM_FORMAT_XRGB8888, {I915_FORMAT_MOD_X_TILED}}};
        QCOMPARE(layer->supportedDrmFormats(), normal);
        QCOMPARE(layer->supportedAsyncDrmFormats(), tearing);

        const auto show = [&](PresentationMode mode) {
            return layer->preparePresentationTest() && output->testPresentation(screens.frame(mode));
        };
        QVERIFY(show(PresentationMode::VSync));
        QCOMPARE(layer->testedFormats(), normal);
        // the buffer on the screen can't be used for tearing, so the driver says no
        QVERIFY(show(PresentationMode::Async));
        QCOMPARE(output->pipeline()->presentationMode(), PresentationMode::VSync);
        QCOMPARE(layer->testedFormats(), normal);
        // the next one can
        QVERIFY(show(PresentationMode::Async));
        QCOMPARE(output->pipeline()->presentationMode(), PresentationMode::VSync);
        QCOMPARE(layer->testedFormats(), tearing);
        // modesets don't tear
        screens.gpu->startOver();
        QVERIFY(show(PresentationMode::Async));
        QCOMPARE(layer->testedFormats(), normal);
        output->pipeline()->maybeModeset(screens.frame(PresentationMode::VSync));
        QTRY_VERIFY(!screens.gpu->needsModeset());
        QVERIFY(show(PresentationMode::VSync));
        QCOMPARE(layer->testedFormats(), tearing);
        QVERIFY(show(PresentationMode::VSync));
        QCOMPARE(layer->testedFormats(), normal);
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testRefusedPictures()
{
    // the driver refuses pictures whose test has worked, until it may do a modeset. The pointer always works
    const auto mockGpu = findPrimaryDevice(1);
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    mockGpu->planes.push_back(std::make_shared<MockPlane>(mockGpu.get(), PlaneType::Cursor, 0));
    mockGpu->reportsFlips = true;
    std::atomic<bool> isMoody = false;
    std::atomic<int> modesets = 0;
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        mockGpu->refuses = [&, primary = mockGpu->planes[0]->id](uint32_t flags, const QList<Prop> &props) {
            if (flags & DRM_MODE_ATOMIC_TEST_ONLY) {
                return false;
            }
            if (flags & DRM_MODE_ATOMIC_ALLOW_MODESET) {
                ++modesets;
                return false;
            }
            return isMoody && std::ranges::contains(props, primary, &Prop::obj);
        };
        DrmPipeline *const panel = screens.outputs[0]->pipeline();
        BlankLayer *const layer = screens.layer(0);
        QCOMPARE(panel->layers().size(), 2);
        DrmPipelineLayer *const pointer = panel->layers()[1];
        pointer->setTargetRect(Rect(0, 0, 64, 64));
        pointer->setSourceRect(RectF(0, 0, 64, 64));
        pointer->setEnabled(true);
        QVERIFY(pointer->preparePresentationTest());
        const auto isShown = [&]() {
            return QTest::qWaitFor([&]() {
                screens.gpu->dispatchEvents();
                return screens.gpu->isIdle();
            });
        };
        const auto &waiting = RenderLoopPrivate::get(screens.outputs[0]->renderLoop())->loop.pending;
        const auto isRefused = [&]() {
            layer->resetRepaints();
            const auto sent = panel->present({layer}, screens.frame(PresentationMode::VSync));
            return sent && QTest::qWaitFor([&]() {
                return waiting == 0;
            });
        };

        isMoody = true;
        int asked = 0;
        for (int i = 0; i < 6; ++i) {
            QVERIFY(panel->presentAsync(pointer, std::nullopt));
            QVERIFY(isShown());
            QVERIFY(isRefused());
            // everything is painted again, and shown with a modeset
            QCOMPARE(layer->needsRepaint(), screens.gpu->needsModeset());
            if (screens.gpu->needsModeset()) {
                ++asked;
                panel->maybeModeset(screens.frame(PresentationMode::VSync));
                QTRY_VERIFY(!screens.gpu->needsModeset());
            }
            QCOMPARE(modesets, asked);
        }
        // but not forever
        QCOMPARE(asked, 3);

        isMoody = false;
        QVERIFY(panel->present({layer}, screens.frame(PresentationMode::VSync)));
        QVERIFY(isShown());
        isMoody = true;
        QVERIFY(isRefused());
        QVERIFY(screens.gpu->needsModeset());
        screens.gpu.reset(); // while the thread uses what is above
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testRefusedBeforeModeset()
{
    // a screen that gets switched off has a picture on its way, and the modeset for that waits for it
    const auto mockGpu = findPrimaryDevice(2);
    for (int i = 0; i < 2; ++i) {
        mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    }
    mockGpu->connectors[0]->modes[0].clock /= 30; // two pictures in a second
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        DrmPipeline *const first = screens.outputs[0]->pipeline();
        DrmPipeline *const second = screens.outputs[1]->pipeline();
        const auto setUp = [&]() {
            const bool works = screens.gpu->testPendingConfiguration().has_value();
            first->applyPendingChanges();
            second->applyPendingChanges();
            return works && screens.gpu->needsModeset();
        };
        second->setEnable(true);
        QVERIFY(setUp());
        first->maybeModeset(screens.frame(PresentationMode::VSync));
        second->maybeModeset(screens.frame(PresentationMode::VSync, 1));
        QTRY_VERIFY(!screens.gpu->needsModeset());

        mockGpu->refuses = [](uint32_t flags, const auto &) {
            return !(flags & (DRM_MODE_ATOMIC_TEST_ONLY | DRM_MODE_ATOMIC_ALLOW_MODESET));
        };
        QVERIFY(first->present({screens.layer(0)}, screens.frame(PresentationMode::VSync)));
        first->setEnable(false);
        first->setActive(false);
        QVERIFY(setUp());
        second->maybeModeset(screens.frame(PresentationMode::VSync, 1));
        QVERIFY(!screens.gpu->isIdle());
        QTRY_VERIFY(!screens.gpu->needsModeset());
        QVERIFY(!mockGpu->connectors[0]->getProp(QStringLiteral("CRTC_ID")));
        QVERIFY(mockGpu->connectors[1]->getProp(QStringLiteral("CRTC_ID")));
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testSlowMode()
{
    // nobody waits for a picture that is only due in minutes
    const auto mockGpu = findPrimaryDevice(1);
    mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    mockGpu->connectors[0]->modes = {{.clock = 1, .hdisplay = 100, .htotal = 625, .vdisplay = 799, .vtotal = 800}};
    std::atomic<int> sent = 0;
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        QCOMPARE(screens.outputs[0]->pipeline()->mode()->refreshRate(), 2u);
        mockGpu->refuses = [&sent](uint32_t flags, const auto &) {
            sent += !(flags & DRM_MODE_ATOMIC_TEST_ONLY);
            return false;
        };
        QTRY_COMPARE_LT(std::chrono::steady_clock::now().time_since_epoch() % 500s, 497s); // when the next one is due
        QVERIFY(screens.outputs[0]->pipeline()->present({screens.layer(0)}, screens.frame(PresentationMode::VSync)));
        QTest::qWait(100);
        QElapsedTimer timer;
        timer.start();
        screens.gpu.reset();
        QCOMPARE_LT(timer.elapsed(), 5000);
        QCOMPARE(sent, 0);
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLegacyRollback_data()
{
    QTest::addColumn<bool>("isLease");
    QTest::newRow("another card says no") << false;
    QTest::newRow("a lease") << true;
}

void DrmTest::testLegacyRollback()
{
    // without atomic modesetting, a test already changes what is on the screens
    QFETCH(bool, isLease);
    const auto mockGpu = findPrimaryDevice(2);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = 0;
    const auto panelConnector = std::make_shared<MockConnector>(mockGpu.get());
    const auto otherConnector = std::make_shared<MockConnector>(mockGpu.get(), isLease);
    mockGpu->connectors = {panelConnector, otherConnector};
    panelConnector->addMode(1280, 1024, 60);
    otherConnector->encoder->possible_crtcs = 1; // the one of the panel
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        QVERIFY(!screens.gpu->atomicModeSetting());
        DrmPipeline *const panel = screens.outputs[0]->pipeline();
        DrmPipeline *const other = screens.outputs[1]->pipeline();
        DrmCrtc *const crtc = panel->crtc();
        const auto mode = panel->mode();
        const auto shownBy = [](const auto &connector) {
            return connector->getProp(QStringLiteral("CRTC_ID"));
        };
        const auto isAsBefore = [&]() {
            return shownBy(panelConnector) == mockGpu->crtcs[0]->id && mockGpu->crtcs[0]->mode.hdisplay == 1920 && !shownBy(otherConnector)
                && !mockGpu->crtcs[1]->getProp(QStringLiteral("ACTIVE")) && panel->crtc() == crtc && panel->mode() == mode && !other->enabled() && !other->crtc();
        };
        QVERIFY(isAsBefore());

        if (isLease) {
            mockGpu->refusesLeases = true;
            QVERIFY(!screens.gpu->leaseOutputs({screens.outputs[1]}));
        } else {
            panel->setMode(std::static_pointer_cast<DrmConnectorMode>(screens.outputs[0]->modes()[1]));
            other->setEnable(true);
            QVERIFY(screens.gpu->testPendingConfiguration());
            QVERIFY(shownBy(panelConnector) == mockGpu->crtcs[1]->id && mockGpu->crtcs[1]->mode.hdisplay == 1280);
            QVERIFY(shownBy(otherConnector) == mockGpu->crtcs[0]->id);
            screens.gpu->revertPendingConfiguration();
        }
        QVERIFY(isAsBefore());
        QVERIFY(panel->present({screens.layer(0)}, screens.frame(PresentationMode::VSync)));
        QVERIFY(isAsBefore());

        if (isLease) {
            mockGpu->refusesLeases = false;
            QVERIFY(screens.gpu->leaseOutputs({screens.outputs[1]}));
            QVERIFY(shownBy(panelConnector) == mockGpu->crtcs[1]->id);
        }
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLegacySwitchOff()
{
    // a screen that the driver doesn't switch off would go on with its last picture
    const auto mockGpu = findPrimaryDevice(2);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = 0;
    for (int i = 0; i < 2; ++i) {
        mockGpu->connectors.push_back(std::make_shared<MockConnector>(mockGpu.get()));
    }
    mockGpu->connectors[0]->encoder->possible_crtcs = 1; // otherwise it moves to the other one, and that's fine too
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        DrmPipeline *const second = screens.outputs[1]->pipeline();
        const auto shownBy = [&]() {
            return mockGpu->connectors[1]->getProp(QStringLiteral("CRTC_ID"));
        };
        second->setEnable(true);
        QVERIFY(screens.gpu->testPendingConfiguration());
        screens.gpu->keepPendingConfiguration();
        DrmCrtc *const crtc = second->crtc();
        QVERIFY(crtc);
        QCOMPARE(shownBy(), crtc->id());

        mockGpu->refuses = [id = crtc->id(), active = mockGpu->findCrtc(crtc->id())->getPropId(QStringLiteral("ACTIVE"))](uint32_t, const QList<Prop> &props) {
            return std::ranges::any_of(props, [&](const Prop &prop) {
                return prop.obj == id && prop.prop == active && !prop.value;
            });
        };
        second->setEnable(false);
        QVERIFY(!screens.gpu->testPendingConfiguration());
        screens.gpu->revertPendingConfiguration();
        QVERIFY(second->enabled());
        QCOMPARE(second->crtc(), crtc);
        QCOMPARE(shownBy(), crtc->id());
        QVERIFY(second->present({screens.layer(1)}, screens.frame(PresentationMode::VSync, 1)));

        mockGpu->refuses = nullptr;
        second->setEnable(false);
        QVERIFY(screens.gpu->testPendingConfiguration());
        QCOMPARE(shownBy(), 0u);
    }
    verifyCleanup(mockGpu.get());
}

void DrmTest::testLegacyHdr()
{
    // a display that doesn't know of it would show HDR as a normal picture
    const auto mockGpu = findPrimaryDevice(1);
    mockGpu->deviceCaps[MOCKDRM_DEVICE_CAP_ATOMIC] = 0;
    const auto conn = std::make_shared<MockConnector>(mockGpu.get());
    conn->setEdid(makeEdid(1));
    const auto metadata = QStringLiteral("HDR_OUTPUT_METADATA"), colorspace = QStringLiteral("Colorspace");
    conn->props << MockProperty(conn.get(), metadata, 0, DRM_MODE_PROP_BLOB);
    conn->props << MockProperty(conn.get(), colorspace, 0, DRM_MODE_PROP_ENUM, {QByteArrayLiteral("Default"), QByteArrayLiteral("BT2020_RGB")});
    mockGpu->connectors.push_back(conn);
    {
        BlankScreens screens(mockGpu.get());
        QVERIFY(screens.works);
        QVERIFY(conn->getProp(QStringLiteral("CRTC_ID")));
        const auto works = [&]() {
            screens.outputs[0]->pipeline()->setHighDynamicRange(true);
            screens.outputs[0]->pipeline()->setWideColorGamut(true);
            return screens.gpu->testPendingConfiguration().has_value();
        };
        const auto refuse = [&](const QString &property) {
            mockGpu->refuses = [id = conn->getPropId(property)](uint32_t, const QList<Prop> &props) {
                return std::ranges::any_of(props, [id](const Prop &prop) {
                    return prop.prop == id && prop.value;
                });
            };
        };
        const auto isNormal = [&]() {
            screens.gpu->revertPendingConfiguration();
            return !conn->getProp(metadata) && !conn->getProp(colorspace);
        };
        mockGpu->refusedBlobs = sizeof(hdr_output_metadata);
        QVERIFY(!works());
        QVERIFY(isNormal());
        mockGpu->refusedBlobs = 0;
        refuse(metadata);
        QVERIFY(!works());
        QVERIFY(isNormal());
        refuse(colorspace);
        QVERIFY(!works());
        QVERIFY(isNormal());
        mockGpu->refuses = nullptr;
        QVERIFY(works());
        const auto isHdr = [&]() {
            return conn->getProp(metadata) && conn->getProp(colorspace) == 1;
        };
        QVERIFY(isHdr());
        QVERIFY(isNormal());

        // it would also show a normal picture as HDR, so the driver has to take it back
        DrmPipeline *const panel = screens.outputs[0]->pipeline();
        const auto keepsOn = [&](const QString &property) {
            mockGpu->refuses = [id = conn->getPropId(property)](uint32_t, const QList<Prop> &props) {
                return std::ranges::any_of(props, [id](const Prop &prop) {
                    return prop.prop == id && !prop.value;
                });
            };
        };
        const auto switchOff = [&]() {
            panel->setHighDynamicRange(false);
            panel->setWideColorGamut(false);
            return screens.gpu->testPendingConfiguration().has_value();
        };
        QVERIFY(works());
        screens.gpu->keepPendingConfiguration();
        for (const QString &property : {metadata, colorspace}) {
            keepsOn(property);
            QVERIFY(!switchOff());
            screens.gpu->revertPendingConfiguration();
            QVERIFY(isHdr());
        }
        mockGpu->refuses = nullptr;
        QVERIFY(switchOff());
        screens.gpu->keepPendingConfiguration();
        QVERIFY(!isHdr());

        // If it doesn't after a test, that isn't called a success. A picture in the wrong colors is still better than none.
        QVERIFY(works());
        keepsOn(metadata);
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(QStringLiteral("Going back to the old output configuration failed")));
        screens.gpu->revertPendingConfiguration();
        QVERIFY(conn->getProp(metadata));
        QVERIFY(panel->present({screens.layer(0)}, screens.frame(PresentationMode::VSync)));
        mockGpu->refuses = nullptr;
        QVERIFY(panel->present({screens.layer(0)}, screens.frame(PresentationMode::VSync)));
        QVERIFY(!conn->getProp(metadata) && !conn->getProp(colorspace));
    }
    verifyCleanup(mockGpu.get());
}

QTEST_GUILESS_MAIN(DrmTest)
#include "mockDrmTest.moc"
