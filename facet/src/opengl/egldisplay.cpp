/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "egldisplay.h"
#include "core/drm_formats.h"
#include "core/drmdevice.h"
#include "core/gpumanager.h"
#include "core/graphicsbuffer.h"
#include "facet/context.h"
#include "facet/import.h"
#include "opengl/eglutils_p.h"
#include "opengl/glutils.h"
#include "utils/common.h"
#include "utils/envvar.h"

#include <QOpenGLContext>
#include <drm_fourcc.h>

#ifndef EGL_DRM_RENDER_NODE_FILE_EXT
#define EGL_DRM_RENDER_NODE_FILE_EXT 0x3377
#endif
#ifndef EGL_DEVICE_TYPE_EXT
#define EGL_DEVICE_TYPE_EXT 0x3590
#define EGL_DEVICE_TYPE_OTHER_EXT 0x3591
#define EGL_DEVICE_TYPE_INTEGRATED_GPU_EXT 0x3592
#define EGL_DEVICE_TYPE_DISCRETE_GPU_EXT 0x3593
#define EGL_DEVICE_TYPE_CPU_EXT 0x3594
#endif

namespace KWin
{

static void epoxyFailureWorkaround()
{
    // do nothing
}

static epoxy_resolver_stub_t epoxyFailureHandler(const char *functionName)
{
    // Since epoxy calls glGetString(GL_VERSION) when resolving functions, and
    // glGetString fails after a GPU reset, failing to resolve functions is expected
    // and there's nothing we can or should do about it other than log it and move on.
    qCWarning(KWIN_OPENGL, "Failed to resolve OpenGL function %s", functionName);
    return epoxyFailureWorkaround;
}

std::unique_ptr<EglDisplay> EglDisplay::create(::EGLDisplay display, DrmDevice *drmDevice)
{
    if (!display) {
        return nullptr;
    }

    epoxy_set_resolver_failure_handler(epoxyFailureHandler);

    EGLint major, minor;
    if (eglInitialize(display, &major, &minor) == EGL_FALSE) {
        qCWarning(KWIN_OPENGL) << "eglInitialize failed";
        EGLint error = eglGetError();
        if (error != EGL_SUCCESS) {
            qCWarning(KWIN_OPENGL) << "Error during eglInitialize " << getEglErrorString(error);
        }
        return nullptr;
    }
    EGLint error = eglGetError();
    if (error != EGL_SUCCESS) {
        qCWarning(KWIN_OPENGL) << "Error during eglInitialize " << getEglErrorString(error);
        return nullptr;
    }
    qCDebug(KWIN_OPENGL) << "Egl Initialize succeeded";
    if (eglBindAPI(EGL_OPENGL_ES_API) == EGL_FALSE) {
        qCCritical(KWIN_OPENGL) << "bind OpenGL API failed";
        return nullptr;
    }
    qCDebug(KWIN_OPENGL) << "EGL version: " << major << "." << minor;

    const auto extensions = QByteArray(eglQueryString(display, EGL_EXTENSIONS)).split(' ');

    const QByteArray requiredExtensions[] = {
        QByteArrayLiteral("EGL_KHR_no_config_context"),
        QByteArrayLiteral("EGL_KHR_surfaceless_context"),
    };
    for (const QByteArray &extensionName : requiredExtensions) {
        if (!extensions.contains(extensionName)) {
            qCWarning(KWIN_OPENGL) << extensionName << "extension is unsupported";
            return nullptr;
        }
    }

    return std::make_unique<EglDisplay>(display, extensions, drmDevice);
}

static std::optional<dev_t> devIdForFileName(const QString &path)
{
    if (path.isEmpty()) {
        return std::nullopt;
    }
    auto device = DrmDevice::open(path);
    if (device) {
        return device->deviceId();
    } else {
        qCWarning(KWIN_OPENGL, "couldn't find dev node for drm device %s", qPrintable(path));
        return std::nullopt;
    }
}

static std::optional<EglDisplay::GpuType> checkDeviceType(::EGLDisplay display)
{
    EGLAttrib deviceValue = 0;
    if (!eglQueryDisplayAttribEXT(display, EGL_DEVICE_EXT, &deviceValue)) {
        return std::nullopt;
    }
    EGLDeviceEXT device = reinterpret_cast<EGLDeviceEXT>(deviceValue);
    EGLAttrib value = EGL_DEVICE_TYPE_OTHER_EXT;
    if (!eglQueryDeviceAttribEXT(device, EGL_DEVICE_TYPE_EXT, &value)) {
        return std::nullopt;
    }
    switch (value) {
    case EGL_DEVICE_TYPE_INTEGRATED_GPU_EXT:
        return EglDisplay::GpuType::Internal;
    case EGL_DEVICE_TYPE_DISCRETE_GPU_EXT:
        return EglDisplay::GpuType::Discrete;
    case EGL_DEVICE_TYPE_CPU_EXT:
        return EglDisplay::GpuType::Software;
    }
    return std::nullopt;
}

static bool checkSoftwareDevice(::EGLDisplay display)
{
    EGLAttrib deviceValue = 0;
    if (!eglQueryDisplayAttribEXT(display, EGL_DEVICE_EXT, &deviceValue)) {
        return false;
    }
    EGLDeviceEXT device = reinterpret_cast<EGLDeviceEXT>(deviceValue);
    return QByteArrayView(eglQueryDeviceStringEXT(device, EGL_EXTENSIONS)).contains("EGL_MESA_device_software");
}

EglDisplay::EglDisplay(::EGLDisplay display, const QList<QByteArray> &extensions, DrmDevice *drmDevice)
    : m_handle(display)
    , m_clientExtensions(QByteArray(eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS)).split(' '))
    , m_extensions(extensions)
    , m_renderNode(determineRenderNode())
    , m_renderDevNode(devIdForFileName(m_renderNode))
    , m_drmDevice(drmDevice)
    , m_type(hasExtension("EGL_EXT_device_query") ? checkDeviceType(display) : std::nullopt)
    , m_supportsBufferAge(extensions.contains(QByteArrayLiteral("EGL_EXT_buffer_age")) && qgetenv("KWIN_USE_BUFFER_AGE") != "0")
    , m_supportsNativeFence(extensions.contains(QByteArrayLiteral("EGL_ANDROID_native_fence_sync"))
                            && extensions.contains(QByteArrayLiteral("EGL_KHR_wait_sync")))
    , m_isSoftwareRenderer(m_type ? *m_type == GpuType::Software : m_clientExtensions.contains("EGL_EXT_device_query") && checkSoftwareDevice(display))
{
    m_functions.createImageKHR = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
    m_functions.destroyImageKHR = reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(eglGetProcAddress("eglDestroyImageKHR"));
    m_functions.queryDmaBufFormatsEXT = reinterpret_cast<PFNEGLQUERYDMABUFFORMATSEXTPROC>(eglGetProcAddress("eglQueryDmaBufFormatsEXT"));
    m_functions.queryDmaBufModifiersEXT = reinterpret_cast<PFNEGLQUERYDMABUFMODIFIERSEXTPROC>(eglGetProcAddress("eglQueryDmaBufModifiersEXT"));

    auto formats = queryImportFormats();
    m_nonExternalOnlyFormats = std::move(formats.nonExternalOnly);
    m_allFormats = std::move(formats.all);
}

