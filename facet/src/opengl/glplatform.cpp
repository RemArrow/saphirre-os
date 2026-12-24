/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2010 Fredrik Höglund <fredrik@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "opengl/glplatform.h"
#include "facet/gpu.h"

namespace KWin
{

QString GLPlatform::driverToString(Driver driver)
{
    return QString::fromLatin1(driverToString8(driver));
}
QByteArray GLPlatform::driverToString8(Driver driver)
{
    const Facet::Text name = facet_gpu_driver_name(driver);
    return QByteArray(name.data, name.size);
}

QString GLPlatform::chipClassToString(ChipClass chipClass)
{
    return QString::fromLatin1(chipClassToString8(chipClass));
}
QByteArray GLPlatform::chipClassToString8(ChipClass chipClass)
{
    const Facet::Text name = facet_gpu_class_name(chipClass);
    return QByteArray(name.data, name.size);
}

GLPlatform::GLPlatform(QByteArrayView openglVersionString, QByteArrayView glslVersionString, QByteArrayView renderer, QByteArrayView vendor)
    : m_openglVersionString(openglVersionString)
    , m_glslVersionString(glslVersionString)
    , m_rendererString(renderer)
    , m_vendorString(vendor)
    , m_openglVersion(Version::parseString(openglVersionString))
    , m_glslVersion(Version::parseString(m_glslVersionString))
{
    const Facet::Gpu gpu = facet_gpu_detect(openglVersionString, renderer, vendor);
    m_driver = Driver(gpu.driver);
    m_chipClass = ChipClass(gpu.chipClass);
    m_mesaVersion = gpu.mesa;
    m_driverVersion = gpu.driverVersion;
    m_recommendedCompositor = CompositingType(gpu.compositor);
    m_looseBinding = gpu.looseBinding;
    m_virtualMachine = gpu.virtualMachine;
    m_preferBufferSubData = gpu.preferBufferSubData;
}

GLPlatform::~GLPlatform()
{
}

Version GLPlatform::glVersion() const
{
    return m_openglVersion;
}

Version GLPlatform::glslVersion() const
{
    return m_glslVersion;
}

Version GLPlatform::mesaVersion() const
{
    return m_mesaVersion;
}

Version GLPlatform::driverVersion() const
{
    if (isMesaDriver()) {
        return mesaVersion();
    }

    return m_driverVersion;
}

Driver GLPlatform::driver() const
{
    return m_driver;
}

ChipClass GLPlatform::chipClass() const
{
    return m_chipClass;
}

bool GLPlatform::isMesaDriver() const
{
    return mesaVersion().isValid();
}

bool GLPlatform::isRadeon() const
{
    return m_chipClass >= R100 && m_chipClass <= UnknownRadeon;
}

bool GLPlatform::isNvidia() const
{
    return m_chipClass >= NV10 && m_chipClass <= UnknownNVidia;
}

bool GLPlatform::isIntel() const
{
    return m_chipClass >= I8XX && m_chipClass <= UnknownIntel;
}

bool GLPlatform::isVirtualBox() const
{
    return m_driver == Driver_VirtualBox;
}

bool GLPlatform::isVMware() const
{
    return m_driver == Driver_VMware;
}

bool GLPlatform::isVirgl() const
{
    return m_driver == Driver_Virgl;
}

bool GLPlatform::isAdreno() const
{
    return m_chipClass >= Adreno1XX && m_chipClass <= UnknownAdreno;
}

bool GLPlatform::isPanfrost() const
{
    return m_chipClass >= MaliT7XX && m_chipClass <= UnknownPanfrost;
}

bool GLPlatform::isLima() const
{
    return m_chipClass >= Mali400 && m_chipClass <= UnknownLima;
}

bool GLPlatform::isVideoCore4() const
{
    return m_chipClass >= VC4_2_1 && m_chipClass <= UnknownVideoCore4;
}

bool GLPlatform::isVideoCore3D() const
{
    return m_chipClass >= V3D_4_2 && m_chipClass <= UnknownVideoCore3D;
}

QByteArrayView GLPlatform::glRendererString() const
{
    return m_rendererString;
}

QByteArrayView GLPlatform::glVendorString() const
{
    return m_vendorString;
}

QByteArrayView GLPlatform::glVersionString() const
{
    return m_openglVersionString;
}

QByteArrayView GLPlatform::glShadingLanguageVersionString() const
{
    return m_glslVersionString;
}

bool GLPlatform::isLooseBinding() const
{
    return m_looseBinding;
}

bool GLPlatform::isVirtualMachine() const
{
    return m_virtualMachine;
}

CompositingType GLPlatform::recommendedCompositor() const
{
    return m_recommendedCompositor;
}

bool GLPlatform::preferBufferSubData() const
{
    return m_preferBufferSubData;
}

} // namespace KWin
