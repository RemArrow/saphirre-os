/*
    SPDX-FileCopyrightText: 2018-2020 Red Hat Inc
    SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
    SPDX-FileContributor: Jan Grulich <jgrulich@redhat.com>

    SPDX-License-Identifier: LGPL-2.0-or-later
*/

#include "screencaststream.h"
#include "compositor.h"
#include "core/drm_formats.h"
#include "core/drmdevice.h"
#include "core/gpumanager.h"
#include "core/graphicsbufferallocator.h"
#include "core/renderbackend.h"
#include "core/renderdevice.h"
#include "cursor.h"
#include "kwinscreencast_logging.h"
#include "main.h"
#include "opengl/eglcontext.h"
#include "opengl/eglnativefence.h"
#include "opengl/glframebuffer.h"
#include "opengl/glplatform.h"
#include "opengl/gltexture.h"
#include "pipewirecore.h"
#include "scene/workspacescene.h"
#include "screencastbuffer.h"
#include "screencastsource.h"

#include <KLocalizedString>

#include <QLoggingCategory>
#include <QPainter>
#include <QScopeGuard>

#include <libdrm/drm_fourcc.h>
#include <spa/buffer/meta.h>
#include <spa/pod/dynamic.h>

namespace KWin
{

void ScreenCastStream::onStreamStateChanged(pw_stream_state old, pw_stream_state state, const char *error_message)
{
    qCDebug(KWIN_SCREENCAST) << objectName() << "state changed" << pw_stream_state_as_string(old) << " -> " << pw_stream_state_as_string(state) << error_message;
    if (m_closed) {
        return;
    }

    switch (state) {
    case PW_STREAM_STATE_ERROR:
        qCWarning(KWIN_SCREENCAST) << objectName() << "Stream error: " << error_message;
        break;
    case PW_STREAM_STATE_PAUSED:
        if (nodeId() == 0 && m_pwStream) {
            m_pwNodeId = pw_stream_get_node_id(m_pwStream);
            Q_EMIT ready(nodeId(), objectSerial());
        }
        m_vsync->disarm();
        Facet::facet_cast_forget(*m_cast);
        m_source->pause();
        break;
    case PW_STREAM_STATE_STREAMING:
        m_source->resume();
        break;
    case PW_STREAM_STATE_CONNECTING:
        break;
    case PW_STREAM_STATE_UNCONNECTED:
        close();
        break;
    }
}

#define CURSOR_BPP 4
#define CURSOR_META_SIZE(w, h) (sizeof(struct spa_meta_cursor) + sizeof(struct spa_meta_bitmap) + w * h * CURSOR_BPP)
static const int cursorBitmapSize = 256;
static const int videoDamageRegionCount = 16;

void ScreenCastStream::newStreamParams()
{
    const auto need = Facet::facet_cast_need(*m_cast);
    qCDebug(KWIN_SCREENCAST) << objectName() << "announcing stream params. with dmabuf:" << need.onCard;
    const int buffertypes = 1 << (need.onCard ? SPA_DATA_DmaBuf : SPA_DATA_MemFd);

    struct spa_pod_dynamic_builder pod_builder;
    struct spa_pod_frame f;
    spa_pod_dynamic_builder_init(&pod_builder, nullptr, 0, 1024);
    const auto cleanup = qScopeGuard([&] {
        spa_pod_dynamic_builder_clean(&pod_builder);
    });

    QVarLengthArray<const spa_pod *> params;

    // Buffer parameters for explicit sync. It requires two extra blocks to hold acquire and
    // release syncobjs.
    if (need.timeline) {
        spa_pod_builder_push_object(&pod_builder.b, &f, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers);
        spa_pod_builder_add(&pod_builder.b,
                            SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(3, 2, 4),
                            SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(buffertypes),
                            SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(need.blocks + 2), 0);
        spa_pod_builder_prop(&pod_builder.b, SPA_PARAM_BUFFERS_metaType, SPA_POD_PROP_FLAG_MANDATORY);
        spa_pod_builder_int(&pod_builder.b, 1 << SPA_META_SyncTimeline);
        params.append((spa_pod *)spa_pod_builder_pop(&pod_builder.b, &f));
    }

    // Fallback buffer parameters for DmaBuf with implicit sync or MemFd
    spa_pod_builder_push_object(&pod_builder.b, &f, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers);
    spa_pod_builder_add(&pod_builder.b,
                        SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(3, 2, 4),
                        SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(buffertypes),
                        SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(need.blocks), 0);
    if (!need.onCard) {
        spa_pod_builder_add(&pod_builder.b,
                            SPA_PARAM_BUFFERS_size, SPA_POD_Int(need.size),
                            SPA_PARAM_BUFFERS_stride, SPA_POD_Int(need.stride),
                            SPA_PARAM_BUFFERS_align, SPA_POD_Int(16), 0);
    }
    params.append((spa_pod *)spa_pod_builder_pop(&pod_builder.b, &f));

    // Metadata parameters
    params.append(
        (spa_pod *)spa_pod_builder_add_object(&pod_builder.b,
                                              SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
                                              SPA_PARAM_META_type, SPA_POD_Id(SPA_META_Cursor),
                                              SPA_PARAM_META_size, SPA_POD_Int(CURSOR_META_SIZE(cursorBitmapSize, cursorBitmapSize))));
    params.append(
        (spa_pod *)spa_pod_builder_add_object(&pod_builder.b,
                                              SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
                                              SPA_PARAM_META_type, SPA_POD_Id(SPA_META_VideoDamage),
                                              SPA_PARAM_META_size, SPA_POD_CHOICE_RANGE_Int(sizeof(struct spa_meta_region) * videoDamageRegionCount, sizeof(struct spa_meta_region) * 1, sizeof(struct spa_meta_region) * videoDamageRegionCount)));
    params.append(
        (spa_pod *)spa_pod_builder_add_object(&pod_builder.b,
                                              SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
                                              SPA_PARAM_META_type, SPA_POD_Id(SPA_META_Header),
                                              SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_header))));
    if (need.timeline) {
        params.append(
            (spa_pod *)spa_pod_builder_add_object(&pod_builder.b,
                                                  SPA_TYPE_OBJECT_ParamMeta, SPA_PARAM_Meta,
                                                  SPA_PARAM_META_type, SPA_POD_Id(SPA_META_SyncTimeline),
                                                  SPA_PARAM_META_size, SPA_POD_Int(sizeof(struct spa_meta_sync_timeline))));
    }

    pw_stream_update_params(m_pwStream, params.data(), params.count());
}

