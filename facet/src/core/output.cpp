/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2018 Roman Gilg <subdiff@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "output.h"
#include "brightnessdevice.h"
#include "iccprofile.h"
#include "outputconfiguration.h"
#include "regionbridge.h"

#include "facet/transform.h"

#include <KConfigGroup>
#include <KLocalizedString>
#include <KSharedConfig>

#include <QJSEngine>

#include <libdrm/drm_mode.h>
#include <libxcvt/libxcvt.h>

namespace KWin
{

QDebug operator<<(QDebug debug, const LogicalOutput *output)
{
    QDebugStateSaver saver(debug);
    debug.nospace();
    if (output) {
        debug << output->metaObject()->className() << '(' << static_cast<const void *>(output);
        debug << ", name=" << output->name();
        debug << ", geometry=" << output->geometry();
        debug << ", scale=" << output->scale();
        if (debug.verbosity() > 2) {
            debug << ", manufacturer=" << output->backendOutput()->manufacturer();
            debug << ", model=" << output->backendOutput()->model();
            debug << ", serialNumber=" << output->backendOutput()->serialNumber();
        }
        debug << ')';
    } else {
        debug << "LogicalOutput(0x0)";
    }
    return debug;
}

CvtModeline CvtModeline::generate(const QSize &size, uint32_t refreshRate, bool reducedBlanking, bool interlaced)
{
    libxcvt_mode_info *modeInfo = libxcvt_gen_mode_info(size.width(), size.height(), refreshRate / 1000.0f, reducedBlanking, interlaced);

    const CvtModeline modeline{
        .clock = uint32_t(modeInfo->dot_clock),
        .hdisplay = uint16_t(modeInfo->hdisplay),
        .hsyncStart = modeInfo->hsync_start,
        .hsyncEnd = modeInfo->hsync_end,
        .htotal = modeInfo->htotal,
        .hskew = 0,
        .vdisplay = uint16_t(modeInfo->vdisplay),
        .vsyncStart = modeInfo->vsync_start,
        .vsyncEnd = modeInfo->vsync_end,
        .vtotal = modeInfo->vtotal,
        .vscan = 1,
        .flags = modeInfo->mode_flags,
    };

    free(modeInfo);

    return modeline;
}

QSize CvtModeline::size() const
{
    return QSize(hdisplay, vdisplay);
}

uint32_t CvtModeline::refreshRate() const
{
    uint64_t refreshRate = (clock * 1000000LL / htotal + vtotal / 2) / vtotal;

    if (flags & DRM_MODE_FLAG_INTERLACE) {
        refreshRate *= 2;
    }

    if (flags & DRM_MODE_FLAG_DBLSCAN) {
        refreshRate /= 2;
    }

    if (vscan > 1) {
        refreshRate /= vscan;
    }

    return refreshRate;
}

OutputModeline::OutputModeline()
{
}

OutputModeline::OutputModeline(const QSize &size, uint32_t refreshRate, Flags flags)
    : OutputModeline(BasicModeline{size, refreshRate}, flags)
{
}

OutputModeline::OutputModeline(const OutputTimings &timings, Flags flags)
    : m_timings(timings)
    , m_flags(flags)
{
}

bool OutputModeline::isEmpty() const
{
    return size().isEmpty();
}

QSize OutputModeline::size() const
{
    if (const auto cvt = std::get_if<CvtModeline>(&m_timings)) {
        return cvt->size();
    } else if (const auto basic = std::get_if<BasicModeline>(&m_timings)) {
        return basic->size;
    }
    return QSize();
}

uint32_t OutputModeline::refreshRate() const
{
    if (const auto cvt = std::get_if<CvtModeline>(&m_timings)) {
        return cvt->refreshRate();
    } else if (const auto basic = std::get_if<BasicModeline>(&m_timings)) {
        return basic->refreshRate;
    }
    return 0;
}

OutputModeline::Flags OutputModeline::flags() const
{
    return m_flags;
}

std::optional<CvtModeline> OutputModeline::cvt() const
{
    if (const auto cvt = std::get_if<CvtModeline>(&m_timings)) {
        return *cvt;
    }
    return std::nullopt;
}

std::optional<BasicModeline> OutputModeline::basic() const
{
    if (const auto basic = std::get_if<BasicModeline>(&m_timings)) {
        return *basic;
    }
    return std::nullopt;
}

OutputModeline OutputModeline::withFlags(Flags flags) const
{
    return OutputModeline(m_timings, m_flags | flags);
}

std::shared_ptr<OutputMode> OutputModeline::match(const QList<std::shared_ptr<OutputMode>> &modes) const
{
    for (const auto &mode : modes) {
        if (mode->isRemoved()) {
            continue;
        }
        if (mode->modeline() == *this) {
            return mode;
        }
    }
    return nullptr;
}

OutputMode::OutputMode(const OutputModeline &modeline)
    : m_modeline(modeline)
{
}

QSize OutputMode::size() const
{
    return m_modeline.size();
}

uint32_t OutputMode::refreshRate() const
{
    return m_modeline.refreshRate();
}

OutputModeline::Flags OutputMode::flags() const
{
    return m_modeline.flags();
}

OutputModeline OutputMode::modeline() const
{
    return m_modeline;
}

bool OutputMode::isRemoved() const
{
    return m_removed;
}

void OutputMode::setRemoved()
{
    m_removed = true;
}

OutputTransform::Kind OutputTransform::kind() const
{
    return m_kind;
}

OutputTransform OutputTransform::inverted() const
{
    return Facet::facet_transform_inverted(m_kind);
}

RectF OutputTransform::map(const RectF &rect, const QSizeF &bounds) const
{
    return Facet::facet_transform_rectf(m_kind, rect, bounds.width(), bounds.height());
}

Rect OutputTransform::map(const Rect &rect, const QSize &bounds) const
{
    return Facet::facet_transform_rect(m_kind, rect, bounds.width(), bounds.height());
}

QPointF OutputTransform::map(const QPointF &point, const QSizeF &bounds) const
{
    qreal x = point.x();
    qreal y = point.y();
    Facet::facet_transform_pointf(m_kind, x, y, bounds.width(), bounds.height());
    return QPointF(x, y);
}

QPoint OutputTransform::map(const QPoint &point, const QSize &bounds) const
{
    int x = point.x();
    int y = point.y();
    Facet::facet_transform_point(m_kind, x, y, bounds.width(), bounds.height());
    return QPoint(x, y);
}

QSizeF OutputTransform::map(const QSizeF &size) const
{
    qreal width = size.width();
    qreal height = size.height();
    Facet::facet_transform_sizef(m_kind, width, height);
    return QSizeF(width, height);
}

QSize OutputTransform::map(const QSize &size) const
{
    int width = size.width();
    int height = size.height();
    Facet::facet_transform_size(m_kind, width, height);
    return QSize(width, height);
}

OutputTransform OutputTransform::combine(OutputTransform other) const
{
    return Facet::facet_transform_then(m_kind, other.m_kind);
}

QMatrix4x4 OutputTransform::toMatrix() const
{
    float axes[4];
    Facet::facet_transform_axes(m_kind, axes);
    QMatrix4x4 matrix(axes[0], axes[2], 0, 0,
                      axes[1], axes[3], 0, 0,
                      0, 0, 1, 0,
                      0, 0, 0, 1);
    matrix.optimize();
    return matrix;
}

Region OutputTransform::map(const Region &region, const QSize &bounds) const
{
    return RegionBridge::take(Facet::facet_transform_region(m_kind, RegionBridge::view(region), bounds.width(), bounds.height()), region, region);
}

LogicalOutput::LogicalOutput(BackendOutput *backendOutput)
    : m_backendOutput(backendOutput)
{
    QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);
    connect(backendOutput, &BackendOutput::blendingColorChanged, this, &LogicalOutput::blendingColorChanged);
    // Workspace will emit "changed" when all the properties have been updated
    connect(backendOutput, &BackendOutput::aboutToChange, this, &LogicalOutput::aboutToChange);
}