EglDisplay::~EglDisplay()
{
    for (const auto &[key, image] : m_importCache) {
        destroyImage(image);
    }
    eglTerminate(m_handle);
}

QList<QByteArray> EglDisplay::extensions() const
{
    return m_extensions;
}

::EGLDisplay EglDisplay::handle() const
{
    return m_handle;
}

bool EglDisplay::hasExtension(const QByteArray &name) const
{
    return m_extensions.contains(name);
}

QString EglDisplay::renderNode() const
{
    return m_renderNode;
}

bool EglDisplay::supportsBufferAge() const
{
    return m_supportsBufferAge;
}

bool EglDisplay::supportsNativeFence() const
{
    return m_supportsNativeFence;
}

bool EglDisplay::isSoftwareRenderer() const
{
    return m_isSoftwareRenderer;
}

EGLImageKHR EglDisplay::importDmaBufAsImage(const DmaBufAttributes &dmabuf,
                                            YUVMatrixCoefficients coefficients,
                                            EncodingRange range) const
{
    Facet::ImportBuffer buffer{
        .modifier = dmabuf.modifier,
        .width = dmabuf.width,
        .height = dmabuf.height,
        .format = dmabuf.format,
        .planeCount = dmabuf.planeCount,
        .planes = {},
    };
    for (size_t i = 0; i < std::size(buffer.planes); i++) {
        buffer.planes[i] = {dmabuf.fd[i].get(), dmabuf.offset[i], dmabuf.pitch[i]};
    }
    EGLint attribs[51];
    Facet::facet_import_attributes(buffer, int(coefficients), range == EncodingRange::Limited, attribs);
    return createImage(EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, nullptr, attribs);
}