void ScreenCastStream::onStreamParamChanged(uint32_t id, const struct spa_pod *format)
{
    if (m_closed) {
        return;
    }

    if (!format || id != SPA_PARAM_Format) {
        qCDebug(KWIN_SCREENCAST) << objectName() << "stream param request ignored, id:" << id << "and with format:" << (format != nullptr);
        return;
    }

    // A new one every time, because the parser only writes what is there
    spa_video_info_raw videoFormat = {};
    if (spa_format_video_raw_parse(format, &videoFormat) < 0) {
        return;
    }
    m_videoFormat = videoFormat;
    const QSize negotiatedSize(m_videoFormat.size.width, m_videoFormat.size.height);

    qCDebug(KWIN_SCREENCAST) << objectName() << "negotiated stream size to" << negotiatedSize;
    Facet::facet_cast_agree(*m_cast, {negotiatedSize, m_videoFormat.format, {m_videoFormat.max_framerate.num, m_videoFormat.max_framerate.denom}});

    if (m_source && m_source->followsStreamSize()) {
        m_source->resize(negotiatedSize);
    }

    m_vsync->setRefreshRate(Facet::facet_cast_rate(*m_cast));

    Facet::CastModifiers modifiers;
    if (auto property = spa_pod_find_prop(format, nullptr, SPA_FORMAT_VIDEO_modifier)) {
        // Usually a list, but it can be a single one too, and then its size is only that of the number
        const spa_pod *value = &property->value;
        const size_t before = spa_pod_is_choice(value) ? sizeof(spa_pod_choice_body) : 0;
        modifiers = {(uint64_t *)((char *)SPA_POD_BODY(value) + before), (SPA_POD_BODY_SIZE(value) - before) / sizeof(uint64_t)};
    }
    Facet::CastTry attempt;
    if (!Facet::facet_cast_receive(*m_cast, modifiers, attempt)) {
        const auto works = testCreateDmaBuf(attempt);
        Facet::facet_cast_tried(*m_cast, works ? &*works : nullptr);
        qCDebug(KWIN_SCREENCAST) << objectName() << "Stream dmabuf modifiers received, offering our best suited modifier" << works.has_value();
        updateFormats(works.has_value());
        return;
    }

    qCDebug(KWIN_SCREENCAST) << objectName() << "Stream format found, defining buffers";
    newStreamParams();
}

