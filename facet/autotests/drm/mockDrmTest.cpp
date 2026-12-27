/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2022 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include <QSignalSpy>
#include <QSize>
#include <QTest>

#include "mock_drm.h"

#include "core/gpumanager.h"
#include "core/graphicsbuffer.h"
#include "core/outputlayer.h"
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
#include <sys/socket.h>
#include <sys/utsname.h>

using namespace KWin;

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtWarningMsg)
Q_LOGGING_CATEGORY(KWIN_OPENGL, "kwin_scene_opengl", QtWarningMsg)
Q_LOGGING_CATEGORY(KWIN_VIRTUALKEYBOARD, "kwin_virtualkeyboard", QtWarningMsg)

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
        if (device->available_nodes & (1 << DRM_NODE_PRIMARY)) {
            int fd = open(device->nodes[DRM_NODE_PRIMARY], O_RDWR | O_CLOEXEC);
            if (fd != -1) {
                return std::make_unique<MockGpu>(fd, device->nodes[DRM_NODE_PRIMARY], crtcCount);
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

private:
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
};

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
    mockGpu->refuses = [refused](uint32_t flags) {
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

QTEST_GUILESS_MAIN(DrmTest)
#include "mockDrmTest.moc"
