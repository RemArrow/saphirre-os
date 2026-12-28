/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2016 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2021-2022 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once
#include "drm_logging.h"
#include "drm_pointer.h"
#include "facet/modeset.h"

#include <QByteArray>
#include <QList>
#include <QMap>

#include <xf86drmMode.h>

namespace KWin
{

class DrmObject;
class DrmPropertyList;

class DrmProperty
{
public:
    explicit DrmProperty(DrmObject *obj, const QByteArray &name, const QList<QByteArray> &enumNames = {});

    const QByteArray &name() const;
    DrmObject *drmObject() const;

    uint32_t propId() const;
    bool isImmutable() const;
    bool isBitmask() const;
    uint64_t value() const;
    drmModePropertyBlobRes *immutableBlob() const;
    uint64_t minValue() const;
    uint64_t maxValue() const;
    bool isValid() const;

    /**
     * Prints a warning and returns false if @p value is unacceptable for the property
     */
    void checkValueInRange(uint64_t value) const;

    void update(DrmPropertyList &propertyList);
    bool setPropertyLegacy(uint64_t value);

    QList<uint64_t> possibleEnumValues() const;

    /**
     * What decisions about the property need to know
     */
    Facet::Offer offer() const;
    /**
     * @returns the driver's value for one of our own, or 0 if it doesn't know that
     */
    uint64_t valueFor(uint64_t ours) const;

private:
    DrmObject *const m_obj;
    const QByteArray m_propName;
    const QList<QByteArray> m_enumNames;

    uint32_t m_propId = 0;
    // the last known value from the kernel
    uint64_t m_current = 0;
    DrmUniquePtr<drmModePropertyBlobRes> m_immutableBlob;

    uint64_t m_minValue = -1;
    uint64_t m_maxValue = -1;

    QList<uint64_t> m_enumValues;
    uint32_t m_flags = 0;

protected:
    Facet::PropertyNames m_names{}; // of our names for values, those that the driver knows
};

template<typename Enum>
class DrmEnumProperty : public DrmProperty
{
public:
    DrmEnumProperty(DrmObject *obj, const QByteArray &name, const QList<QByteArray> &enumNames)
        : DrmProperty(obj, name, enumNames)
    {
    }

    Enum enumValue() const
    {
        return enumForValue(value());
    }

    bool hasEnum(Enum value) const
    {
        return Facet::facet_property_has(m_names, uint64_t(value));
    }

    bool hasEnumForValue(uint64_t value) const
    {
        uint64_t ours;
        return Facet::facet_property_from_driver(m_names, value, ours);
    }

    Enum enumForValue(uint64_t value) const
    {
        uint64_t ours;
        return Enum(Facet::facet_property_from_driver(m_names, value, ours) ? ours : 0);
    }

    uint64_t valueForEnum(Enum enumValue) const
    {
        return valueFor(static_cast<uint64_t>(enumValue));
    }

    bool setEnumLegacy(Enum value)
    {
        if (hasEnum(value)) {
            return setPropertyLegacy(valueForEnum(value));
        } else {
            return false;
        }
    }
};

}