void ScreenCastStream::onStreamAddBuffer(pw_buffer *pwBuffer)
{
    if (m_closed) {
        return;
    }

    struct spa_data *spa_data = pwBuffer->buffer->datas;
    if (spa_data[0].type & (1 << SPA_DATA_DmaBuf)) {
        GraphicsBufferOptions options{
            .size = QSize(m_videoFormat.size.width, m_videoFormat.size.height),
            .format = Facet::facet_cast_format(m_videoFormat.format),
            .modifiers = {m_videoFormat.modifier},
            .scanout = false,
        };
        if (auto dmabuf = DmaBufScreenCastBuffer::create(m_source->renderDevice(), pwBuffer, options)) {
            pwBuffer->user_data = dmabuf;
            Facet::facet_cast_add_buffer(*m_cast, uintptr_t(static_cast<ScreenCastBuffer *>(dmabuf)));
            return;
        }
    }

    if (spa_data[0].type & (1 << SPA_DATA_MemFd)) {
        if (auto memfd = MemFdScreenCastBuffer::create(pwBuffer, GraphicsBufferOptions{
                                                                     .size = QSize(m_videoFormat.size.width, m_videoFormat.size.height),
                                                                     .format = Facet::facet_cast_format(m_videoFormat.format),
                                                                     .software = true,
                                                                     .scanout = false,
                                                                 })) {
            pwBuffer->user_data = memfd;
            Facet::facet_cast_add_buffer(*m_cast, uintptr_t(static_cast<ScreenCastBuffer *>(memfd)));
            return;
        }
    }
}

void ScreenCastStream::onStreamRemoveBuffer(pw_buffer *pwBuffer)
{
    if (ScreenCastBuffer *buffer = static_cast<ScreenCastBuffer *>(pwBuffer->user_data)) {
        Facet::facet_cast_remove_buffer(*m_cast, uintptr_t(buffer));
        delete buffer;
        pwBuffer->user_data = nullptr;
    }

    m_dequeuedBuffers.removeOne(pwBuffer);
}

ScreenCastStream::ScreenCastStream(ScreenCastSource *source, std::shared_ptr<PipeWireCore> pwCore, QObject *parent)
    : QObject(parent)
    , m_pwCore(pwCore)
    , m_source(source)
    , m_cast(Facet::facet_cast_new(source->textureSize()), Facet::facet_cast_free)
    , m_vsync(std::make_unique<VsyncSource>())
{
    connect(source, &ScreenCastSource::frame, this, [this]() {
        scheduleRecord(Content::Video);
    });
    connect(source, &ScreenCastSource::closed, this, &ScreenCastStream::close);
    connect(GpuManager::self(), &GpuManager::renderDeviceRemoved, this, [this](RenderDevice *removed) {
        if (removed == m_source->renderDevice()) {
            close();
        }
    });

    m_pwStreamEvents.version = PW_VERSION_STREAM_EVENTS;
    m_pwStreamEvents.add_buffer = [](void *data, struct pw_buffer *buffer) {
        auto _this = static_cast<ScreenCastStream *>(data);
        _this->onStreamAddBuffer(buffer);
    };
    m_pwStreamEvents.remove_buffer = [](void *data, struct pw_buffer *buffer) {
        auto _this = static_cast<ScreenCastStream *>(data);
        _this->onStreamRemoveBuffer(buffer);
    };
    m_pwStreamEvents.state_changed = [](void *data, pw_stream_state old, pw_stream_state state, const char *error_message) {
        auto _this = static_cast<ScreenCastStream *>(data);
        _this->onStreamStateChanged(old, state, error_message);
    };
    m_pwStreamEvents.param_changed = [](void *data, uint32_t id, const struct spa_pod *param) {
        auto _this = static_cast<ScreenCastStream *>(data);
        _this->onStreamParamChanged(id, param);
    };

    m_vsync->setRefreshRate(Facet::facet_cast_rate(*m_cast));
    connect(m_vsync.get(), &VsyncSource::vblankOccurred, this, [this](std::chrono::nanoseconds timestamp) {
        record(timestamp);
        Facet::facet_cast_forget(*m_cast);
    });
}

