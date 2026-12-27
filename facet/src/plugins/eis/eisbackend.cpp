/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "eisbackend.h"

#include "config-eis.h"
#include "eiscontext.h"
#include "eisdevice.h"
#include "eisseat.h"
#include "libeis_logging.h"

#include "input.h"
#include "keyboard_input.h"
#include "keyboard_layout.h"
#include "main_wayland.h"
#include "xkb.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QFlags>
#include <QSocketNotifier>

#include <libeis.h>

#include <fcntl.h>
#include <unistd.h>

#include <ranges>

namespace KWin
{

#define typeName(T)                                       \
    [] {                                                  \
        static_assert(                                    \
            requires { typename T; }, "T is not a type"); \
        return #T;                                        \
    }()

EisBackend::EisBackend(QObject *parent)
    : KWin::InputBackend(parent)
    , m_serviceWatcher(new QDBusServiceWatcher(this))
{
#if KWIN_BUILD_X11
    // Unfortunately there is no way to pass a connected socket fd to libei like WAYLAND_SOCKET
    // in libwayland so we are resorting to this hack
    // https://gitlab.freedesktop.org/libinput/libei/-/issues/63
    m_xWaylandContext = std::make_unique<XWaylandEisContext>(this);
    FileDescriptor fd(open(m_xWaylandContext->socketName.constData(), O_PATH | O_CLOEXEC));
    unlink(m_xWaylandContext->socketName.constData());
    if (QByteArray(kwinApp()->metaObject()->className()) == typeName(KWin::ApplicationWayland)) {
        auto appWayland = static_cast<ApplicationWayland *>(kwinApp());
        appWayland->addExtraXWaylandEnvironmentVariable(QStringLiteral("LIBEI_SOCKET"), QStringLiteral("/proc/self/fd/%1").arg(fd.get()));
        appWayland->passFdToXwayland(std::move(fd));
    }
#endif

    m_serviceWatcher->setConnection(QDBusConnection::sessionBus());
    m_serviceWatcher->setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
    connect(m_serviceWatcher, &QDBusServiceWatcher::serviceUnregistered, this, [this](const QString &service) {
        std::erase_if(m_contexts, [&service](const std::unique_ptr<DbusEisContext> &context) {
            return context->dbusService == service;
        });
        m_serviceWatcher->removeWatchedService(service);
    });
}

EisBackend::~EisBackend()
{
}

void EisBackend::initialize()
{
    m_keymapFile = currentKeymap("eis keymap");
    connect(input()->keyboard()->keyboardLayout(), &KeyboardLayout::layoutsReconfigured, this, [this] {
        m_keymapFile = currentKeymap("eis keymap");
        for (const auto &context : m_contexts) {
            context->updateKeymap();
        }
    });
    connect(input()->keyboard()->xkb(), &Xkb::modifierStateChanged, this, [this] {
        const auto &modifierState = input()->keyboard()->xkb()->modifierState();
        const uint32_t currentGroup = input()->keyboard()->xkb()->currentLayout();
        for (const auto &context : m_contexts) {
            context->forwardModifiers(modifierState.depressed, modifierState.latched, modifierState.locked, currentGroup);
        }
    });

    QDBusConnection::sessionBus().registerObject("/org/kde/KWin/EIS/RemoteDesktop", "org.kde.KWin.EIS.RemoteDesktop", this, QDBusConnection::ExportAllInvokables);
}

void EisBackend::updateScreens()
{
    for (const auto &context : m_contexts) {
        context->updateScreens();
    }
}

QDBusUnixFileDescriptor EisBackend::connectToEIS(const int &capabilities, int &cookie)
{
    const QString dbusService = message().service();
    static int s_cookie = 0;
    cookie = ++s_cookie;
    m_contexts.push_back(std::make_unique<DbusEisContext>(this, allowedCapabilities(capabilities, EIS_HAVE_16), cookie, dbusService));
    m_serviceWatcher->addWatchedService(dbusService);
    return QDBusUnixFileDescriptor(m_contexts.back()->addClient());
}

void EisBackend::disconnect(int cookie)
{
    auto it = std::ranges::find(m_contexts, cookie, [](const std::unique_ptr<DbusEisContext> &context) {
        return context->cookie;
    });
    if (it != std::ranges::end(m_contexts)) {
        m_contexts.erase(it);
    }
}

eis_device *EisBackend::createDevice(eis_seat *seat, uint32_t kind)
{
    return newDevice(seat, "eis", Facet::facet_remote_kinds()[kind], m_keymapFile, true);
}

}