LogicalOutput::~LogicalOutput()
{
}

void LogicalOutput::ref()
{
    m_refCount++;
}

void LogicalOutput::unref()
{
    Q_ASSERT(m_refCount > 0);
    m_refCount--;
    if (m_refCount == 0) {
        delete this;
    }
}

Rect LogicalOutput::mapFromGlobal(const Rect &rect) const
{
    return rect.translated(-geometry().topLeft());
}

RectF LogicalOutput::mapFromGlobal(const RectF &rect) const
{
    return rect.translated(-geometry().topLeft());
}

RectF LogicalOutput::mapToGlobal(const RectF &rect) const
{
    return rect.translated(geometry().topLeft());
}

Region LogicalOutput::mapToGlobal(const Region &region) const
{
    return region.translated(geometry().topLeft());
}

QPointF LogicalOutput::mapToGlobal(const QPointF &pos) const
{
    return pos + geometry().topLeft();
}

QPointF LogicalOutput::mapFromGlobal(const QPointF &pos) const
{
    return pos - geometry().topLeft();
}

qreal LogicalOutput::scale() const
{
    return m_scale;
}

Rect LogicalOutput::geometry() const
{
    return m_geometry.rounded();
}

RectF LogicalOutput::geometryF() const
{
    return m_geometry;
}