ScreenCastStream::~ScreenCastStream()
{
    m_closed = true;

    if (m_pwStream) {
        pw_stream_destroy(m_pwStream);
    }
}

bool ScreenCastStream::init()
{
    if (!m_pwCore->m_error.isEmpty()) {
        m_error = m_pwCore->m_error;
        return false;
    }

    if (!Compositor::self()->primaryDevice()->eglContext()) {
        return false;
    }

    connect(m_pwCore.get(), &PipeWireCore::pipewireFailed, this, &ScreenCastStream::coreFailed);

    if (!createStream()) {
        qCWarning(KWIN_SCREENCAST) << objectName() << "Failed to create PipeWire stream";
        m_error = i18n("Failed to create PipeWire stream");
        return false;
    }

    return true;
}

uint ScreenCastStream::nodeId()
{
    return m_pwNodeId;
}

uint64_t ScreenCastStream::objectSerial() const
{
    return pw_properties_get_uint64(pw_stream_get_properties(m_pwStream), PW_KEY_OBJECT_SERIAL, 0);
}

bool ScreenCastStream::createStream()
{
    const QByteArray objname = "kwin-screencast-" + objectName().toUtf8();
    m_pwStream = pw_stream_new(m_pwCore->pwCore, objname, nullptr);

    const auto supported = Compositor::self()->backend()->supportedFormats();
    const auto modifiers = [&supported](uint32_t format) {
        static const uint64_t nothing = 0; // An empty list isn't the same as none, but has no address
        const auto it = supported.constFind(format);
        return it == supported.constEnd() ? Facet::CastModifiers{} : Facet::CastModifiers{it->isEmpty() ? &nothing : it->constData(), size_t(it->size())};
    };
    const auto attempt = Facet::facet_cast_choose(*m_cast, m_source->drmFormat(), modifiers(m_source->drmFormat()), modifiers(DRM_FORMAT_ARGB8888));
    const bool hasDmaBuf = testCreateDmaBuf(attempt).has_value();
    Facet::facet_cast_set_on_card(*m_cast, hasDmaBuf);

    char buffer[2048];
    QList<const spa_pod *> params = buildFormats(false, buffer);

    pw_stream_add_listener(m_pwStream, &m_streamListener, &m_pwStreamEvents, this);
    auto flags = pw_stream_flags(PW_STREAM_FLAG_DRIVER | PW_STREAM_FLAG_ALLOC_BUFFERS);

    if (pw_stream_connect(m_pwStream, PW_DIRECTION_OUTPUT, SPA_ID_INVALID, flags, params.data(), params.count()) != 0) {
        qCWarning(KWIN_SCREENCAST) << objectName() << "Could not connect to stream";
        pw_stream_destroy(m_pwStream);
        m_pwStream = nullptr;
        return false;
    }

    switch (m_cursorMode) {
    case ScreencastV1Interface::Hidden:
        break;
    case ScreencastV1Interface::Embedded:
    case ScreencastV1Interface::Metadata:
        m_cursorChangedConnection = connect(Cursors::self(), &Cursors::currentCursorChanged, this, &ScreenCastStream::invalidateCursor);
        m_cursorPositionChangedConnection = connect(Cursors::self(), &Cursors::positionChanged, this, [this] {
            scheduleRecord(Content::Cursor);
        });
        break;
    }

    qCDebug(KWIN_SCREENCAST) << objectName() << "stream created, drm format:" << FormatInfo::drmFormatName(attempt.format) << "with DMA-BUF:" << hasDmaBuf;
    return true;
}

void ScreenCastStream::coreFailed(const QString &errorMessage)
{
    m_error = errorMessage;
    close();
}

