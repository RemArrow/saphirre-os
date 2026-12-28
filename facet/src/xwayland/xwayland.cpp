/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2019 Roman Gilg <subdiff@gmail.com>
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "xwayland.h"

#include "config-kwin.h"

#include "databridge.h"
#include "dnd.h"
#include "facet/bridge.h"
#include "window.h"
#include "xwaylandlauncher.h"
#include "xwldrophandler.h"

#include "atoms.h"
#include "core/backendoutput.h"
#include "keyboard_input.h"
#include "main_wayland.h"
#include "utils/common.h"
#include "utils/xcbutils.h"
#include "wayland/display.h"
#include "wayland_server.h"
#include "waylandwindow.h"
#include "workspace.h"
#include "x11eventfilter.h"
#include "xkb.h"
#include "xwayland_logging.h"

#include <wayland/keyboard.h>
#include <wayland/pointer.h>
#include <wayland/seat.h>
#include <wayland/surface.h>

#include <QAbstractEventDispatcher>
#include <QDir>
#include <QSocketNotifier>

#include <input_event.h>

namespace KWin
{
namespace Xwl
{

class XrandrEventFilter : public X11EventFilter
{
public:
    explicit XrandrEventFilter(Xwayland *backend)
        : X11EventFilter(Xcb::Extensions::self()->randrNotifyEvent())
        , m_backend(backend)
    {
    }

    bool event(xcb_generic_event_t *event) override
    {
        m_backend->updatePrimary();
        return false;
    }

private:
    Xwayland *const m_backend;
};

class XwaylandInputFilter : public QObject, public KWin::InputEventFilter
{
public:
    XwaylandInputFilter()
        : KWin::InputEventFilter(InputFilterOrder::XWayland)
    {
        connect(waylandServer()->seat(), &SeatInterface::focusedKeyboardSurfaceAboutToChange, this, [this](SurfaceInterface *newSurface) {
            if (isFromX(newSurface)) {
                // Since this is in the filter chain some key events may have been filtered out
                // This loop makes sure all key press events are reset before we switch back to the
                // Xwayland client and the state is correctly restored.
                Facet::facet_hearing_stop(*m_hearing, [](uint32_t scanCode) {
                    waylandServer()->seat()->keyboard()->sendKey(scanCode, KeyboardKeyState::Released, waylandServer()->xWaylandConnection(), waylandServer()->display()->nextSerial());
                });
            }
        });
    }

    void setMode(XwaylandEavesdropsMode mode, bool eavesdropsMouse)
    {
        Facet::facet_hearing_choose(*m_hearing, mode, eavesdropsMouse);
    }

    bool keyboardKey(KWin::KeyboardKeyEvent *event) override
    {
        ClientConnection *client = waylandServer()->xWaylandConnection();
        auto keyboard = waylandServer()->seat()->keyboard();
        if (!client || !keyboard || event->state == KeyboardKeyState::Repeated
            || !Facet::facet_hearing_key(*m_hearing, event->state == KeyboardKeyState::Pressed, event->nativeScanCode, event->key, event->modifiers.toInt(), isFromX(keyboard->focusedSurface()))) {
            return false;
        }
        keyboard->sendKey(event->nativeScanCode, event->state, client, event->serial);

        auto xkb = input()->keyboard()->xkb();
        const auto held = xkb->modifierState();
        const uint32_t modifiers[] = {held.depressed, held.latched, held.locked, xkb->currentLayout()};
        if (Facet::facet_hearing_modifiers(*m_hearing, modifiers)) {
            keyboard->sendModifiers(modifiers[0], modifiers[1], modifiers[2], modifiers[3], client);
        }
        return false;
    }

    bool pointerButton(KWin::PointerButtonEvent *event) override
    {
        ClientConnection *client = waylandServer()->xWaylandConnection();
        auto pointer = waylandServer()->seat()->pointer();
        if (client && Facet::facet_hearing_button(*m_hearing, event->button) && !isFromX(pointer->focusedSurface())) {
            pointer->sendButton(event->nativeButton, event->state, client);
        }
        return false;
    }

private:
    static bool isFromX(SurfaceInterface *surface)
    {
        return surface && surface->client() == waylandServer()->xWaylandConnection();
    }

