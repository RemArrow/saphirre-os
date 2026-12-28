/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2015 Martin Flöser <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2019 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "edid.h"

#include "config-kwin.h"

#include "common.h"
#include "envvar.h"
#include "facet/edid.h"

#include <QFile>
#include <QStandardPaths>

#include <KLocalizedString>
#include <QCryptographicHash>

namespace KWin
{

template<size_t Room>
static QByteArray copy(const Facet::ShortText<Room> &text)
{
    return QByteArray(text.bytes, text.length);
}

static QByteArray findVendor(const Facet::ShortText<3> &code)
{
    QFile file(QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("hwdata/pnp.ids")));
    if (!file.exists() || !file.open(QIODevice::ReadOnly)) {
        return {};
    }
    const QByteArray list = file.readAll();
    size_t start;
    const size_t length = Facet::facet_edid_vendor(list.constData(), list.size(), code.bytes, start);
    return list.mid(start, length);
}

static std::optional<Colorimetry> readGamut(const Facet::ClaimedGamut &gamut, const char *name)
{
    const auto &[red, green, blue, white] = gamut.colors;
    switch (gamut.kind) {
    case Facet::ClaimedGamut::Kind::Unknown:
        break;
    case Facet::ClaimedGamut::Kind::Real:
        return Colorimetry{red, green, blue, white};
    case Facet::ClaimedGamut::Kind::Impossible:
        qCWarning(KWIN_CORE) << name << red << green << blue << white << "is invalid";
        break;
    }
    return std::nullopt;
}

Edid::Edid()
{
}

Edid::Edid(const void *data, uint32_t size)
    : Edid(QByteArrayView(reinterpret_cast<const uint8_t *>(data), size))
{
}

Edid::Edid(QByteArrayView data, std::optional<QByteArrayView> identifierOverride)
    : Edid(data)
{
    if (identifierOverride.has_value()) {
        m_identifier = identifierOverride->toByteArray();
    }
}

static const std::optional<bool> s_forceHdrSupport = environmentVariableBoolValue("KWIN_FORCE_ASSUME_HDR_SUPPORT");

Edid::Edid(QByteArrayView data)
{
    m_raw = QByteArray(data.data(), data.size());
    if (m_raw.isEmpty()) {
        return;
    }

    QCryptographicHash hash(QCryptographicHash::Md5);
    hash.addData(m_raw);
    m_hash = QString::fromLatin1(hash.result().toHex());

    Facet::EdidFacts facts;
    if (!Facet::facet_edid_read(reinterpret_cast<const uint8_t *>(data.data()), data.size(), facts)) {
        qCWarning(KWIN_CORE, "parsing edid failed");
        return;
    }

    m_physicalSize = QSize(facts.size[0], facts.size[1]);
    m_eisaId = copy(facts.maker);
    m_pnpId = copy(facts.code);
    m_monitorName = copy(facts.name);
    m_serialNumber = copy(facts.serial);
    m_vendor = findVendor(facts.code);
    m_identifier = copy(facts.identifier);

    m_defaultColorimetry = readGamut(facts.defaultGamut, "EDID default colorimetry");
    m_nativeColorimetry = readGamut(facts.gamut, "EDID colorimetry");
    if (!m_nativeColorimetry) {
        m_nativeColorimetry = m_defaultColorimetry;
    }
    m_hdrMetadata = HDRMetadata{
        .desiredContentMinLuminance = facts.darkest,
        .desiredContentMaxLuminance = facts.brightest > 0 ? std::make_optional(facts.brightest) : std::nullopt,
        .desiredMaxFrameAverageLuminance = facts.average > 0 ? std::make_optional(facts.average) : std::nullopt,
        .supportsPQ = s_forceHdrSupport.value_or(facts.pq),
        .supportsBT2020 = s_forceHdrSupport.value_or(facts.bt2020),
    };
    if (facts.slowest) {
        m_minVrrRefreshRateHz = facts.slowest;
    }
    if (facts.hasNative) {
        m_nativeResolution = QSize(facts.native[0], facts.native[1]);
    }

    m_isValid = true;
}

std::optional<QSize> Edid::likelyNativeResolution() const
{
    return m_nativeResolution;
}

bool Edid::isValid() const
{
    return m_isValid;
}

QSize Edid::physicalSize() const
{
    return m_physicalSize;
}

QByteArray Edid::eisaId() const
{
    return m_eisaId;
}

QByteArray Edid::monitorName() const
{
    return m_monitorName;
}

QByteArray Edid::serialNumber() const
{
    return m_serialNumber;
}

QByteArray Edid::vendor() const
{
    return m_vendor;
}

QByteArray Edid::raw() const
{
    return m_raw;
}

QString Edid::manufacturerString() const
{
    QString manufacturer;
    if (!m_vendor.isEmpty()) {
        manufacturer = QString::fromLatin1(m_vendor);
    } else if (!m_eisaId.isEmpty()) {
        manufacturer = QString::fromLatin1(m_eisaId);
    }
    return manufacturer;
}

QString Edid::nameString() const
{
    if (!m_monitorName.isEmpty()) {
        return QString::fromLatin1(m_monitorName).trimmed();
    } else if (!m_serialNumber.isEmpty()) {
        return QString::fromLatin1(m_serialNumber).trimmed();
    } else {
        return i18n("unknown");
    }
}

QString Edid::hash() const
{
    return m_hash;
}

std::optional<Colorimetry> Edid::defaultColorimetry() const
{
    return m_defaultColorimetry;
}

std::optional<Colorimetry> Edid::nativeColorimetry() const
{
    return m_nativeColorimetry;
}

double Edid::desiredMinLuminance() const
{
    return m_hdrMetadata ? m_hdrMetadata->desiredContentMinLuminance : 0;
}

std::optional<double> Edid::desiredMaxFrameAverageLuminance() const
{
    return m_hdrMetadata ? m_hdrMetadata->desiredMaxFrameAverageLuminance : std::nullopt;
}

std::optional<double> Edid::desiredMaxLuminance() const
{
    return m_hdrMetadata ? m_hdrMetadata->desiredContentMaxLuminance : std::nullopt;
}

bool Edid::supportsPQ() const
{
    return m_hdrMetadata && m_hdrMetadata->supportsPQ;
}

bool Edid::supportsBT2020() const
{
    return m_hdrMetadata && m_hdrMetadata->supportsBT2020;
}

QByteArray Edid::identifier() const
{
    return m_identifier;
}

QByteArray Edid::pnpId() const
{
    return m_pnpId;
}

std::optional<uint32_t> Edid::minVrrRefreshRateHz() const
{
    return m_minVrrRefreshRateHz;
}

} // namespace KWin