void ScreenCastStream::close()
{
    if (m_closed) {
        return;
    }

    m_closed = true;
    m_vsync->disarm();

    disconnect(m_cursorChangedConnection);
    m_cursorChangedConnection = {};
    disconnect(m_cursorPositionChangedConnection);
    m_cursorPositionChangedConnection = {};

    m_source.reset();

    Q_EMIT closed();
}

void ScreenCastStream::scheduleRecord(Contents contents)
{
    Q_ASSERT(!m_closed);

    const char *error = "";
    auto state = pw_stream_get_state(m_pwStream, &error);
    if (state != PW_STREAM_STATE_STREAMING) {
        if (error) {
            qCWarning(KWIN_SCREENCAST) << objectName() << "Failed to record frame: stream is not active" << error;
        }
        return;
    }

    if (Facet::facet_cast_depends_on_pointer(*m_cast, contents) && !m_source->includesCursor(Cursors::self()->currentCursor())) {
        return;
    }

    Facet::facet_cast_add(*m_cast, contents);

    m_vsync->arm(std::chrono::steady_clock::now().time_since_epoch());
}

pw_buffer *ScreenCastStream::dequeueBuffer()
{
    const auto isBufferUsable = [](pw_buffer *pwBuffer) {
        const spa_buffer *spaBuffer = pwBuffer->buffer;
        const spa_data *spaData = spaBuffer->datas;

        if (spaData[0].type != SPA_DATA_DmaBuf) {
            return true;
        }

        auto dmabuf = static_cast<DmaBufScreenCastBuffer *>(pwBuffer->user_data);
        if (dmabuf && dmabuf->synctimeline) {
            spa_meta_sync_timeline *synctmeta =
                static_cast<spa_meta_sync_timeline *>(spa_buffer_find_meta_data(spaBuffer,
                                                                                SPA_META_SyncTimeline,
                                                                                sizeof(spa_meta_sync_timeline)));
            return dmabuf->synctimeline->isMaterialized(synctmeta->release_point);
        }

        return true;
    };

    // First, search the list of already dequeued buffers
    auto foundBuffer = std::find_if(m_dequeuedBuffers.begin(), m_dequeuedBuffers.end(), isBufferUsable);
    if (foundBuffer != m_dequeuedBuffers.end()) {
        pw_buffer *pwBuffer = *foundBuffer;
        m_dequeuedBuffers.erase(foundBuffer);
        return pwBuffer;
    }

    // If we do not have a usable dequeued buffer, fetch a new one from the stream
    pw_buffer *pwBuffer = pw_stream_dequeue_buffer(m_pwStream);
    if (!pwBuffer) {
        return nullptr;
    }

    if (!pwBuffer->user_data) {
        qCWarning(KWIN_SCREENCAST) << objectName() << "Received stream buffer that does not contain user data";
        corruptHeader(pwBuffer->buffer);
        pw_stream_queue_buffer(m_pwStream, pwBuffer);
        return nullptr;
    }

    if (!isBufferUsable(pwBuffer)) {
        m_dequeuedBuffers.append(pwBuffer);
        return nullptr;
    }

    return pwBuffer;
}