const FormatModifierMap &EglDisplay::allSupportedDrmFormats() const
{
    return m_allFormats;
}

const FormatModifierMap &EglDisplay::nonExternalOnlySupportedDrmFormats() const
{
    return m_nonExternalOnlyFormats;
}

bool EglDisplay::isExternalOnly(uint32_t format, uint64_t modifier) const
{
    const auto it = m_nonExternalOnlyFormats.find(format);
    return it == m_nonExternalOnlyFormats.end() || !it->contains(modifier);
}

EglDisplay::Formats EglDisplay::queryImportFormats() const
{
    if (!hasExtension(QByteArrayLiteral("EGL_EXT_image_dma_buf_import")) || !hasExtension(QByteArrayLiteral("EGL_EXT_image_dma_buf_import_modifiers"))) {
        return {};
    }

    if (m_functions.queryDmaBufFormatsEXT == nullptr) {
        return {};
    }

    EGLint count = 0;
    EGLBoolean success = m_functions.queryDmaBufFormatsEXT(m_handle, 0, nullptr, &count);
    if (!success || count == 0) {
        qCCritical(KWIN_OPENGL) << "eglQueryDmaBufFormatsEXT failed!" << getEglErrorString();
        return {};
    }
    QList<uint32_t> formats(count);
    if (!m_functions.queryDmaBufFormatsEXT(m_handle, count, (EGLint *)formats.data(), &count)) {
        qCCritical(KWIN_OPENGL) << "eglQueryDmaBufFormatsEXT with count" << count << "failed!" << getEglErrorString();
        return {};
    }
    Formats ret;
    const ModifierList implicitModifiers = {DRM_FORMAT_MOD_INVALID, DRM_FORMAT_MOD_LINEAR};
    for (const auto format : std::as_const(formats)) {
        EGLint count = 0;
        const bool success = m_functions.queryDmaBufModifiersEXT
            && m_functions.queryDmaBufModifiersEXT(m_handle, format, 0, nullptr, nullptr, &count);
        if (success && count > 0) {
            QList<uint64_t> tmp;
            tmp.resize(count);
            QList<EGLBoolean> externalOnly(count);
            if (m_functions.queryDmaBufModifiersEXT(m_handle, format, count, tmp.data(), externalOnly.data(), &count)) {
                std::array lists{&ret.all[format], &ret.nonExternalOnly[format]};
                auto next = lists.begin();
                Facet::facet_import_arrangements(tmp.constData(), externalOnly.constData(), tmp.size(), &next, [](void *context, const uint64_t *modifiers, size_t len) {
                    ModifierList *list = *(*static_cast<decltype(next) *>(context))++;
                    *list = ModifierList(QList<uint64_t>(modifiers, modifiers + len));
                });
            }
        } else {
            // no explicit modifiers are supported -> fall back to implicit modifiers
            ret.all[format] = implicitModifiers;
            ret.nonExternalOnly[format] = implicitModifiers;
        }
    }
    return ret;
}

