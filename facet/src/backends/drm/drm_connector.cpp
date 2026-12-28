/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2016 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_connector.h"
#include "drm_commit.h"
#include "drm_crtc.h"
#include "drm_gpu.h"
#include "drm_logging.h"
#include "drm_output.h"
#include "drm_pipeline.h"
#include "drm_pointer.h"
#include "facet/modes.h"

#include <cerrno>
#include <cstring>
#include <ranges>
#include <span>
#include <vector>

namespace KWin
{

DrmConnectorMode::DrmConnectorMode(DrmConnector *connector, drmModeModeInfo nativeMode)
    : OutputMode(OutputModeline(CvtModeline{
                                    .clock = nativeMode.clock,
                                    .hdisplay = nativeMode.hdisplay,
                                    .hsyncStart = nativeMode.hsync_start,
                                    .hsyncEnd = nativeMode.hsync_end,
                                    .htotal = nativeMode.htotal,
                                    .hskew = nativeMode.hskew,
                                    .vdisplay = nativeMode.vdisplay,
                                    .vsyncStart = nativeMode.vsync_start,
                                    .vsyncEnd = nativeMode.vsync_end,
                                    .vtotal = nativeMode.vtotal,
                                    .vscan = nativeMode.vscan,
                                    .flags = nativeMode.flags,
                                },
                                nativeMode.type & DRM_MODE_TYPE_PREFERRED ? OutputModeline::Flag::Preferred : OutputModeline::Flags{}))
    , m_connector(connector)
    , m_nativeMode(nativeMode)
{
}

DrmConnectorMode::DrmConnectorMode(DrmConnector *connector, const OutputModeline &modeline)
    : OutputMode(modeline)
    , m_connector(connector)
{
    auto cvt = modeline.cvt();
    if (!cvt) {
        cvt = CvtModeline::generate(modeline.size(), modeline.refreshRate());
    }

    m_nativeMode = {
        .clock = cvt->clock,
        .hdisplay = cvt->hdisplay,
        .hsync_start = cvt->hsyncStart,
        .hsync_end = cvt->hsyncEnd,
        .htotal = cvt->htotal,
        .vdisplay = cvt->vdisplay,
        .vsync_start = cvt->vsyncStart,
        .vsync_end = cvt->vsyncEnd,
        .vtotal = cvt->vtotal,
        .vscan = cvt->vscan,
        .vrefresh = uint32_t(std::round(cvt->refreshRate() / 1000.0)),
        .flags = cvt->flags,
        .type = DRM_MODE_TYPE_USERDEF,
    };

    const auto size = cvt->size();
    sprintf(m_nativeMode.name, "%dx%d@%d", size.width(), size.height(), m_nativeMode.vrefresh);
}

std::shared_ptr<DrmBlob> DrmConnectorMode::blob()
{
    if (!m_blob) {
        m_blob = DrmBlob::create(m_connector->gpu(), &m_nativeMode, sizeof(m_nativeMode));
    }
    return m_blob;
}

std::chrono::nanoseconds DrmConnectorMode::vblankTime() const
{
    return std::chrono::nanoseconds(Facet::facet_modes_vblank(m_nativeMode));
}

drmModeModeInfo *DrmConnectorMode::nativeMode()
{
    return &m_nativeMode;
}

bool DrmConnectorMode::operator==(const DrmConnectorMode &otherMode) const
{
    return Facet::facet_modes_same(m_nativeMode, otherMode.m_nativeMode);
}

bool DrmConnectorMode::operator==(const drmModeModeInfo &otherMode) const
{
    return Facet::facet_modes_same(m_nativeMode, otherMode);
}

DrmConnector::DrmConnector(DrmGpu *gpu, uint32_t connectorId)
    : DrmObject(gpu, connectorId, DRM_MODE_OBJECT_CONNECTOR)
    , crtcId(this, QByteArrayLiteral("CRTC_ID"))
    , nonDesktop(this, QByteArrayLiteral("non-desktop"))
    , dpms(this, QByteArrayLiteral("DPMS"))
    , edidProp(this, QByteArrayLiteral("EDID"))
    , overscan(this, QByteArrayLiteral("overscan"))
    , vrrCapable(this, QByteArrayLiteral("vrr_capable"))
    , underscan(this, QByteArrayLiteral("underscan"), {
                                                          QByteArrayLiteral("off"),
                                                          QByteArrayLiteral("on"),
                                                          QByteArrayLiteral("auto"),
                                                      })
    , underscanVBorder(this, QByteArrayLiteral("underscan vborder"))
    , underscanHBorder(this, QByteArrayLiteral("underscan hborder"))
    , broadcastRGB(this, QByteArrayLiteral("Broadcast RGB"), {
                                                                 QByteArrayLiteral("Automatic"),
                                                                 QByteArrayLiteral("Full"),
                                                                 QByteArrayLiteral("Limited 16:235"),
                                                             })
    , maxBpc(this, QByteArrayLiteral("max bpc"))
    , linkStatus(this, QByteArrayLiteral("link-status"), {
                                                             QByteArrayLiteral("Good"),
                                                             QByteArrayLiteral("Bad"),
                                                         })
    , contentType(this, QByteArrayLiteral("content type"), {
                                                               QByteArrayLiteral("No Data"),
                                                               QByteArrayLiteral("Graphics"),
                                                               QByteArrayLiteral("Photo"),
                                                               QByteArrayLiteral("Cinema"),
                                                               QByteArrayLiteral("Game"),
                                                           })
    , panelOrientation(this, QByteArrayLiteral("panel orientation"), {
                                                                         QByteArrayLiteral("Normal"),
                                                                         QByteArrayLiteral("Upside Down"),
                                                                         QByteArrayLiteral("Left Side Up"),
                                                                         QByteArrayLiteral("Right Side Up"),
                                                                     })
    , hdrMetadata(this, QByteArrayLiteral("HDR_OUTPUT_METADATA"))
    , scalingMode(this, QByteArrayLiteral("scaling mode"), {
                                                               QByteArrayLiteral("None"),
                                                               QByteArrayLiteral("Full"),
                                                               QByteArrayLiteral("Center"),
                                                               QByteArrayLiteral("Full aspect"),
                                                           })
    , colorspace(this, QByteArrayLiteral("Colorspace"), {
                                                            QByteArrayLiteral("Default"),
                                                            QByteArrayLiteral("BT709_YCC"),
                                                            QByteArrayLiteral("opRGB"),
                                                            QByteArrayLiteral("BT2020_RGB"),
                                                            QByteArrayLiteral("BT2020_YCC"),
                                                        })
    , path(this, QByteArrayLiteral("PATH"))
    , abmLevel(this, QByteArrayLiteral("adaptive backlight modulation"), {
                                                                             QByteArrayLiteral("sysfs"),
                                                                             QByteArrayLiteral("off"),
                                                                             QByteArrayLiteral("min"),
                                                                             QByteArrayLiteral("bias min"),
                                                                             QByteArrayLiteral("bias max"),
                                                                             QByteArrayLiteral("max"),
                                                                         })
{
}

bool DrmConnector::init()
{
    if (!updateProperties()) {
        return false;
    }

    m_possibleCrtcs = drmModeConnectorGetPossibleCrtcs(gpu()->fd(), m_conn.get());

    return true;
}

bool DrmConnector::isConnected() const
{
    return !m_driverModes.empty() && m_conn && m_conn->connection == DRM_MODE_CONNECTED;
}

QString DrmConnector::connectorName() const
{
    const char *connectorName = drmModeGetConnectorTypeName(m_conn->connector_type);
    if (!connectorName) {
        connectorName = "Unknown";
    }
    return QStringLiteral("%1-%2").arg(connectorName).arg(m_conn->connector_type_id);
}

QString DrmConnector::modelName() const
{
    if (m_edid.monitorName().isEmpty() && m_edid.serialNumber().isEmpty()) {
        return connectorName(); // just use the connector name
    }
    if (m_edid.serialNumber().isEmpty()) {
        return connectorName() + QLatin1Char('-') + m_edid.nameString();
    } else {
        return m_edid.nameString();
    }
}

bool DrmConnector::isInternal() const
{
    return m_conn->connector_type == DRM_MODE_CONNECTOR_LVDS || m_conn->connector_type == DRM_MODE_CONNECTOR_eDP
        || m_conn->connector_type == DRM_MODE_CONNECTOR_DSI;
}

QSize DrmConnector::physicalSize() const
{
    return m_physicalSize;
}

QByteArray DrmConnector::mstPath() const
{
    return m_mstPath;
}

QList<std::shared_ptr<DrmConnectorMode>> DrmConnector::modes() const
{
    return m_modes;
}

BackendOutput::SubPixel DrmConnector::subpixel() const
{
    return BackendOutput::SubPixel(Facet::facet_panel_subpixel(m_conn->subpixel));
}

bool DrmConnector::updateProperties()
{
    if (auto connector = drmModeGetConnector(gpu()->fd(), id())) {
        m_conn.reset(connector);
    } else {
        qCWarning(KWIN_DRM) << "drmModeGetConnector() failed:" << strerror(errno);
    }

    if (!m_conn) {
        return false;
    }
    DrmPropertyList props = queryProperties();
    crtcId.update(props);
    nonDesktop.update(props);
    dpms.update(props);
    edidProp.update(props);
    overscan.update(props);
    vrrCapable.update(props);
    underscan.update(props);
    underscanVBorder.update(props);
    underscanHBorder.update(props);
    broadcastRGB.update(props);
    maxBpc.update(props);
    linkStatus.update(props);
    contentType.update(props);
    panelOrientation.update(props);
    hdrMetadata.update(props);
    scalingMode.update(props);
    colorspace.update(props);
    path.update(props);
    abmLevel.update(props);

    if (gpu()->atomicModeSetting() && !crtcId.isValid()) {
        qCWarning(KWIN_DRM) << "Failed to update the basic connector properties (CRTC_ID)";
        return false;
    }

    // parse edid
    const QByteArray oldEdid = m_edid.isValid() ? m_edid.raw() : QByteArray();
    if (edidProp.immutableBlob()) {
        m_edid = Edid(edidProp.immutableBlob()->data, edidProp.immutableBlob()->length);
        if (!m_edid.isValid()) {
            qCWarning(KWIN_DRM) << "Couldn't parse EDID for connector" << this;
        }
    } else {
        m_edid = Edid{};
        if (m_conn->connection == DRM_MODE_CONNECTED) {
            qCWarning(KWIN_DRM) << "Could not find edid for connector" << this;
        }
    }

    // check the physical size
    if (m_edid.physicalSize().isEmpty()) {
        m_physicalSize = QSize(m_conn->mmWidth, m_conn->mmHeight);
    } else {
        m_physicalSize = m_edid.physicalSize();
    }

    // update modes
    const std::span modes(m_conn->modes, m_conn->count_modes);
    const bool isAnother = !oldEdid.isEmpty() && m_edid.isValid() && m_edid.raw() != oldEdid;
    const bool equal = std::ranges::equal(std::as_const(m_driverModes), modes, [](const auto &mode, const drmModeModeInfo &info) {
        return *mode == info;
    });
    if (m_conn->connection != DRM_MODE_CONNECTED || (modes.empty() && isAnother)) {
        // The next display may be another one, and can be there before its modes are. If the same one has none for a moment,
        // it keeps the old ones.
        m_driverModes.clear();
        m_modes.clear();
    } else if (!equal && !modes.empty()) {
        // reload modes
        m_driverModes.clear();
        std::vector<size_t> chosen(modes.size());
        chosen.resize(Facet::facet_modes_usable(modes.data(), modes.size(), chosen.data()));
        for (const size_t number : chosen) {
            m_driverModes.append(std::make_shared<DrmConnectorMode>(this, modes[number]));
        }
        m_modes.clear();
        m_modes.append(m_driverModes);
        // only generate common modes on internal panels, where we can be certain they will work.
        // For external displays, users can manually add custom modes to get the same result.
        if (scalingMode.isValid() && scalingMode.hasEnum(ScalingMode::Full_Aspect) && isInternal()) {
            m_modes.append(generateCommonModes());
        }
    }

    m_mstPath.clear();
    if (auto blob = path.immutableBlob()) {
        QByteArray value = QByteArray(static_cast<const char *>(blob->data), blob->length);
        if (value.startsWith("mst:")) {
            // for backwards compatibility reasons the string also contains the drm connector id
            // remove that to get a more stable identifier
            const ssize_t firstHyphen = value.indexOf('-');
            if (firstHyphen > 0) {
                m_mstPath = value.mid(firstHyphen);
            } else {
                qCWarning(KWIN_DRM) << "Unexpected format in path property:" << value;
            }
        } else {
            qCWarning(KWIN_DRM) << "Unknown path type detected:" << value;
        }
    }

    return true;
}

uint32_t DrmConnector::possibleCrtcs() const
{
    return m_possibleCrtcs;
}

bool DrmConnector::isNonDesktop() const
{
    return nonDesktop.isValid() && nonDesktop.value() == 1;
}

const Edid *DrmConnector::edid() const
{
    return &m_edid;
}

void DrmConnector::disable(DrmAtomicCommit *commit)
{
    commit->addProperty(crtcId, 0);
}

QList<std::shared_ptr<DrmConnectorMode>> DrmConnector::generateCommonModes()
{
    const auto describe = [](const auto &mode) {
        return Facet::ModeSize{mode->size().width(), mode->size().height(), mode->refreshRate()};
    };
    const auto sizes = std::as_const(m_driverModes) | std::views::transform(describe) | std::ranges::to<std::vector>();
    Facet::ModeSize wanted[30]{};
    const size_t count = Facet::facet_modes_common(sizes.data(), sizes.size(), wanted);
    QList<std::shared_ptr<DrmConnectorMode>> ret;
    for (const auto &[width, height, refresh] : std::span(wanted, count)) {
        const auto mode = generateMode(OutputModeline(CvtModeline::generate(QSize(width, height), refresh), OutputModeline::Flag::Generated));
        if (!Facet::facet_modes_has(sizes.data(), sizes.size(), describe(mode))) {
            ret.push_back(mode);
        }
    }
    return ret;
}

std::shared_ptr<DrmConnectorMode> DrmConnector::generateMode(const OutputModeline &modeline)
{
    return std::make_shared<DrmConnectorMode>(this, modeline);
}

QDebug &operator<<(QDebug &s, const KWin::DrmConnector *obj)
{
    QDebugStateSaver saver(s);
    if (obj) {
        QString connState = QStringLiteral("Disconnected");
        if (!obj->m_conn || obj->m_conn->connection == DRM_MODE_UNKNOWNCONNECTION) {
            connState = QStringLiteral("Unknown Connection");
        } else if (obj->m_conn->connection == DRM_MODE_CONNECTED) {
            connState = QStringLiteral("Connected");
        }

        s.nospace() << "DrmConnector(id=" << obj->id() << ", gpu=" << obj->gpu() << ", name=" << obj->connectorName() << ", connection=" << connState << ", countMode=" << (obj->m_conn ? obj->m_conn->count_modes : 0)
                    << ')';
    } else {
        s << "DrmConnector(0x0)";
    }
    return s;
}

OutputTransform DrmConnector::toKWinTransform(PanelOrientation orientation)
{
    return OutputTransform::Kind(Facet::facet_panel_orientation(uint32_t(orientation)));
}

}