void ScreenCastStream::record(std::chrono::nanoseconds timestamp)
{
    struct pw_buffer *pwBuffer = dequeueBuffer();
    if (!pwBuffer) {
        return;
    }

    m_source->setNextPresentationTimestamp(timestamp, Facet::facet_cast_rate(*m_cast));

    struct spa_buffer *spa_buffer = pwBuffer->buffer;
    struct spa_data *spa_data = spa_buffer->datas;

    ScreenCastBuffer *buffer = static_cast<ScreenCastBuffer *>(pwBuffer->user_data);

    bool hasPicture = Facet::facet_cast_has_picture(*m_cast, m_cursorMode);
    switch (m_cursorMode) {
    case ScreencastV1Interface::Hidden:
        m_source->setRenderCursor(false);
        break;
    case ScreencastV1Interface::Metadata:
        m_source->setRenderCursor(false);
        addCursorMetadata(spa_buffer, Cursors::self()->currentCursor());
        break;
    case ScreencastV1Interface::Embedded: {
        const bool visible = m_source->includesCursor(Cursors::self()->currentCursor());
        Facet::facet_cast_show_pointer(*m_cast, visible); // once it's gone, there has to be a picture without it
        m_source->setRenderCursor(visible);
        break;
    }
    }

    const auto &context = m_source->eglContext();
    if (!context || !context->makeCurrent()) {
        pw_stream_return_buffer(m_pwStream, pwBuffer);
        // TODO maybe re-allocate buffers and deal with this better?
        close();
        return;
    }

    spa_meta_sync_timeline *synctmeta = nullptr;
    Region damage;
    if (hasPicture) {
        const int age = Facet::facet_cast_draw(*m_cast, uintptr_t(buffer));
        if (auto memfd = dynamic_cast<MemFdScreenCastBuffer *>(buffer)) {
            const auto drawn = m_source->render(memfd->view.image(), m_damageJournal.accumulate(age, Region::infinite()));
            hasPicture = drawn.has_value();
            damage = drawn.value_or(Region{});
        } else if (auto dmabuf = dynamic_cast<DmaBufScreenCastBuffer *>(buffer)) {
            if (dmabuf->synctimeline) {
                synctmeta = static_cast<spa_meta_sync_timeline *>(spa_buffer_find_meta_data(spa_buffer,
                                                                                            SPA_META_SyncTimeline,
                                                                                            sizeof(spa_meta_sync_timeline)));
                FileDescriptor syncFileFd = dmabuf->synctimeline->exportSyncFile(synctmeta->release_point);
                EGLNativeFence fence = EGLNativeFence::importFence(m_source->renderDevice()->eglDisplay(), std::move(syncFileFd));
                if (fence.waitSync() != EGL_TRUE) {
                    qCWarning(KWIN_SCREENCAST) << objectName() << "Failed to wait on a fence, recording may be corrupted";
                }
            }

            damage = m_source->render(dmabuf->framebuffer.get(), m_damageJournal.accumulate(age, Region::infinite()));
        }
        m_damageJournal.add(damage);
    }

    if (spa_data[0].type == SPA_DATA_DmaBuf) {
        if (synctmeta) {
            EGLNativeFence fence(m_source->renderDevice()->eglDisplay());

            synctmeta->acquire_point = synctmeta->release_point + 1;
            synctmeta->release_point = synctmeta->acquire_point + 1;

            auto dmabuf = static_cast<DmaBufScreenCastBuffer *>(buffer);
            dmabuf->synctimeline->moveInto(synctmeta->acquire_point, fence.takeFileDescriptor());
        } else {
            // Implicit sync is broken on Nvidia and with llvmpipe
            if (context->glPlatform()->isNvidia() || context->isSoftwareRenderer()) {
                glFinish();
            } else {
                glFlush();
            }
        }
    }

    addDamage(spa_buffer, damage);
    addHeader(spa_buffer, timestamp);

    if (hasPicture) {
        spa_data->chunk->flags = SPA_CHUNK_FLAG_NONE;
    } else {
        // in pipewire terms, corrupted means "do not look at the frame contents" and here they're empty.
        spa_data->chunk->flags = SPA_CHUNK_FLAG_CORRUPTED;
    }

    pw_stream_queue_buffer(m_pwStream, pwBuffer);

    if (!m_source->followsStreamSize()) {
        updateStreamSize(m_source->textureSize());
    }
}

void ScreenCastStream::updateStreamSize(const QSize &resolution)
{
    if (Facet::facet_cast_resize(*m_cast, resolution)) {
        updateFormats(false);
    }
}

void ScreenCastStream::updateFormats(bool fixate)
{
    char buffer[2048];
    auto params = buildFormats(fixate, buffer);
    pw_stream_update_params(m_pwStream, params.data(), params.count());
}

void ScreenCastStream::addHeader(spa_buffer *spaBuffer, std::chrono::nanoseconds timestamp)
{
    spa_meta_header *spaHeader = (spa_meta_header *)spa_buffer_find_meta_data(spaBuffer, SPA_META_Header, sizeof(spa_meta_header));
    if (spaHeader) {
        spaHeader->flags = 0;
        spaHeader->dts_offset = 0;
        spaHeader->seq = m_sequential++;
        spaHeader->pts = timestamp.count();
    }
}