QString EglDisplay::determineRenderNode() const
{
    const QByteArrayView clientExtensions = eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS);
    if (Facet::facet_extensions_have(clientExtensions, QByteArrayView("EGL_EXT_device_query"))) {
        EGLAttrib eglDeviceAttrib;
        if (eglQueryDisplayAttribEXT(m_handle, EGL_DEVICE_EXT, &eglDeviceAttrib)) {
            EGLDeviceEXT eglDevice = reinterpret_cast<EGLDeviceEXT>(eglDeviceAttrib);

            const QByteArrayView deviceExtensions = eglQueryDeviceStringEXT(eglDevice, EGL_EXTENSIONS);
            if (Facet::facet_extensions_have(deviceExtensions, QByteArrayView("EGL_EXT_device_drm_render_node"))) {
                if (const char *node = eglQueryDeviceStringEXT(eglDevice, EGL_DRM_RENDER_NODE_FILE_EXT)) {
                    return QString::fromLocal8Bit(node);
                }
            }
            if (Facet::facet_extensions_have(deviceExtensions, QByteArrayView("EGL_EXT_device_drm"))) {
                // Fallback to display device.
                if (const char *node = eglQueryDeviceStringEXT(eglDevice, EGL_DRM_DEVICE_FILE_EXT)) {
                    return QString::fromLocal8Bit(node);
                }
            }
        }
    }
    return QString();
}

std::optional<dev_t> EglDisplay::renderDevNode() const
{
    return m_renderDevNode;
}

EGLImageKHR EglDisplay::createImage(EGLContext ctx, EGLenum target, EGLClientBuffer buffer, const EGLint *attrib_list) const
{
    Q_ASSERT(m_functions.createImageKHR);
    return m_functions.createImageKHR(m_handle, ctx, target, buffer, attrib_list);
}

void EglDisplay::destroyImage(EGLImageKHR image) const
{
    Q_ASSERT(m_functions.destroyImageKHR);
    m_functions.destroyImageKHR(m_handle, image);
}

static const auto s_disableUdmabuf = environmentVariableBoolValue("KWIN_DISABLE_UDMABUF_IMPORT");

EGLImageKHR EglDisplay::importBufferAsImage(GraphicsBuffer *buffer,
                                            YUVMatrixCoefficients coefficients,
                                            EncodingRange range)
{
    Q_ASSERT(buffer->dmabufAttributes() || buffer->shmAttributes());

    std::tuple key(buffer, coefficients, range);
    auto it = m_importCache.find(key);
    if (Q_LIKELY(it != m_importCache.end())) {
        return it->second;
    }

    EGLImageKHR image = EGL_NO_IMAGE;
    if (buffer->dmabufAttributes()) {
        image = importDmaBufAsImage(*buffer->dmabufAttributes(), coefficients, range);
        // On Nvidia, sampling from udmabuf just results in black,
        // and on i915 there are glitches on some systems
    } else if (buffer->udmabufAttributes() && !s_disableUdmabuf.value_or(m_drmDevice && (m_drmDevice->isNvidia() || m_drmDevice->isI915()))) {
        image = importDmaBufAsImage(*buffer->udmabufAttributes(), coefficients, range);
    }
    m_importCache[key] = image;
    connect(buffer, &QObject::destroyed, this, [this, key]() {
        auto it = m_importCache.find(key);
        destroyImage(it->second);
        m_importCache.erase(it);
    });
    return image;
}

std::optional<EglDisplay::GpuType> EglDisplay::type() const
{
    return m_type;
}

}

#include "moc_egldisplay.cpp"
