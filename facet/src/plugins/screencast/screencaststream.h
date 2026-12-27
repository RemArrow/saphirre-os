/*
    SPDX-FileCopyrightText: 2018-2020 Red Hat Inc
    SPDX-FileCopyrightText: 2020 Aleix Pol Gonzalez <aleixpol@kde.org>
    SPDX-FileContributor: Jan Grulich <jgrulich@redhat.com>

    SPDX-License-Identifier: LGPL-2.0-or-later
*/

#pragma once

#include "facet/cast.h"
#include "utils/damagejournal.h"
#include "utils/vsyncsource.h"
#include "wayland/screencast_v1.h"

#include <QHash>
#include <QObject>
#include <QTimer>
#include <chrono>
#include <memory>
#include <optional>

#include <pipewire/pipewire.h>
#include <spa/param/format-utils.h>
#include <spa/param/props.h>
#include <spa/param/video/format-utils.h>

namespace KWin
{

class Cursor;
class PipeWireCore;
class Region;
class ScreenCastBuffer;
class ScreenCastSource;

class KWIN_EXPORT ScreenCastStream : public QObject
{
    Q_OBJECT

public:
    explicit ScreenCastStream(ScreenCastSource *source, std::shared_ptr<PipeWireCore> pwCore, QObject *parent);
    ~ScreenCastStream();

    enum class Content {
        None,
        Video = 0x1,
        Cursor = 0x2,
    };
    Q_FLAG(Content)
    Q_DECLARE_FLAGS(Contents, Content)

    bool init();
    uint nodeId();
    uint64_t objectSerial() const;
    QString error() const
    {
        return m_error;
    }

    void close();

    void scheduleRecord(Contents contents = Content::Video);

    void setCursorMode(ScreencastV1Interface::CursorMode mode);

public Q_SLOTS:
    void invalidateCursor();

Q_SIGNALS:
    void ready(quint32 nodeId, quint64 objectSerial);
    void closed();

private:
    void onStreamParamChanged(uint32_t id, const struct spa_pod *format);
    void onStreamStateChanged(pw_stream_state old, pw_stream_state state, const char *error_message);
    void onStreamAddBuffer(pw_buffer *buffer);
    void onStreamRemoveBuffer(pw_buffer *buffer);

    bool createStream();
    QList<const spa_pod *> buildFormats(bool fixate, char buffer[2048]);
    void updateStreamSize(const QSize &resolution);
    void updateFormats(bool fixate);
    void coreFailed(const QString &errorMessage);
    void addCursorMetadata(spa_buffer *spaBuffer, Cursor *cursor);
    void addHeader(spa_buffer *spaBuffer, std::chrono::nanoseconds timestamp);
    void corruptHeader(spa_buffer *spaBuffer);
    void addDamage(spa_buffer *spaBuffer, const Region &damagedRegion);
    void newStreamParams();
    spa_pod *buildFormat(struct spa_pod_builder *b, const Facet::CastOffer &offer, struct spa_fraction maxFramerate);
    pw_buffer *dequeueBuffer();
    void record(std::chrono::nanoseconds timestamp);

    std::optional<Facet::CastBuffer> testCreateDmaBuf(const Facet::CastTry &attempt);

    std::shared_ptr<PipeWireCore> m_pwCore;
    std::unique_ptr<ScreenCastSource> m_source;
    struct pw_stream *m_pwStream = nullptr;
    spa_hook m_streamListener;
    pw_stream_events m_pwStreamEvents = {};

    uint32_t m_pwNodeId = 0;

    const std::unique_ptr<Facet::Cast, decltype(&Facet::facet_cast_free)> m_cast;
    bool m_closed = false;

    spa_video_info_raw m_videoFormat = {};
    QString m_error;

    ScreencastV1Interface::CursorMode m_cursorMode = ScreencastV1Interface::Hidden;
    QMetaObject::Connection m_cursorChangedConnection;
    QMetaObject::Connection m_cursorPositionChangedConnection;

    quint64 m_sequential = 0;

    std::unique_ptr<VsyncSource> m_vsync;
    QList<pw_buffer *> m_dequeuedBuffers;

    DamageJournal m_damageJournal;
};

} // namespace KWin

Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::ScreenCastStream::Contents)