void ScreenCastStream::corruptHeader(spa_buffer *spaBuffer)
{
    spa_meta_header *spaHeader = (spa_meta_header *)spa_buffer_find_meta_data(spaBuffer, SPA_META_Header, sizeof(spa_meta_header));
    if (spaHeader) {
        spaHeader->flags = SPA_META_HEADER_FLAG_CORRUPTED;
    }
}

void ScreenCastStream::addDamage(spa_buffer *spaBuffer, const Region &damagedRegion)
{
    if (spa_meta *vdMeta = spa_buffer_find_meta(spaBuffer, SPA_META_VideoDamage)) {
        const Rect bounds = damagedRegion.boundingRect();
        Facet::facet_cast_news(damagedRegion.rects().data(), damagedRegion.rects().size(), bounds, videoDamageRegionCount - 1,
                               spa_meta_first(vdMeta), vdMeta->size / sizeof(spa_meta_region));
    }
}

void ScreenCastStream::invalidateCursor()
{
    Facet::facet_cast_pointer_changed(*m_cast);
}

QList<const spa_pod *> ScreenCastStream::buildFormats(bool fixate, char buffer[2048])
{
    Facet::CastOffer offers[3]{};
    const size_t count = Facet::facet_cast_offers(*m_cast, fixate, m_source->followsStreamSize(), offers);
    const spa_fraction maxFramerate = SPA_FRACTION(m_source->refreshRate(), 1000);

    spa_pod_builder podBuilder = SPA_POD_BUILDER_INIT(buffer, 2048);
    QList<const spa_pod *> params;
    for (const auto &offer : std::span(offers, count)) {
        params.append(buildFormat(&podBuilder, offer, maxFramerate));
    }
    return params;
}

spa_pod *ScreenCastStream::buildFormat(struct spa_pod_builder *b, const Facet::CastOffer &offer, struct spa_fraction maxFramerate)
{
    const auto rectangle = [](const QSize &size) {
        return SPA_RECTANGLE(uint32_t(size.width()), uint32_t(size.height()));
    };
    const spa_rectangle defaultSize = rectangle(offer.usual), minSize = rectangle(offer.min), maxSize = rectangle(offer.max);
    const spa_fraction variable = SPA_FRACTION(0, 1);

    struct spa_pod_frame f[2];
    spa_pod_builder_push_object(b, &f[0], SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat);
    spa_pod_builder_add(b, SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video), 0);
    spa_pod_builder_add(b, SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw), 0);

    spa_pod_builder_add(b, SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(SPA_POD_Rectangle(&defaultSize), SPA_POD_Rectangle(&minSize), SPA_POD_Rectangle(&maxSize)), 0);

    spa_pod_builder_add(b, SPA_FORMAT_VIDEO_framerate, SPA_POD_Fraction(&variable), 0);
    spa_pod_builder_add(b, SPA_FORMAT_VIDEO_maxFramerate,
                        SPA_POD_CHOICE_RANGE_Fraction(
                            SPA_POD_Fraction(&maxFramerate),
                            SPA_POD_Fraction(&variable),
                            SPA_POD_Fraction(&maxFramerate)),
                        0);

    if (offer.other) {
        spa_pod_builder_add(b, SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(3, offer.format, offer.format, offer.other), 0);
    } else {
        spa_pod_builder_add(b, SPA_FORMAT_VIDEO_format, SPA_POD_Id(offer.format), 0);
    }

    if (offer.modifiers.len) {
        spa_pod_builder_prop(b, SPA_FORMAT_VIDEO_modifier, SPA_POD_PROP_FLAG_MANDATORY | (offer.sure ? 0 : SPA_POD_PROP_FLAG_DONT_FIXATE));
        spa_pod_builder_push_choice(b, &f[1], SPA_CHOICE_Enum, 0);

        int c = 0;
        for (uint64_t modifier : std::span(offer.modifiers.data, offer.modifiers.len)) {
            spa_pod_builder_long(b, modifier);
            if (c++ == 0) {
                spa_pod_builder_long(b, modifier);
            }
        }
        spa_pod_builder_pop(b, &f[1]);
    }
    return (spa_pod *)spa_pod_builder_pop(b, &f[0]);
}