QSize LogicalOutput::modeSize() const
{
    return m_modeSize;
}

QSize LogicalOutput::pixelSize() const
{
    return orientateSize(modeSize());
}

QSize LogicalOutput::orientateSize(const QSize &size) const
{
    switch (transform().kind()) {
    case OutputTransform::Rotate90:
    case OutputTransform::Rotate270:
    case OutputTransform::FlipX90:
    case OutputTransform::FlipX270:
        return size.transposed();
    default:
        return size;
    }
}

bool LogicalOutput::canResize() const
{
    return m_backendOutput->canResize();
}

void LogicalOutput::resize(const QSize &size)
{
    m_backendOutput->resize(size);
}

BackendOutput *LogicalOutput::backendOutput() const
{
    return m_backendOutput;
}

QString LogicalOutput::name() const
{
    return m_backendOutput->name();
}

QString LogicalOutput::description() const
{
    return m_description;
}

QString LogicalOutput::manufacturer() const
{
    return m_backendOutput->manufacturer();
}

QString LogicalOutput::model() const
{
    return m_backendOutput->model();
}

QString LogicalOutput::serialNumber() const
{
    return m_backendOutput->serialNumber();
}

QString LogicalOutput::uuid() const
{
    return m_backendOutput->uuid();
}

bool LogicalOutput::isPlaceholder() const
{
    return m_backendOutput->isPlaceholder();
}

QSize LogicalOutput::physicalSize() const
{
    return m_backendOutput->physicalSize();
}

const std::shared_ptr<ColorDescription> &LogicalOutput::blendingColor() const
{
    return m_backendOutput->blendingColor();
}

OutputTransform LogicalOutput::transform() const
{
    return m_transform;
}

bool LogicalOutput::isInternal() const
{
    return m_backendOutput->isInternal();
}

uint32_t LogicalOutput::refreshRate() const
{
    return m_backendOutput->refreshRate();
}

void LogicalOutput::setData(const QPoint logicalPosition, const QSize &modeSize,
                            uint32_t refreshRate, OutputTransform transform, double scale,
                            const QString &description)
{
    const RectF newGeometry(logicalPosition, transform.map(QSizeF(modeSize)) / scale);
    const bool geometryChange = m_geometry != newGeometry;
    const bool transformChange = m_transform != transform;
    const bool scaleChange = m_scale != scale;
    const bool modeChanged = m_modeSize != modeSize || m_refreshRate != refreshRate;
    const bool descriptionChange = m_description != description;
    m_modeSize = modeSize;
    m_refreshRate = refreshRate;
    m_geometry = newGeometry;
    m_transform = transform;
    m_scale = scale;
    m_description = description;
    if (descriptionChange) {
        Q_EMIT descriptionChanged();
    }
    if (modeChanged) {
        Q_EMIT currentModeChanged();
    }
    if (geometryChange) {
        Q_EMIT geometryChanged();
    }
    if (transformChange) {
        Q_EMIT transformChanged();
    }
    if (scaleChange) {
        Q_EMIT scaleChanged();
    }
}

void LogicalOutput::copyInfoFrom(BackendOutput *output)
{
    setData(output->position(), output->modeSize(), output->refreshRate(), output->transform(), output->scale(), output->description());
}

} // namespace KWin

#include "moc_output.cpp"