    const std::unique_ptr<Facet::Hearing, decltype(&Facet::facet_hearing_free)> m_hearing{Facet::facet_hearing_new(), Facet::facet_hearing_free};
};

Xwayland::Xwayland(Application *app)
    : m_app(app)
    , m_launcher(std::make_unique<XwaylandLauncher>())
{
    connect(m_launcher.get(), &XwaylandLauncher::ready, this, &Xwayland::handleXwaylandReady);
    connect(m_launcher.get(), &XwaylandLauncher::finished, this, &Xwayland::handleXwaylandFinished);
    connect(m_launcher.get(), &XwaylandLauncher::errorOccurred, this, &Xwayland::errorOccurred);
}

Xwayland::~Xwayland()
{
    m_launcher->stop();
}

void Xwayland::init()
{
    m_launcher->enable();

    auto env = m_app->processStartupEnvironment();
    env.insert(QStringLiteral("DISPLAY"), m_launcher->displayName());
    env.insert(QStringLiteral("XAUTHORITY"), m_launcher->xauthority());
    qputenv("DISPLAY", m_launcher->displayName().toLatin1());
    qputenv("XAUTHORITY", m_launcher->xauthority().toLatin1());
    m_app->setProcessStartupEnvironment(env);
}

XwaylandLauncher *Xwayland::xwaylandLauncher() const
{
    return m_launcher.get();
}

void Xwayland::dispatchEvents(DispatchEventsMode mode)
{
    xcb_connection_t *connection = kwinApp()->x11Connection();
    if (!connection) {
        qCWarning(KWIN_XWL, "Attempting to dispatch X11 events with no connection");
        return;
    }

    const int connectionError = xcb_connection_has_error(connection);
    if (connectionError) {
        qCWarning(KWIN_XWL, "The X11 connection broke (error %d)", connectionError);
        m_launcher->handleBrokenConnection();
        return;
    }

    auto pollEventFunc = mode == DispatchEventsMode::Poll ? xcb_poll_for_event : xcb_poll_for_queued_event;

    while (xcb_generic_event_t *event = pollEventFunc(connection)) {
        if (!m_dataBridge->dispatchEvent(event)) {
            kwinApp()->dispatchEvent(event);
        }
        free(event);
    }

    xcb_flush(connection);
}

void Xwayland::installSocketNotifier()
{
    const int fileDescriptor = xcb_get_file_descriptor(kwinApp()->x11Connection());

    m_socketNotifier = std::make_unique<QSocketNotifier>(fileDescriptor, QSocketNotifier::Read);
    connect(m_socketNotifier.get(), &QSocketNotifier::activated, this, [this]() {
        dispatchEvents(DispatchEventsMode::Poll);
    });

    QAbstractEventDispatcher *dispatcher = QCoreApplication::eventDispatcher();
    connect(dispatcher, &QAbstractEventDispatcher::aboutToBlock, this, [this]() {
        dispatchEvents(DispatchEventsMode::EventQueue);
    });
    connect(dispatcher, &QAbstractEventDispatcher::awake, this, [this]() {
        dispatchEvents(DispatchEventsMode::EventQueue);
    });
}

void Xwayland::uninstallSocketNotifier()
{
    QAbstractEventDispatcher *dispatcher = QCoreApplication::eventDispatcher();
    disconnect(dispatcher, nullptr, this, nullptr);

    m_socketNotifier.reset();
}

void Xwayland::handleXwaylandFinished()
{
    disconnect(workspace(), &Workspace::outputOrderChanged, this, &Xwayland::updatePrimary);

    m_xrandrEventsFilter.reset();

    // If Xwayland has crashed, we must deactivate the socket notifier and ensure that no X11
    // events will be dispatched before blocking; otherwise we will simply hang...
    uninstallSocketNotifier();

    m_dataBridge.reset();

    m_inputFilter.reset();
    disconnect(options, &Options::xwaylandEavesdropsChanged, this, &Xwayland::refreshEavesdropping);
    disconnect(options, &Options::xwaylandEavesdropsMouseChanged, this, &Xwayland::refreshEavesdropping);

    destroyX11Connection();
}

void Xwayland::handleXwaylandReady()
{
    if (!createX11Connection()) {
        Q_EMIT errorOccurred();
        return;
    }

    qCInfo(KWIN_XWL) << "Xwayland server started on display" << m_launcher->displayName();

    m_dataBridge = std::make_unique<DataBridge>();

    connect(workspace(), &Workspace::outputOrderChanged, this, &Xwayland::updatePrimary);
    updatePrimary();

    m_xrandrEventsFilter = std::make_unique<XrandrEventFilter>(this);

    refreshEavesdropping();
    connect(options, &Options::xwaylandEavesdropsChanged, this, &Xwayland::refreshEavesdropping);
    connect(options, &Options::xwaylandEavesdropsMouseChanged, this, &Xwayland::refreshEavesdropping);

    runXWaylandStartupScripts();

    Q_EMIT started();
}

void Xwayland::registerReady()
{
    if (!kwinApp()->x11Connection()) {
        return;
    }

    // Helper window to claim _NET_WM_CM_S0 and WM_S0 selections. It will be destroyed together with our connection.
    const xcb_window_t selectionOwner = xcb_generate_id(kwinApp()->x11Connection());
    xcb_create_window(kwinApp()->x11Connection(), XCB_COPY_FROM_PARENT, selectionOwner, kwinApp()->x11RootWindow(), 0, 0, 1, 1, 0, XCB_WINDOW_CLASS_INPUT_OUTPUT, XCB_COPY_FROM_PARENT, 0, nullptr);

    xcb_set_selection_owner(kwinApp()->x11Connection(), selectionOwner, atoms->net_wm_cm_s0, XCB_CURRENT_TIME);
    xcb_composite_redirect_subwindows(kwinApp()->x11Connection(),
                                      kwinApp()->x11RootWindow(),
                                      XCB_COMPOSITE_REDIRECT_MANUAL);

    // create selection owner for WM_S0 - magic X display number expected by XWayland
    xcb_set_selection_owner(kwinApp()->x11Connection(), selectionOwner, atoms->wm_s0, XCB_CURRENT_TIME);
}

void Xwayland::refreshEavesdropping()
{
    if (!waylandServer()->seat()->keyboard()) {
        return;
    }

    if (options->xwaylandEavesdrops() == None) {
        m_inputFilter.reset();
        return;
    }
    const bool isNew = !m_inputFilter;
    if (isNew) {
        m_inputFilter = std::make_unique<XwaylandInputFilter>();
    }
    m_inputFilter->setMode(options->xwaylandEavesdrops(), options->xwaylandEavesdropsMouse());
    if (isNew) {
        input()->installInputEventFilter(m_inputFilter.get());
    }
}

void Xwayland::updatePrimary()
{
    if (workspace()->outputOrder().empty()) {
        return;
    }
    Xcb::RandR::ScreenResources resources(kwinApp()->x11RootWindow());
    auto outputs = resources.outputs();
    if (!outputs) {
        qCWarning(KWIN_XWL) << "Failed to get RandR screen resources or CRTCs for updating primary output.";
        return;
    }

    LogicalOutput *const primaryOutput = workspace()->outputOrder().front();
    const QString primaryOutputName = primaryOutput->name();
    for (int i = 0; i < resources->num_outputs; i++) {
        Xcb::RandR::OutputInfo outputInfo(outputs[i], resources->config_timestamp);
        if (outputInfo.name() == primaryOutputName) {
            qCDebug(KWIN_XWL) << "Setting primary" << primaryOutput << outputs[i];
            xcb_randr_set_output_primary(kwinApp()->x11Connection(), kwinApp()->x11RootWindow(), outputs[i]);
            return;
        }
    }
}

bool Xwayland::createX11Connection()
{
    xcb_connection_t *connection = xcb_connect_to_fd(m_launcher->takeXcbConnectionFd().take(), nullptr);

    const int errorCode = xcb_connection_has_error(connection);
    if (errorCode) {
        qCDebug(KWIN_XWL, "Failed to establish the XCB connection (error %d)", errorCode);
        return false;
    }

    xcb_screen_t *screen = xcb_setup_roots_iterator(xcb_get_setup(connection)).data;
    Q_ASSERT(screen);

    m_app->setX11Connection(connection);
    m_app->setX11RootWindow(screen->root);

    m_app->createAtoms();

    installSocketNotifier();

    // Note that it's very important to have valid x11RootWindow(), and atoms when the
    // rest of kwin is notified about the new X11 connection.
    Q_EMIT m_app->x11ConnectionChanged();

    return true;
}

void Xwayland::destroyX11Connection()
{
    if (!m_app->x11Connection()) {
        return;
    }

    Q_EMIT m_app->x11ConnectionAboutToBeDestroyed();

    m_app->destroyAtoms();

    xcb_disconnect(m_app->x11Connection());

    m_app->setX11Connection(nullptr);
    m_app->setX11RootWindow(XCB_WINDOW_NONE);

    Q_EMIT m_app->x11ConnectionChanged();
}

void Xwayland::runXWaylandStartupScripts()
{
    QProcessEnvironment setupEnv = kwinApp()->processStartupEnvironment();
    setupEnv.insert("DISPLAY", m_launcher->initDisplayName());

    std::shared_ptr<QObject> readyGuard(new QObject());
    // captured by every process, then out of scope when finished
    connect(readyGuard.get(), &QObject::destroyed, this, [this]() {
        registerReady();
    });

    QDir scriptDir(XWAYLAND_SESSION_SCRIPTS);
    QStringList scripts = scriptDir.entryList(QStringList(), QDir::Files, QDir::Name);
    scripts << QString(LIBEXEC_DIR) + QStringLiteral("/plasma-setup-xwayland");

    for (const QString &script : std::as_const(scripts)) {
        const QString path = scriptDir.filePath(script);
        qCDebug(KWIN_XWL) << "Running Xwayland startup script" << path;

        auto *process = new QProcess;
        process->setProcessEnvironment(setupEnv);
        connect(process, &QProcess::finished, process, [process, path, readyGuard]() {
            qCDebug(KWIN_XWL) << "Finished Xwayland startup script" << path;
            process->deleteLater();
        });
        // if the script fails to start entirely (bad intepreter, dead symlink, etc), don't block forever
        connect(process, &QProcess::errorOccurred, process, [process, path, readyGuard]() {
            qCWarning(KWIN_XWL) << "Failed to start Xwayland startup script" << path;
            process->deleteLater();
        });
        process->start(path);
    }
}

bool Xwayland::dragMoveFilter(Window *target, const QPointF &position)
{
    return m_dataBridge && m_dataBridge->dnd()->dragMoveFilter(target, position);
}

AbstractDropHandler *Xwayland::xwlDropHandler()
{
    return m_dataBridge ? m_dataBridge->dnd()->dropHandler() : nullptr;
}

} // namespace Xwl
} // namespace KWin

#include "moc_xwayland.cpp"