void ScreenCastStream::addCursorMetadata(spa_buffer *spaBuffer, Cursor *cursor)
{
    if (!cursor) {
        return;
    }

    auto spaMetaCursor = (spa_meta_cursor *)spa_buffer_find_meta_data(spaBuffer, SPA_META_Cursor, sizeof(spa_meta_cursor));
    if (!spaMetaCursor) {
        return;
    }

    const bool visible = m_source->includesCursor(cursor);
    Facet::facet_cast_show_pointer(*m_cast, visible);
    spaMetaCursor->id = visible;
    if (!visible) {
        return;
    }

    const auto mark = Facet::facet_cast_mark(*m_cast, m_source->mapFromGlobal(cursor->pos()), cursor->hotspot(), cursor->rect().size(), m_source->devicePixelRatio(), cursorBitmapSize);
    spaMetaCursor->position = SPA_POINT(mark.at.x(), mark.at.y());
    spaMetaCursor->hotspot = SPA_POINT(mark.tip.x(), mark.tip.y());
    spaMetaCursor->bitmap_offset = mark.isNew ? sizeof(struct spa_meta_cursor) : 0;
    if (!mark.isNew) {
        return;
    }

    struct spa_meta_bitmap *spaMetaBitmap = SPA_MEMBER(spaMetaCursor,
                                                       spaMetaCursor->bitmap_offset,
                                                       struct spa_meta_bitmap);
    spaMetaBitmap->format = SPA_VIDEO_FORMAT_RGBA;
    spaMetaBitmap->offset = sizeof(struct spa_meta_bitmap);
    spaMetaBitmap->size = SPA_RECTANGLE(uint32_t(mark.size.width()), uint32_t(mark.size.height()));
    spaMetaBitmap->stride = spaMetaBitmap->size.width * 4;

    uint8_t *bitmap_data = SPA_MEMBER(spaMetaBitmap, spaMetaBitmap->offset, uint8_t);
    QImage dest(bitmap_data,
                spaMetaBitmap->size.width,
                spaMetaBitmap->size.height,
                spaMetaBitmap->stride,
                QImage::Format_RGBA8888_Premultiplied);
    dest.fill(Qt::transparent);

    const QImage image = kwinApp()->cursorImage().image();
    if (!image.isNull()) {
        QPainter painter(&dest);
        painter.setRenderHint(QPainter::SmoothPixmapTransform, true);
        painter.drawImage(Rect({0, 0}, mark.whole), image);
    }
}

void ScreenCastStream::setCursorMode(ScreencastV1Interface::CursorMode mode)
{
    m_cursorMode = mode;
}

std::optional<Facet::CastBuffer> ScreenCastStream::testCreateDmaBuf(const Facet::CastTry &attempt)
{
    RenderDevice *device = m_source->renderDevice();
    GraphicsBuffer *buffer = device->allocator()->allocate(GraphicsBufferOptions{
        .size = attempt.size,
        .format = attempt.format,
        .modifiers = QList<uint64_t>(attempt.modifiers.data, attempt.modifiers.data + attempt.modifiers.len),
        .scanout = false,
    });
    if (!buffer) {
        return std::nullopt;
    }
    auto drop = qScopeGuard([&buffer]() {
        buffer->drop();
    });

    const DmaBufAttributes *attrs = buffer->dmabufAttributes();
    if (!attrs) {
        return std::nullopt;
    }

    // Also test if we can actually create the framebuffer,
    // since this may fail on some drivers with some modifiers
    // (namely Nvidia with the implicit modifier)
    const auto context = device->eglContext();
    if (!context || !context->makeCurrent()) {
        return std::nullopt;
    }

    auto texture = context->importDmaBufAsTexture(*attrs);
    if (!texture) {
        return std::nullopt;
    }
    auto framebuffer = std::make_unique<GLFramebuffer>(texture.get());
    if (!framebuffer->valid()) {
        return std::nullopt;
    }

    return Facet::CastBuffer{
        .planes = attrs->planeCount,
        .size = QSize(attrs->width, attrs->height),
        .modifier = attrs->modifier,
        .timeline = device->drmDevice() && device->drmDevice()->supportsSyncObjTimelines(),
    };
}

} // namespace KWin

#include "moc_screencaststream.cpp"
