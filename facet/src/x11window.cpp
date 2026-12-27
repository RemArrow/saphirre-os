/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
// own
#include "x11window.h"
#include "facet/x11.h"
// kwin
#if KWIN_BUILD_ACTIVITIES
#include "activities.h"
#endif
#include "atoms.h"
#include "client_machine.h"
#include "core/output.h"
#include "cursor.h"
#include "decorations/decoratedwindow.h"
#include "decorations/decorationbridge.h"
#include "facet/drag.h"
#include "facet/limits.h"
#include "facet/maximize.h"
#include "facet/policy.h"
#include "focuschain.h"
#include "group.h"
#include "killprompt.h"
#include "netinfo.h"
#include "placement.h"
#include "scene/windowitem.h"
#include "shadow.h"
#include "utils/envvar.h"
#include "virtualdesktops.h"
#include "wayland/surface.h"
#include "wayland/xwaylandshell_v1.h"
#include "wayland_server.h"
#include "workspace.h"
#include <KDecoration3/DecoratedWindow>
#include <KDecoration3/Decoration>
// KDE
#include <KApplicationTrader>
#include <KStartupInfo>
#include <KX11Extras>
// Qt
#include <QProcess>
#include <QScopeGuard>
// xcb
#include <xcb/xcb_icccm.h>
// system
#include <unistd.h>
// c++
#include <cmath>
#include <csignal>

namespace KWin
{

using namespace Facet::X11;

// window types that are supported as normal windows (i.e. KWin actually manages them)
const NET::WindowTypes SUPPORTED_MANAGED_WINDOW_TYPES_MASK = NET::NormalMask
    | NET::DesktopMask
    | NET::DockMask
    | NET::ToolbarMask
    | NET::MenuMask
    | NET::DialogMask
    /*| NET::OverrideMask*/
    | NET::TopMenuMask
    | NET::UtilityMask
    | NET::SplashMask
    | NET::NotificationMask
    | NET::OnScreenDisplayMask
    | NET::CriticalNotificationMask
    | NET::AppletPopupMask;

// window types that are supported as unmanaged (mainly for compositing)
const NET::WindowTypes SUPPORTED_UNMANAGED_WINDOW_TYPES_MASK = NET::NormalMask
    | NET::DesktopMask
    | NET::DockMask
    | NET::ToolbarMask
    | NET::MenuMask
    | NET::DialogMask
    /*| NET::OverrideMask*/
    | NET::TopMenuMask
    | NET::UtilityMask
    | NET::SplashMask
    | NET::DropdownMenuMask
    | NET::PopupMenuMask
    | NET::TooltipMask
    | NET::NotificationMask
    | NET::ComboBoxMask
    | NET::DNDIconMask
    | NET::OnScreenDisplayMask
    | NET::CriticalNotificationMask;

// Creating a client:
//  - only by calling Workspace::createClient()
//      - it creates a new client and calls manage() for it
//
// Destroying a client:
//  - destroyWindow() - only when the window itself has been destroyed
//      - releaseWindow() - the window is kept, only the client itself is destroyed

/**
 * \class Client x11client.h
 * \brief The Client class encapsulates a window decoration frame.
 */

/**
 * This ctor is "dumb" - it only initializes data. All the real initialization
 * is done in manage().
 */
X11Window::X11Window()
    : Window()
    , m_client()
    , m_managed(false)
    , m_transientForId(XCB_WINDOW_NONE)
    , m_originalTransientForId(XCB_WINDOW_NONE)
    , m_motif(atoms->motif_wm_hints)
    , in_group(nullptr)
    , ping_timer(nullptr)
    , m_pingTimestamp(XCB_TIME_CURRENT_TIME)
    , m_userTime(XCB_TIME_CURRENT_TIME) // Not known yet
    , allowed_actions()
    , sm_stacking_order(-1)
    , activitiesDefined(false)
    , sessionActivityOverride(false)
{
    setOutput(workspace()->activeOutput());
    setMoveResizeOutput(workspace()->activeOutput());

    // Set the initial mapping state
    mapping_state = Withdrawn;

    info = nullptr;

    m_fullscreenMode = FullScreenNone;
    check_active_modal = false;

    max_mode = MaximizeRestore;

    connect(clientMachine(), &ClientMachine::localhostChanged, this, &X11Window::updateCaption);
    connect(options, &Options::condensedTitleChanged, this, &X11Window::updateCaption);
    connect(workspace(), &Workspace::dpmsStateChanged, this, &X11Window::updateVisibility);
    connect(waylandServer(), &WaylandServer::lockStateChanged, this, &X11Window::updateVisibility);

    // SELI TODO: Initialize xsizehints??
}

/**
 * "Dumb" destructor.
 */
X11Window::~X11Window()
{
    delete info;

    if (m_killPrompt) {
        m_killPrompt->quit();
    }

    Q_ASSERT(!isInteractiveMoveResize());
    Q_ASSERT(!check_active_modal);
    Q_ASSERT(m_blockGeometryUpdates == 0);
}

std::unique_ptr<WindowItem> X11Window::createItem(Item *parentItem)
{
    return std::make_unique<WindowItemX11>(this, parentItem);
}

void X11Window::doSetNextTargetScale()
{
    // the decoration will target the screen's scale,
    // which may not be the same as Xwayland scale
    // but there isn't really any other good option here
    setTargetScale(nextTargetScale());
}

// Use destroyWindow() or releaseWindow(), Client instances cannot be deleted directly
void X11Window::deleteClient(X11Window *c)
{
    delete c;
}

/**
 * Releases the window. The client has done its job and the window is still existing.
 */
void X11Window::releaseWindow(bool on_shutdown)
{
    destroyWindowManagementInterface();

    markAsDeleted();
    Q_EMIT closed();

    // Even though the window is released, we leave the event mask for the window as is. In other words,
    // we will potentially continue receiving PropertyNotify and other events. The event mask is not
    // reset because it is possible that other places in the window manager have also requested
    // additional events.
    //
    // For example, if a client uses the focused window for selection data transfers and we reset the
    // event mask here, that will break active xwayland data transfers because they rely on PropertyNotify
    // events. If we could refcount event masks on the X server side, that would help but it is unlikely
    // to happen because Wayland already exists.
    if (isUnmanaged()) {
        workspace()->removeUnmanaged(this);
    } else {
        if (isInteractiveMoveResize()) {
            Q_EMIT interactiveMoveResizeFinished();
        }
        workspace()->rulebook()->discardUsed(this, true); // Remove ForceTemporarily rules
        StackingUpdatesBlocker blocker(workspace());
        stopDelayedInteractiveMoveResize();
        if (isInteractiveMoveResize()) {
            leaveInteractiveMoveResize();
        }
        finishWindowRules();
        // Grab X during the release to make removing of properties, setting to withdrawn state
        // and repareting to root an atomic operation (https://lists.kde.org/?l=kde-devel&m=116448102901184&w=2)
        grabXServer();
        exportMappingState(XCB_ICCCM_WM_STATE_WITHDRAWN);
        if (!on_shutdown) {
            workspace()->activateNextWindow(this);
        }
        cleanGrouping();
        workspace()->removeX11Window(this);
        if (!on_shutdown) {
            // Only when the window is being unmapped, not when closing down KWin (NETWM sections 5.5,5.7)
            info->setDesktop(0);
            info->setState(NET::States(), info->state()); // Reset all state flags
        }
        if (WinInfo *cinfo = dynamic_cast<WinInfo *>(info)) {
            cinfo->disable();
        }
        m_client.deleteProperty(atoms->kde_net_wm_user_creation_time);
        m_client.deleteProperty(atoms->net_frame_extents);
        m_client.deleteProperty(atoms->kde_net_wm_frame_strut);
        m_client.move(Xcb::toXNative(calculateGravitation(true)));
        m_client.reset();
        ungrabXServer();
    }

    if (m_syncRequest.timeout) {
        m_syncRequest.timeout->stop();
    }
    if (m_syncRequest.alarm != XCB_NONE) {
        xcb_sync_destroy_alarm(kwinApp()->x11Connection(), m_syncRequest.alarm);
        m_syncRequest.alarm = XCB_NONE;
    }

    unref();
}

/**
 * Like releaseWindow(), but this one is called when the window has been already destroyed
 * (E.g. The application closed it)
 */
void X11Window::destroyWindow()
{
    destroyWindowManagementInterface();

    markAsDeleted();
    Q_EMIT closed();

    if (isUnmanaged()) {
        workspace()->removeUnmanaged(this);
    } else {
        if (isInteractiveMoveResize()) {
            Q_EMIT interactiveMoveResizeFinished();
        }
        workspace()->rulebook()->discardUsed(this, true); // Remove ForceTemporarily rules
        StackingUpdatesBlocker blocker(workspace());
        stopDelayedInteractiveMoveResize();
        if (isInteractiveMoveResize()) {
            leaveInteractiveMoveResize();
        }
        finishWindowRules();
        workspace()->activateNextWindow(this);
        cleanGrouping();
        workspace()->removeX11Window(this);
        if (WinInfo *cinfo = dynamic_cast<WinInfo *>(info)) {
            cinfo->disable();
        }
        m_client.reset();
    }

    if (m_syncRequest.timeout) {
        m_syncRequest.timeout->stop();
    }
    if (m_syncRequest.alarm != XCB_NONE) {
        xcb_sync_destroy_alarm(kwinApp()->x11Connection(), m_syncRequest.alarm);
        m_syncRequest.alarm = XCB_NONE;
    }

    unref();
}

bool X11Window::track(xcb_window_t w)
{
    XServerGrabber xserverGrabber;
    Xcb::WindowAttributes attr(w);
    Xcb::WindowGeometry geo(w);
    if (attr.isNull() || attr->map_state != XCB_MAP_STATE_VIEWABLE) {
        return false;
    }
    if (attr->_class == XCB_WINDOW_CLASS_INPUT_ONLY) {
        return false;
    }
    if (geo.isNull()) {
        return false;
    }

    m_unmanaged = true;

    m_client.reset(w, false);

    auto pidCookie = fetchPid();

    Xcb::selectInput(w, attr->your_event_mask | XCB_EVENT_MASK_STRUCTURE_NOTIFY | XCB_EVENT_MASK_PROPERTY_CHANGE);
    m_bufferGeometry = Xcb::fromXNative(geo.rect());
    m_frameGeometry = Xcb::fromXNative(geo.rect());
    m_clientGeometry = Xcb::fromXNative(geo.rect());
    checkOutput();
    bit_depth = geo->depth;
    info = new NETWinInfo(kwinApp()->x11Connection(), w, kwinApp()->x11RootWindow(),
                          NET::WMWindowType,
                          NET::WM2Opacity | NET::WM2WindowRole | NET::WM2WindowClass | NET::WM2OpaqueRegion);
    setOpacity(info->opacityF());
    readPid(pidCookie);
    getResourceClass();
    getWmClientLeader();
    getWmClientMachine();
    if (Xcb::Extensions::self()->isShapeAvailable()) {
        xcb_shape_select_input(kwinApp()->x11Connection(), w, true);
    }
    updateShapeRegion();
    getWmOpaqueRegion();
    getSkipCloseAnimation();
    updateShadow();
    setupItem();
    setReadyForPainting();

    return true;
}

bool X11Window::manage(xcb_window_t w, bool isMapped)
{
    Q_ASSERT(m_client == XCB_WINDOW_NONE);

    StackingUpdatesBlocker stacking_blocker(workspace());

    Xcb::WindowAttributes attr(w);
    Xcb::WindowGeometry windowGeometry(w);
    if (attr.isNull() || windowGeometry.isNull()) {
        return false;
    }

    // From this place on, manage() must not return false
    blockGeometryUpdates();

    m_client.reset(w, false, windowGeometry.rect());
    m_client.setBorderWidth(0);
    m_client.selectInput(attr->your_event_mask | XCB_EVENT_MASK_FOCUS_CHANGE | XCB_EVENT_MASK_PROPERTY_CHANGE);

    bit_depth = windowGeometry->depth;

    // SELI TODO: Order all these things in some sane manner

    const NET::Properties properties =
        NET::WMDesktop | NET::WMState | NET::WMWindowType | NET::WMName | NET::WMIcon | NET::WMIconName;
    const NET::Properties2 properties2 =
        NET::WM2WindowClass | NET::WM2WindowRole | NET::WM2UserTime | NET::WM2StartupId | NET::WM2Opacity | NET::WM2FullscreenMonitors | NET::WM2GroupLeader | NET::WM2Urgency | NET::WM2Input | NET::WM2Protocols | NET::WM2InitialMappingState | NET::WM2IconPixmap | NET::WM2OpaqueRegion | NET::WM2DesktopFileName | NET::WM2GTKFrameExtents | NET::WM2GTKApplicationId;

    auto wmClientLeaderCookie = fetchWmClientLeader();
    auto skipCloseAnimationCookie = fetchSkipCloseAnimation();
    auto colorSchemeCookie = fetchPreferredColorScheme();
    auto transientCookie = fetchTransient();
    auto activitiesCookie = fetchActivities();
    auto applicationMenuServiceNameCookie = fetchApplicationMenuServiceName();
    auto applicationMenuObjectPathCookie = fetchApplicationMenuObjectPath();
    auto pidCookie = fetchPid();

    m_geometryHints.init(window());
    m_motif.init(window());
    info = new WinInfo(this, m_client, kwinApp()->x11RootWindow(), properties, properties2);

    if (isDesktop() && bit_depth == 32) {
        // force desktop windows to be opaque. It's a desktop after all, there is no window below
        bit_depth = 24;
    }

    const bool iconic = info->initialMappingState() == NET::Iconic;

    readPid(pidCookie);
    getResourceClass();
    readWmClientLeader(wmClientLeaderCookie);
    getWmClientMachine();
    getSyncCounter();
    setCaption(readName());

    setupWindowRules();
    connect(this, &X11Window::windowClassChanged, this, &X11Window::evaluateWindowRules);

    if (Xcb::Extensions::self()->isShapeAvailable()) {
        xcb_shape_select_input(kwinApp()->x11Connection(), window(), true);
    }
    updateShapeRegion();
    detectNoBorder();
    fetchIconicName();
    setClientFrameExtents(info->gtkFrameExtents());

    // Needs to be done before readTransient() because of reading the group
    checkGroup();
    updateUrgency();
    updateAllowedActions(); // Group affects isMinimizable()

    setModal((info->state() & NET::Modal) != 0); // Needs to be valid before handling groups
    readTransientProperty(transientCookie);
    QString desktopFileName = QString::fromUtf8(info->desktopFileName());
    if (desktopFileName.isEmpty()) {
        desktopFileName = QString::fromUtf8(info->gtkApplicationId());
    }
    if (desktopFileName.isEmpty() && !resourceName().isEmpty()) {
        // Fallback to StartupWMClass for legacy apps
        const auto service = KApplicationTrader::query([this](const KService::Ptr &service) {
            return service->property<QString>("StartupWMClass").compare(resourceName(), Qt::CaseInsensitive) == 0;
        });
        if (!service.isEmpty()) {
            desktopFileName = service.constFirst()->desktopEntryName();
        }
    }
    setDesktopFileName(rules()->checkDesktopFile(desktopFileName, true));
    getIcons();
    connect(this, &X11Window::desktopFileNameChanged, this, &X11Window::getIcons);

    m_geometryHints.read();
    getMotifHints();
    getWmOpaqueRegion();
    readSkipCloseAnimation(skipCloseAnimationCookie);
    updateShadow();

    // TODO: Try to obey all state information from info->state()

    setOriginalSkipTaskbar((info->state() & NET::SkipTaskbar) != 0);
    setSkipPager((info->state() & NET::SkipPager) != 0);
    setSkipSwitcher((info->state() & NET::SkipSwitcher) != 0);

    setupItem();

    KStartupInfoId asn_id;
    KStartupInfoData asn_data;
    bool asn_valid = workspace()->checkStartupNotification(window(), asn_id, asn_data);

    // Make sure that the input window is created before we update the stacking order
    updateLayer();

    std::optional<SessionInfo> session = workspace()->sessionManager()->takeSessionInfo(this);
    if (session) {
        m_decorationPolicy = session->decorationPolicy;
    }

    setShortcut(rules()->checkShortcut(session ? session->shortcut : QString(), true));

    const auto start = facet_x11_start(isMapped, session.has_value(), session && session->minimized, iconic, windowType(), isTransient(), hasNETSupport());
    const bool init_minimize = rules()->checkMinimize(start.minimized, !isMapped);
    m_decorationPolicy = rules()->checkDecorationPolicy(m_decorationPolicy, !isMapped);

    readActivities(activitiesCookie);

    QStringList activitiesList;
    activitiesList = rules()->checkActivity(activitiesList, !isMapped);
    if (!activitiesList.isEmpty()) {
        setOnActivities(activitiesList);
    }

    RectF geom = session ? session->geometry : Xcb::fromXNative(windowGeometry.rect());
    bool placementDone = start.placed;

    RectF area;
    bool partial_keep_in_area = start.restore;
    if (start.restore) {
        area = workspace()->clientArea(FullArea, this, geom.center());
        checkOffscreenPosition(&geom, area);
    } else {
        LogicalOutput *output = nullptr;
        if (asn_data.xinerama() != -1) {
            output = workspace()->xineramaIndexToOutput(asn_data.xinerama());
        }
        if (!output) {
            output = workspace()->activeOutput();
        }
        output = rules()->checkOutput(output, !isMapped);
        area = workspace()->clientArea(PlacementArea, this, output->geometry().center());
    }

    if (!rules()->checkIgnoreGeometry(start.ignorePosition, true) && m_geometryHints.hasPosition()) {
        placementDone = true;
        area = workspace()->clientArea(PlacementArea, this, geom.center());
    }

    if (isMovable() && (geom.x() > area.right() || geom.y() > area.bottom())) {
        placementDone = false; // Weird, do not trust.
    }

    if (placementDone) {
        QPointF position = geom.topLeft();
        // Session contains the position of the frame geometry before gravitating.
        if (!session) {
            position = clientPosToFramePos(position);
        }
        place(position);
    }

    // Create client group if the window will have a decoration
    bool dontKeepInArea = false;
    setColorScheme(readPreferredColorScheme(colorSchemeCookie));

    readApplicationMenuServiceName(applicationMenuServiceNameCookie);
    readApplicationMenuObjectPath(applicationMenuObjectPathCookie);

    updateDecoration(false); // Also gravitates
    // TODO: Is CentralGravity right here, when resizing is done after gravitating?
    const QSizeF constrainedClientSize = constrainClientSize(geom.size());
    resize(rules()->checkSize(clientSizeToFrameSize(constrainedClientSize), !isMapped));

    const auto forced_pos = rules()->checkPositionSafe(!isMapped);
    if (forced_pos) {
        place(*forced_pos);
        placementDone = true;
        // Don't keep inside workarea if the window has specially configured position
        partial_keep_in_area = true;
        area = workspace()->clientArea(FullArea, this, geom.center());
    }
    if (!placementDone) {
        // Placement needs to be after setting size
        if (const auto placement = workspace()->placement()->place(this, area)) {
            place(*placement);
        }
        // The client may have been moved to another screen, update placement area.
        area = workspace()->clientArea(PlacementArea, this, moveResizeOutput());
        dontKeepInArea = true;
        placementDone = true;
    }

    // bugs #285967, #286146, #183694
    // geometry() now includes the requested size and the decoration and is at the correct screen/position (hopefully)
    // Maximization for oversized windows must happen NOW.
    // If we effectively pass keepInArea(), the window will resizeWithChecks() - i.e. constrained
    // to the combo of all screen MINUS all struts on the edges
    // If only one screen struts, this will affect screens as a side-effect, the window is artificially shrunk
    // below the screen size and as result no more maximized what breaks KMainWindow's stupid width+1, height+1 hack
    // TODO: get KMainWindow a correct state storage what will allow to store the restore size as well.

    if (!session) { // has a better handling of this
        setGeometryRestore(moveResizeGeometry()); // Remember restore geometry
        if (isMaximizable() && (width() >= area.width() || height() >= area.height())) {
            // Window is too large for the screen, maximize in the
            // directions necessary
            const QSizeF ss = workspace()->clientArea(ScreenArea, this, area.center()).size();
            const RectF fsa = workspace()->clientArea(FullArea, this, geom.center());
            const int asked = facet_x11_maximize(info->state().toInt());

            // heuristics:
            // if decorated client is smaller than the entire screen, the user might want to move it around (multiscreen)
            // in this case, if the decorated client is bigger than the screen (+1), we don't take this as an
            // attempt for maximization, but just constrain the size (the window simply wants to be bigger)
            // NOTICE
            // i intended a second check on cs < area.size() ("the managed client ("minus border") is smaller
            // than the workspace") but gtk / gimp seems to store it's size including the decoration,
            // thus a former maximized window will become non-maximized
            const auto [pseudo_max, keepInFsArea] = Facet::facet_maximize_oversize(size(), clientSize(), area.size(), ss, fsa.size(), asked);

            if (pseudo_max != MaximizeRestore) {
                maximize((MaximizeMode)pseudo_max);
                // from now on, care about maxmode, since the maximization call will override mode for fix aspects
                dontKeepInArea |= (max_mode == MaximizeFull);
                // Use placement when unmaximizing, but only in the directions in which it is maximized
                setGeometryRestore(Facet::facet_maximize_mix(RectF(), RectF(pos(), size()), ~max_mode));
            }
            if (keepInFsArea) {
                moveResize(keepInArea(moveResizeGeometry(), fsa, partial_keep_in_area));
            }
        }
    }

    if ((!isSpecialWindow() || isToolbar()) && isMovable() && !dontKeepInArea) {
        moveResize(keepInArea(moveResizeGeometry(), area, partial_keep_in_area));
    }

    // Initial desktop placement
    const auto parents = session ? QList<Window *>() : mainWindows();
    std::vector<Parent> hints;
    hints.reserve(parents.size());
    for (const auto parent : parents) {
        hints.push_back({parent->isSpecialWindow(), parent->isOnCurrentDesktop(), parent->isOnAllDesktops()});
    }
    auto manager = VirtualDesktopManager::self();
    auto saved = session && !session->onAllDesktops ? manager->desktopForX11Id(session->desktop) : nullptr;
    const auto home = facet_x11_home(hints.data(), hints.size(), info->state() & NET::Modal, isDesktop(), session.has_value(),
                                     session && session->onAllDesktops, saved);
    auto main = home.parent < hints.size() ? parents.at(home.parent) : nullptr;
    QList<VirtualDesktop *> desktops;
    if (home.desktop == Desktop::Session) {
        desktops << saved;
    } else if (home.desktop == Desktop::Parent) {
        desktops = main->desktops();
    } else if (home.desktop == Desktop::Current) {
        desktops << manager->currentDesktop(output());
    }
    if (session) {
        setOnActivities(session->activities);
    } else {
        if (main) {
            setOnActivities(main->activities());
        }
#if KWIN_BUILD_ACTIVITIES
        if (Workspace::self()->activities() && !isMapped && !skipTaskbar() && isNormalWindow() && !activitiesDefined) {
            setOnActivity(Workspace::self()->activities()->current(), true);
        }
#endif
    }
    setDesktops(rules()->checkDesktops(desktops, !isMapped));
    info->setDesktop(1);
    workspace()->updateOnAllDesktopsOfTransients(this);

    // Setting desktops may have changed which parents are visible.
    const auto direct = mainWindows();
    const bool saving = workspace()->sessionManager()->state() == SessionState::Saving;
    const auto initialIcon = facet_x11_icon(init_minimize, !direct.isEmpty(), std::ranges::any_of(direct, &Window::isShown), saving,
                                     !direct.isEmpty() && !saving && std::ranges::any_of(allMainWindows(), &Window::isShown));
    if (initialIcon.attention) {
        demandAttention();
    }
    setMinimized(initialIcon.minimized);

    // Other settings from the previous session
    if (session) {
        // Session restored windows are not considered to be new windows WRT rules,
        // I.e. obey only forcing rules
        setKeepAbove(session->keepAbove);
        setKeepBelow(session->keepBelow);
        setOriginalSkipTaskbar(session->skipTaskbar);
        setSkipPager(session->skipPager);
        setSkipSwitcher(session->skipSwitcher);
        setOpacity(session->opacity);
        setGeometryRestore(session->restore);
        if (session->maximized != MaximizeRestore) {
            maximize(MaximizeMode(session->maximized));
        }
        if (session->fullscreen != FullScreenNone) {
            setFullScreen(true);
            setFullscreenGeometryRestore(session->fsrestore);
        }
        RectF checkedGeometryRestore = geometryRestore();
        checkOffscreenPosition(&checkedGeometryRestore, area);
        setGeometryRestore(checkedGeometryRestore);
        RectF checkedFullscreenGeometryRestore = fullscreenGeometryRestore();
        checkOffscreenPosition(&checkedFullscreenGeometryRestore, area);
        setFullscreenGeometryRestore(checkedFullscreenGeometryRestore);
    } else {
        // Window may want to be maximized
        // done after checking that the window isn't larger than the workarea, so that
        // the restore geometry from the checks above takes precedence, and window
        // isn't restored larger than the workarea
        MaximizeMode maxmode = static_cast<MaximizeMode>(facet_x11_maximize(info->state().toInt()));
        MaximizeMode forced_maxmode = rules()->checkMaximize(maxmode, !isMapped);

        // Either hints were set to maximize, or is forced to maximize,
        // or is forced to non-maximize and hints were set to maximize
        if (forced_maxmode != MaximizeRestore || maxmode != MaximizeRestore) {
            maximize(forced_maxmode);
        }

        // Read other initial states
        setKeepAbove(rules()->checkKeepAbove(info->state() & NET::KeepAbove, !isMapped));
        setKeepBelow(rules()->checkKeepBelow(info->state() & NET::KeepBelow, !isMapped));
        setOriginalSkipTaskbar(rules()->checkSkipTaskbar(info->state() & NET::SkipTaskbar, !isMapped));
        setSkipPager(rules()->checkSkipPager(info->state() & NET::SkipPager, !isMapped));
        setSkipSwitcher(rules()->checkSkipSwitcher(info->state() & NET::SkipSwitcher, !isMapped));
        if (info->state() & NET::DemandsAttention) {
            demandAttention();
        }
        if (info->state() & NET::Modal) {
            setModal(true);
        }
        setOpacity(rules()->checkOpacityInactive(info->opacityF()));

        setFullScreen(rules()->checkFullScreen(info->state() & NET::FullScreen, !isMapped));
    }

    updateAllowedActions(true);

    // Set initial user time directly
    m_userTime = readUserTimeMapTimestamp(asn_valid ? &asn_id : nullptr, asn_valid ? &asn_data : nullptr, session.has_value());
    group()->updateUserTime(m_userTime); // And do what X11Window::updateUserTime() does

    // This should avoid flicker, because real restacking is done
    // only after manage() finishes because of blocking, but the window is shown sooner
    m_client.lower();
    if (session && session->stackingOrder != -1) {
        sm_stacking_order = session->stackingOrder;
        workspace()->restoreSessionStackingOrder(this);
    }

    if (isShown()) {
        const auto active = workspace()->activeWindow();
        const auto show = facet_x11_show(isMapped, session.has_value(), session && session->active,
                                         workspace()->wasUserInteraction() && active && !active->isDesktop(),
                                         session && session->stackingOrder >= 0, !session && allowWindowActivationOnMap(userTime()),
                                         workspace()->sessionManager()->state() == SessionState::Saving);
        if (show.switchDesktop && !isOnCurrentDesktop()) {
            VirtualDesktopManager::self()->setCurrent(desktopId(), output());
        }
        if (show.overrideActivity && !isOnCurrentActivity()) {
            setSessionActivityOverride(true);
            const auto windows = mainWindows();
            for (Window *w : windows) {
                if (X11Window *mw = dynamic_cast<X11Window *>(w)) {
                    mw->setSessionActivityOverride(true);
                }
            }
        }

        if (show.underActive && isOnCurrentDesktop()) {
            workspace()->restackWindowUnderActive(this);
        }

        updateVisibility();

        const auto focus = facet_x11_focus(isMapped, session.has_value(), isSpecialWindow(), show.allow, isOnCurrentDesktop(),
                                           options->focusPolicyIsReasonable() && wantsTabFocus());
        if (focus == Focus::Ask) {
            workspace()->requestFocus(this);
        } else if (focus == Focus::Attention) {
            demandAttention();
        }
    } else {
        updateVisibility();
    }
    Q_ASSERT(mapping_state != Withdrawn);
    m_managed = true;
    blockGeometryUpdates(false);

    m_userTime = facet_x11_fallback(m_userTime, kwinApp()->x11Time());

    applyWindowRules(); // Just in case
    workspace()->rulebook()->discardUsed(this, false); // Remove ApplyNow rules
    updateWindowRules(Rules::All); // Was blocked while !isManaged()

    setupWindowManagementInterface();
    setReadyForPainting();

    connect(kwinApp(), &Application::xwaylandScaleChanged, this, &X11Window::handleXwaylandScaleChanged);
    return true;
}

DecorationPolicy X11Window::decorationPolicy() const
{
    return m_decorationPolicy;
}

void X11Window::setDecorationPolicy(DecorationPolicy policy)
{
    const DecorationPolicy effectivePolicy = rules()->checkDecorationPolicy(policy);
    if (m_decorationPolicy == effectivePolicy) {
        return;
    }
    m_decorationPolicy = effectivePolicy;
    updateDecoration(true, false);
    updateWindowRules(Rules::DecorationPolicy);
    Q_EMIT decorationPolicyChanged();
}

DecorationMode X11Window::preferredDecorationMode() const
{
    return facet_x11_decoration(m_decorationPolicy, Decoration::DecorationBridge::hasPlugin(), isRequestedFullScreen(),
                                m_wantsNoDecoration, !m_clientFrameExtents.isNull(),
                                Decoration::DecorationBridge::supportedStyles().contains(KDecoration3::Style::Shadow));
}

// How the client window moves to make space for the frame
static QPointF gravityReferencePoint(const QMarginsF &margins, xcb_gravity_t gravity)
{
    const QMargins native(Xcb::toXNative(margins.left()), Xcb::toXNative(margins.top()), Xcb::toXNative(margins.right()), Xcb::toXNative(margins.bottom()));
    return Facet::facet_limits_shift(native, gravity, kwinApp()->xwaylandScale());
}

void X11Window::updateDecoration(bool check_workspace_pos, bool force)
{
    const RectF oldGeometry = moveResizeGeometry();

    const QMarginsF previousFrameMargins = frameMargins();
    const QPointF previousFrameAdjustment = gravityReferencePoint(previousFrameMargins, m_geometryHints.windowGravity())
        - QPointF(Xcb::nativeRound(previousFrameMargins.left()),
                  Xcb::nativeRound(previousFrameMargins.top()));

    switch (preferredDecorationMode()) {
    case DecorationMode::None:
    case DecorationMode::Client:
        destroyDecoration();
        break;
    case DecorationMode::Shadow:
        createDecoration(KDecoration3::Style::Shadow, force);
        break;
    case DecorationMode::Server:
        createDecoration(KDecoration3::Style::Titled, force);
        break;
    }

    const QMargins currentFrameMargins = frameMargins();
    const QPointF currentFrameAdjustement = gravityReferencePoint(currentFrameMargins, m_geometryHints.windowGravity())
        - QPointF(Xcb::nativeRound(currentFrameMargins.left()),
                  Xcb::nativeRound(currentFrameMargins.top()));

    const RectF geometry(pos() - previousFrameAdjustment + currentFrameAdjustement, clientSizeToFrameSize(clientSize()));

    blockGeometryUpdates(true);
    moveResize(geometry);
    if (check_workspace_pos) {
        checkWorkspacePosition(oldGeometry);
    }
    blockGeometryUpdates(false);
}

void X11Window::invalidateDecoration()
{
    updateDecoration(true, true);
}

void X11Window::createDecoration(KDecoration3::Style style, bool force)
{
    if ((decoration() && decoration()->style() == style) && !force) {
        return;
    }

    std::shared_ptr<KDecoration3::Decoration> decoration(Workspace::self()->decorationBridge()->createDecoration(this, style));
    if (decoration) {
        decoration->apply(decoration->nextState()->clone());

        connect(decoration.get(), &KDecoration3::Decoration::bordersChanged, this, [this]() {
            if (isDeleted()) {
                return;
            }
            const RectF oldGeometry = moveResizeGeometry();
            checkWorkspacePosition(oldGeometry);
            updateFrameExtents();
        });

        connect(decoration.get(), &KDecoration3::Decoration::nextStateChanged, this, [this](auto state) {
            if (!isDeleted()) {
                m_decoration.decoration->apply(state->clone());
            }
        });
    }

    setDecoration(decoration);
    updateShadow();
    updateFrameExtents();
}

void X11Window::destroyDecoration()
{
    if (!decoration()) {
        return;
    }

    setDecoration(nullptr);
    updateShadow();
    updateFrameExtents();
}

void X11Window::detectNoBorder()
{
    m_wantsNoDecoration = facet_x11_frameless(windowType(), WindowType(info->windowType(NET::OverrideMask)) == WindowType::Override);
}

void X11Window::updateFrameExtents()
{
    NETStrut strut;
    strut.left = Xcb::toXNative(borderLeft());
    strut.right = Xcb::toXNative(borderRight());
    strut.top = Xcb::toXNative(borderTop());
    strut.bottom = Xcb::toXNative(borderBottom());
    info->setFrameExtents(strut);
}

void X11Window::setClientFrameExtents(const NETStrut &strut)
{
    const QMarginsF clientFrameExtents(Xcb::fromXNative(strut.left),
                                       Xcb::fromXNative(strut.top),
                                       Xcb::fromXNative(strut.right),
                                       Xcb::fromXNative(strut.bottom));
    if (m_clientFrameExtents == clientFrameExtents) {
        return;
    }

    m_clientFrameExtents = clientFrameExtents;

    // We should resize the client when its custom frame extents are changed so
    // the logical bounds remain the same. This however means that we will send
    // several configure requests to the application upon restoring it from the
    // maximized or fullscreen state.
    moveResize(moveResizeGeometry());
}

bool X11Window::isFullScreenable() const
{
    return !isUnmanaged() && facet_x11_fullscreen(windowType(), rules()->checkFullScreen(true));
}

/**
 * Returns whether the window is minimizable or not
 */
bool X11Window::isMinimizable() const
{
    const bool shown = std::ranges::any_of(mainWindows(), &Window::isShown);
    return facet_x11_minimizable(windowType(), isSpecialWindow(), isTransient(), rules()->checkMinimize(true), shown, wantsTabFocus());
}

void X11Window::doMinimize()
{
    if (m_managed) {
        if (isMinimized()) {
            workspace()->activateNextWindow(this);
        }
    }
    updateVisibility();
    workspace()->updateMinimizedOfTransients(this);
}

void X11Window::updateVisibility()
{
    if (isUnmanaged() || isDeleted()) {
        return;
    }
    if (isHidden()) {
        info->setState(NET::Hidden, NET::Hidden);
        setSkipTaskbar(true); // Also hide from taskbar
        internalHide();
        return;
    }
    if (isHiddenByShowDesktop()) {
        return;
    }
    setSkipTaskbar(originalSkipTaskbar()); // Reset from 'hidden'
    const auto how = facet_x11_visibility(isMinimized(), workspace()->dpmsState() == Workspace::DpmsState::On,
                                          isOnCurrentDesktop(), waylandServer()->isScreenLocked(), isOnCurrentActivity());
    info->setState(how == Visibility::Hide ? NET::Hidden : NET::States(), NET::Hidden);
    switch (how) {
    case Visibility::Hide:
        internalHide();
        break;
    case Visibility::Keep:
        internalKeep();
        break;
    case Visibility::Show:
        internalShow();
        break;
    }
}

/**
 * Sets the client window's mapping state. Possible values are
 * WithdrawnState, IconicState, NormalState.
 */
void X11Window::exportMappingState(int s)
{
    Q_ASSERT(m_client != XCB_WINDOW_NONE);
    Q_ASSERT(!isDeleted() || s == XCB_ICCCM_WM_STATE_WITHDRAWN);
    if (s == XCB_ICCCM_WM_STATE_WITHDRAWN) {
        m_client.deleteProperty(atoms->wm_state);
        return;
    }
    Q_ASSERT(s == XCB_ICCCM_WM_STATE_NORMAL || s == XCB_ICCCM_WM_STATE_ICONIC);

    int32_t data[2];
    data[0] = s;
    data[1] = XCB_NONE;
    m_client.changeProperty(atoms->wm_state, atoms->wm_state, 32, 2, data);
}

void X11Window::internalShow()
{
    if (mapping_state == Mapped) {
        return;
    }
    MappingState old = mapping_state;
    mapping_state = Mapped;
    setFrameCallbackHeartbeat(false);
    if (old == Unmapped || old == Withdrawn) {
        map();
    }
    if (old == Kept) {
        workspace()->forceRestacking();
    }
}

void X11Window::internalHide()
{
    if (mapping_state == Unmapped) {
        return;
    }
    MappingState old = mapping_state;
    mapping_state = Unmapped;
    setFrameCallbackHeartbeat(false);
    if (old == Mapped || old == Kept) {
        unmap();
    }
    if (old == Kept) {
        workspace()->forceRestacking();
    }
}

void X11Window::internalKeep()
{
    if (mapping_state == Kept) {
        return;
    }
    MappingState old = mapping_state;
    mapping_state = Kept;
    setFrameCallbackHeartbeat(wantsFrameCallbackHeartbeat());
    if (old == Unmapped || old == Withdrawn) {
        map();
    }
    if (isActive()) {
        workspace()->focusToNull(); // get rid of input focus, bug #317484
    }
    workspace()->forceRestacking();
}

void X11Window::map()
{
    m_client.map();
    exportMappingState(XCB_ICCCM_WM_STATE_NORMAL);
}

void X11Window::unmap()
{
    // Note that unmapping is not racy because if the client wants to unmap the window, it will
    // call xcb_unmap_window() and then send a synthetic UnmapNotify event to the root window, see ICCCM 4.1.4.

    m_client.unmap();
    m_inflightUnmaps++;

    exportMappingState(XCB_ICCCM_WM_STATE_ICONIC);
}

bool X11Window::wantsFrameCallbackHeartbeat() const
{
    // By default, if Xwayland receives no frame callbacks from the compositor, it falls back to
    // sending present complete notify events at approximately 1Hz. Video games and other apps handle
    // this very poorly, some of them even completely freeze and remain frozen even after getting
    // brought back to foreground. The main purpose of frame callback heartbeats is to prevent
    // X11 applications breaking due to frame callback starvation.
    //
    // Note that the behavior is different for unmapped windows. In that case, Xwayland will send
    // present complete notify events at approximately 60Hz. The only problematic case is when a
    // mapped window temporarily stops getting frame callbacks.

    static bool wants = !environmentVariableBoolValue("KWIN_X11_NO_FRAME_CALLBACK_HEARTBEAT").value_or(false);
    return wants;
}

void X11Window::setFrameCallbackHeartbeat(bool enabled)
{
    if (m_frameCallbackHeartbeat == enabled) {
        return;
    }

    m_frameCallbackHeartbeat = enabled;

    if (enabled) {
        refOffscreenRendering();
    } else {
        unrefOffscreenRendering();
    }
}

void X11Window::sendClientMessage(xcb_window_t w, xcb_atom_t a, xcb_atom_t protocol, xcb_timestamp_t time, uint32_t data1, uint32_t data2, uint32_t data3)
{
    xcb_client_message_event_t ev{};
    // Every X11 event is 32 bytes (see man xcb_send_event), so XCB will copy
    // 32 unconditionally. Add a static_assert to ensure we don't disclose
    // stack memory.
    static_assert(sizeof(ev) == 32, "Would leak stack data otherwise");
    ev.response_type = XCB_CLIENT_MESSAGE;
    ev.window = w;
    ev.type = a;
    ev.format = 32;
    ev.data.data32[0] = protocol;
    ev.data.data32[1] = time;
    ev.data.data32[2] = data1;
    ev.data.data32[3] = data2;
    ev.data.data32[4] = data3;
    uint32_t eventMask = 0;
    if (w == kwinApp()->x11RootWindow()) {
        eventMask = XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT; // Magic!
    }
    xcb_send_event(kwinApp()->x11Connection(), false, w, eventMask, reinterpret_cast<const char *>(&ev));
    xcb_flush(kwinApp()->x11Connection());
}

/**
 * Returns whether the window may be closed (have a close button)
 */
bool X11Window::isCloseable() const
{
    return !isUnmanaged() && rules()->checkCloseable(m_motif.close() && !isSpecialWindow());
}

/**
 * Closes the window by either sending a delete_window message or using XKill.
 */
void X11Window::closeWindow()
{
    if (isDeleted()) {
        return;
    }
    if (!isCloseable()) {
        return;
    }

    // Update user time, because the window may create a confirming dialog.
    const xcb_timestamp_t time = kwinApp()->x11Time();
    updateUserTime(time);

    if (info->supportsProtocol(NET::DeleteWindowProtocol)) {
        sendClientMessage(window(), atoms->wm_protocols, atoms->wm_delete_window, time);
        pingWindow();
    } else { // Client will not react on wm_delete_window. We have not choice
        // but destroy his connection to the XServer.
        killWindow();
    }
}

/**
 * Kills the window via XKill
 */
void X11Window::killWindow()
{
    qCDebug(KWIN_CORE) << "X11Window::killWindow():" << window();
    if (isUnmanaged()) {
        xcb_kill_client(kwinApp()->x11Connection(), window());
    } else {
        killProcess(false);
        m_client.kill(); // Always kill this client at the server
        destroyWindow();
    }
}

/**
 * Send a ping to the window using _NET_WM_PING if possible if it
 * doesn't respond within a reasonable time, it will be killed.
 */
void X11Window::pingWindow()
{
    if (!info->supportsProtocol(NET::PingProtocol)) {
        return; // Can't ping :(
    }
    if (options->killPingTimeout() == 0) {
        return; // Turned off
    }
    if (ping_timer != nullptr) {
        return; // Pinging already
    }
    ping_timer = new QTimer(this);
    connect(ping_timer, &QTimer::timeout, this, [this]() {
        if (unresponsive()) {
            qCDebug(KWIN_CORE) << "Final ping timeout, asking to kill:" << caption();
            ping_timer->deleteLater();
            ping_timer = nullptr;
            killProcess(true, m_pingTimestamp);
            return;
        }

        qCDebug(KWIN_CORE) << "First ping timeout:" << caption();

        setUnresponsive(true);
        ping_timer->start();
    });
    ping_timer->setSingleShot(true);
    // we'll run the timer twice, at first we'll desaturate the window
    // and the second time we'll show the "do you want to kill" prompt
    ping_timer->start(options->killPingTimeout() / 2);
    m_pingTimestamp = kwinApp()->x11Time();
    rootInfo()->sendPing(window(), m_pingTimestamp);
}

void X11Window::gotPing(xcb_timestamp_t timestamp)
{
    // Just plain compare is not good enough because of 64bit and truncating and whatnot
    if (NET::timestampCompare(timestamp, m_pingTimestamp) != 0) {
        return;
    }
    delete ping_timer;
    ping_timer = nullptr;

    setUnresponsive(false);

    if (m_killPrompt) {
        m_killPrompt->quit();
    }
}

void X11Window::killProcess(bool ask, xcb_timestamp_t timestamp)
{
    if (m_killPrompt && m_killPrompt->isRunning()) {
        return;
    }
    Q_ASSERT(!ask || timestamp != XCB_TIME_CURRENT_TIME);
    pid_t processId = pid();
    if (processId <= 0 || clientMachine()->hostName().isEmpty()) { // Needed properties missing
        return;
    }
    qCDebug(KWIN_CORE) << "Kill process:" << processId << "(" << clientMachine()->hostName() << ")";
    if (!ask) {
        if (!clientMachine()->isLocal()) {
            QStringList lst;
            lst << clientMachine()->hostName() << QStringLiteral("kill") << QString::number(processId);
            QProcess::startDetached(QStringLiteral("xon"), lst);
        } else {
            ::kill(processId, SIGTERM);
        }
    } else {
        if (!m_killPrompt) {
            m_killPrompt = std::make_unique<KillPrompt>(this);
        }
        m_killPrompt->start(timestamp);
    }
}

void X11Window::doSetKeepAbove()
{
    if (isDeleted()) {
        return;
    }
    info->setState(keepAbove() ? NET::KeepAbove : NET::States(), NET::KeepAbove);
}

void X11Window::doSetKeepBelow()
{
    if (isDeleted()) {
        return;
    }
    info->setState(keepBelow() ? NET::KeepBelow : NET::States(), NET::KeepBelow);
}

void X11Window::doSetSkipTaskbar()
{
    if (isDeleted()) {
        return;
    }
    info->setState(skipTaskbar() ? NET::SkipTaskbar : NET::States(), NET::SkipTaskbar);
}

void X11Window::doSetSkipPager()
{
    if (isDeleted()) {
        return;
    }
    info->setState(skipPager() ? NET::SkipPager : NET::States(), NET::SkipPager);
}

void X11Window::doSetSkipSwitcher()
{
    if (isDeleted()) {
        return;
    }
    info->setState(skipSwitcher() ? NET::SkipSwitcher : NET::States(), NET::SkipSwitcher);
}

void X11Window::doSetDesktop()
{
    if (isDeleted()) {
        return;
    }
    updateVisibility();
}

void X11Window::doSetDemandsAttention()
{
    if (isDeleted()) {
        return;
    }
    info->setState(isDemandingAttention() ? NET::DemandsAttention : NET::States(), NET::DemandsAttention);
}

void X11Window::doSetHidden()
{
    if (isDeleted()) {
        return;
    }
    updateVisibility();
}

void X11Window::doSetHiddenByShowDesktop()
{
    if (isDeleted()) {
        return;
    }
    updateVisibility();
}

void X11Window::doSetModal()
{
    if (isDeleted()) {
        return;
    }
    info->setState(isModal() ? NET::Modal : NET::States(), NET::Modal);
}

void X11Window::doSetOnActivities(const QStringList &activityList)
{
#if KWIN_BUILD_ACTIVITIES
    if (isDeleted()) {
        return;
    }
    if (activityList.isEmpty()) {
        const QByteArray nullUuid = Activities::nullUuid().toUtf8();
        m_client.changeProperty(atoms->activities, XCB_ATOM_STRING, 8, nullUuid.length(), nullUuid.constData());
    } else {
        QByteArray joined = activityList.join(QStringLiteral(",")).toLatin1();
        m_client.changeProperty(atoms->activities, XCB_ATOM_STRING, 8, joined.length(), joined.constData());
    }
#endif
}

void X11Window::updateActivities(bool includeTransients)
{
    Window::updateActivities(includeTransients);
    if (!m_activityUpdatesBlocked) {
        updateVisibility();
    }
}

/**
 * Returns the list of activities the client window is on.
 * if it's on all activities, the list will be empty.
 * Don't use this, use isOnActivity() and friends (from class Window)
 */
QStringList X11Window::activities() const
{
    if (sessionActivityOverride) {
        return QStringList();
    }
    return Window::activities();
}

/**
 * Performs the actual focusing of the window using XSetInputFocus and WM_TAKE_FOCUS
 */
void X11Window::takeFocus()
{
    const bool effectiveAcceptFocus = rules()->checkAcceptFocus(info->input());
    const bool effectiveTakeFocus = rules()->checkAcceptFocus(info->supportsProtocol(NET::TakeFocusProtocol));
    Q_ASSERT(effectiveAcceptFocus || effectiveTakeFocus);

    if (effectiveAcceptFocus) {
        const xcb_void_cookie_t cookie = xcb_set_input_focus(kwinApp()->x11Connection(), XCB_INPUT_FOCUS_POINTER_ROOT, m_client, XCB_TIME_CURRENT_TIME);
        workspace()->setX11FocusSerial(cookie.sequence);
    }

    if (effectiveTakeFocus) {
        sendClientMessage(window(), atoms->wm_protocols, atoms->wm_take_focus, kwinApp()->x11Time());
    }
}

/**
 * Returns whether the window provides context help or not. If it does,
 * you should show a help menu item or a help button like '?' and call
 * contextHelp() if this is invoked.
 *
 * \sa contextHelp()
 */
bool X11Window::providesContextHelp() const
{
    return info->supportsProtocol(NET::ContextHelpProtocol);
}

/**
 * Invokes context help on the window. Only works if the window
 * actually provides context help.
 *
 * \sa providesContextHelp()
 */
void X11Window::showContextHelp()
{
    if (info->supportsProtocol(NET::ContextHelpProtocol)) {
        sendClientMessage(window(), atoms->wm_protocols, atoms->net_wm_context_help, kwinApp()->x11Time());
    }
}

/**
 * Fetches the window's caption (WM_NAME property). It will be
 * stored in the client's caption().
 */
void X11Window::fetchName()
{
    setCaption(readName());
}

static inline QString readNameProperty(xcb_window_t w, xcb_atom_t atom)
{
    const auto cookie = xcb_icccm_get_text_property_unchecked(kwinApp()->x11Connection(), w, atom);
    xcb_icccm_get_text_property_reply_t reply;
    if (xcb_icccm_get_wm_name_reply(kwinApp()->x11Connection(), cookie, &reply, nullptr)) {
        QString retVal;
        if (reply.encoding == atoms->utf8_string) {
            retVal = QString::fromUtf8(QByteArray(reply.name, reply.name_len));
        } else if (reply.encoding == XCB_ATOM_STRING) {
            retVal = QString::fromLatin1(QByteArray(reply.name, reply.name_len));
        }
        xcb_icccm_get_text_property_reply_wipe(&reply);
        return retVal.simplified();
    }
    return QString();
}

QString X11Window::readName() const
{
    if (info->name() && info->name()[0] != '\0') {
        return QString::fromUtf8(info->name()).simplified();
    } else {
        return readNameProperty(window(), XCB_ATOM_WM_NAME);
    }
}

// The list is taken from https://www.unicode.org/reports/tr9/ (#154840)
static const QChar LRM(0x200E);

void X11Window::setCaption(const QString &_s, bool force)
{
    QString s(_s);
    for (int i = 0; i < s.length();) {
        if (!s[i].isPrint()) {
            if (QChar(s[i]).isHighSurrogate() && i + 1 < s.length() && QChar(s[i + 1]).isLowSurrogate()) {
                const uint uc = QChar::surrogateToUcs4(s[i], s[i + 1]);
                if (!QChar::isPrint(uc)) {
                    s.remove(i, 2);
                } else {
                    i += 2;
                }
                continue;
            }
            s.remove(i, 1);
            continue;
        }
        ++i;
    }
    const bool changed = (s != cap_normal);
    if (!force && !changed) {
        return;
    }
    cap_normal = s;

    bool was_suffix = (!cap_suffix.isEmpty());
    cap_suffix.clear();
    QString machine_suffix;
    if (!options->condensedTitle()) { // machine doesn't qualify for "clean"
        if (clientMachine()->hostName() != ClientMachine::localhost() && !clientMachine()->isLocal()) {
            machine_suffix = QLatin1StringView(" <@") + clientMachine()->hostName() + QLatin1Char('>') + LRM;
        }
    }
    QString shortcut_suffix = shortcutCaptionSuffix();
    cap_suffix = machine_suffix + shortcut_suffix;
    if ((was_suffix && cap_suffix.isEmpty()) || force) {
        // If it was new window, it may have old value still set, if the window is reused
        info->setVisibleName("");
        info->setVisibleIconName("");
    } else if (!cap_suffix.isEmpty() && !cap_iconic.isEmpty()) {
        // Keep the same suffix in iconic name if it's set
        info->setVisibleIconName(QString(cap_iconic + cap_suffix).toUtf8().constData());
    }

    if (changed) {
        Q_EMIT captionNormalChanged();
    }
    Q_EMIT captionChanged();
}

void X11Window::updateCaption()
{
    setCaption(cap_normal, true);
}

void X11Window::fetchIconicName()
{
    QString s;
    if (info->iconName() && info->iconName()[0] != '\0') {
        s = QString::fromUtf8(info->iconName());
    } else {
        s = readNameProperty(window(), XCB_ATOM_WM_ICON_NAME);
    }
    if (s != cap_iconic) {
        bool was_set = !cap_iconic.isEmpty();
        cap_iconic = s;
        if (!cap_suffix.isEmpty()) {
            if (!cap_iconic.isEmpty()) { // Keep the same suffix in iconic name if it's set
                info->setVisibleIconName(QString(s + cap_suffix).toUtf8().constData());
            } else if (was_set) {
                info->setVisibleIconName("");
            }
        }
    }
}

void X11Window::getMotifHints()
{
    const bool wasClosable = isCloseable();
    if (m_managed) { // only on property change, initial read is prefetched
        m_motif.fetch();
    }
    m_motif.read();

    if (m_motif.hasDecorationsFlag()) {
        m_wantsNoDecoration = m_motif.noDecorations();
    }

    // mminimize; - Ignore, bogus - E.g. shading or sending to another desktop is "minimizing" too
    // mmaximize; - Ignore, bogus - Maximizing is basically just resizing
    const bool closabilityChanged = wasClosable != isCloseable();
    if (isManaged()) {
        updateDecoration(true); // Check if noborder state has changed
    }
    if (closabilityChanged) {
        Q_EMIT closeableChanged(isCloseable());
    }
}

void X11Window::getIcons()
{
    if (isUnmanaged()) {
        return;
    }
    // First read icons from the window itself
    const QString themedIconName = iconFromDesktopFile();
    if (!themedIconName.isEmpty()) {
        setIcon(QIcon::fromTheme(themedIconName));
        return;
    }
    QIcon icon;
    auto readIcon = [this, &icon](int size, bool scale = true) {
        const QPixmap pix = KX11Extras::icon(window(), size, size, scale, KX11Extras::NETWM | KX11Extras::WMHints, info);
        if (!pix.isNull()) {
            icon.addPixmap(pix);
        }
    };
    readIcon(16);
    readIcon(32);
    readIcon(48, false);
    readIcon(64, false);
    readIcon(128, false);
    if (icon.isNull()) {
        // Then try window group
        icon = group()->icon();
    }
    if (icon.isNull() && isTransient()) {
        // Then mainwindows
        auto mainwindows = mainWindows();
        for (auto it = mainwindows.constBegin(); it != mainwindows.constEnd() && icon.isNull(); ++it) {
            if (!(*it)->icon().isNull()) {
                icon = (*it)->icon();
                break;
            }
        }
    }
    if (icon.isNull()) {
        // And if nothing else, load icon from classhint or xapp icon
        icon.addPixmap(KX11Extras::icon(window(), 32, 32, true, KX11Extras::ClassHint | KX11Extras::XApp, info));
        icon.addPixmap(KX11Extras::icon(window(), 16, 16, true, KX11Extras::ClassHint | KX11Extras::XApp, info));
        icon.addPixmap(KX11Extras::icon(window(), 64, 64, false, KX11Extras::ClassHint | KX11Extras::XApp, info));
        icon.addPixmap(KX11Extras::icon(window(), 128, 128, false, KX11Extras::ClassHint | KX11Extras::XApp, info));
    }
    setIcon(icon);
}

void X11Window::getSyncCounter()
{
    if (!Xcb::Extensions::self()->isSyncAvailable()) {
        return;
    }

    static bool noXsync = qEnvironmentVariableIntValue("KWIN_X11_NO_SYNC_REQUEST") == 1;
    if (noXsync) {
        return;
    }

    Xcb::Property syncProp(false, window(), atoms->net_wm_sync_request_counter, XCB_ATOM_CARDINAL, 0, 1);
    const xcb_sync_counter_t counter = syncProp.value<xcb_sync_counter_t>().value_or(XCB_NONE);
    if (counter != XCB_NONE) {
        m_syncRequest.enabled = true;
        m_syncRequest.counter = counter;
        m_syncRequest.value.hi = 0;
        m_syncRequest.value.lo = 0;
        auto *c = kwinApp()->x11Connection();
        xcb_sync_set_counter(c, m_syncRequest.counter, m_syncRequest.value);
        if (m_syncRequest.alarm == XCB_NONE) {
            const uint32_t mask = XCB_SYNC_CA_COUNTER | XCB_SYNC_CA_VALUE_TYPE | XCB_SYNC_CA_TEST_TYPE | XCB_SYNC_CA_EVENTS;
            const uint32_t values[] = {
                m_syncRequest.counter,
                XCB_SYNC_VALUETYPE_RELATIVE,
                XCB_SYNC_TESTTYPE_POSITIVE_TRANSITION,
                1};
            m_syncRequest.alarm = xcb_generate_id(c);
            auto cookie = xcb_sync_create_alarm_checked(c, m_syncRequest.alarm, mask, values);
            UniqueCPtr<xcb_generic_error_t> error(xcb_request_check(c, cookie));
            if (error) {
                m_syncRequest.alarm = XCB_NONE;
            } else {
                xcb_sync_change_alarm_value_list_t value{};
                value.value.hi = 0;
                value.value.lo = 1;
                value.delta.hi = 0;
                value.delta.lo = 1;
                xcb_sync_change_alarm_aux(c, m_syncRequest.alarm, XCB_SYNC_CA_DELTA | XCB_SYNC_CA_VALUE, &value);
            }
        }
    }
}

static Sync syncState(const X11Window::SyncRequest &request)
{
    return {request.value.hi, request.value.lo, request.enabled, request.pending, request.acked, request.interactiveResize};
}

/**
 * Send the client a _NET_SYNC_REQUEST
 */
void X11Window::sendSyncRequest()
{
    auto sync = syncState(m_syncRequest);
    const int timeout = facet_x11_send(sync, isInteractiveResize());
    if (!timeout) {
        return;
    }

    if (!m_syncRequest.timeout) {
        m_syncRequest.timeout = new QTimer(this);
        m_syncRequest.timeout->setSingleShot(true);
        connect(m_syncRequest.timeout, &QTimer::timeout, this, &X11Window::ackSyncTimeout);
    }
    m_syncRequest.timeout->start(timeout);
    m_syncRequest.value = {sync.high, sync.low};

    setAllowCommits(false);
    sendClientMessage(window(), atoms->wm_protocols, atoms->net_wm_sync_request, kwinApp()->x11Time(),
                      m_syncRequest.value.lo, m_syncRequest.value.hi);
    m_syncRequest.pending = sync.pending;
    m_syncRequest.interactiveResize = sync.resizing;
}

bool X11Window::wantsInput() const
{
    return rules()->checkAcceptFocus(acceptsFocus() || info->supportsProtocol(NET::TakeFocusProtocol)) && isClient();
}

bool X11Window::acceptsFocus() const
{
    return info->input() && isClient();
}

void X11Window::doSetQuickTileMode()
{
    commitTile(requestedTile());
}

void X11Window::updateAllowedActions(bool force)
{
    if (!isManaged() && !force) {
        return;
    }
    const NET::Actions old_allowed_actions = allowed_actions;
    allowed_actions = NET::Actions::fromInt(facet_x11_actions(isMovable(), isResizable(), isMinimizable(), isMaximizable(), isFullScreenable(), isCloseable()));
    if (old_allowed_actions == allowed_actions) {
        return;
    }
    // TODO: This could be delayed and compressed - It's only for pagers etc. anyway
    info->setAllowedActions(allowed_actions);
    // ONLY if relevant features have changed (and the window didn't just get/loose moveresize for maximization state changes)
    const NET::Actions relevant = ~(NET::ActionMove | NET::ActionResize);
    if ((allowed_actions & relevant) != (old_allowed_actions & relevant)) {
        if ((allowed_actions & NET::ActionMinimize) != (old_allowed_actions & NET::ActionMinimize)) {
            Q_EMIT minimizeableChanged(allowed_actions & NET::ActionMinimize);
        }
        if ((allowed_actions & NET::ActionMax) != (old_allowed_actions & NET::ActionMax)) {
            Q_EMIT maximizeableChanged(allowed_actions & NET::ActionMax);
        }
        if ((allowed_actions & NET::ActionClose) != (old_allowed_actions & NET::ActionClose)) {
            Q_EMIT closeableChanged(allowed_actions & NET::ActionClose);
        }
    }
}

Xcb::StringProperty X11Window::fetchActivities() const
{
#if KWIN_BUILD_ACTIVITIES
    return Xcb::StringProperty(window(), atoms->activities);
#else
    return Xcb::StringProperty();
#endif
}

void X11Window::readActivities(Xcb::StringProperty &property)
{
#if KWIN_BUILD_ACTIVITIES
    QString prop = QString::fromUtf8(property);
    activitiesDefined = !prop.isEmpty();

    if (prop == Activities::nullUuid()) {
        // copied from setOnAllActivities to avoid a redundant XChangeProperty.
        if (!m_activityList.isEmpty()) {
            m_activityList.clear();
            updateActivities(true);
        }
        return;
    }
    if (prop.isEmpty()) {
        // note: this makes it *act* like it's on all activities but doesn't set the property to 'ALL'
        if (!m_activityList.isEmpty()) {
            m_activityList.clear();
            updateActivities(true);
        }
        return;
    }

    const QStringList newActivitiesList = prop.split(u',');

    if (newActivitiesList == m_activityList) {
        return; // expected change, it's ok.
    }

    setOnActivities(newActivitiesList);
#endif
}

void X11Window::checkActivities()
{
#if KWIN_BUILD_ACTIVITIES
    Xcb::StringProperty property = fetchActivities();
    readActivities(property);
#endif
}

void X11Window::setSessionActivityOverride(bool needed)
{
    sessionActivityOverride = needed;
    updateActivities(false);
}

Xcb::StringProperty X11Window::fetchPreferredColorScheme() const
{
    return Xcb::StringProperty(m_client, atoms->kde_color_sheme);
}

QString X11Window::readPreferredColorScheme(Xcb::StringProperty &property) const
{
    return rules()->checkDecoColor(QString::fromUtf8(property));
}

QString X11Window::preferredColorScheme() const
{
    Xcb::StringProperty property = fetchPreferredColorScheme();
    return readPreferredColorScheme(property);
}

bool X11Window::isClient() const
{
    return !m_unmanaged;
}

bool X11Window::isUnmanaged() const
{
    return m_unmanaged;
}

WindowType X11Window::windowType() const
{
    if (m_unmanaged) {
        return WindowType(info->windowType(SUPPORTED_UNMANAGED_WINDOW_TYPES_MASK));
    }

    // Dialogs of old programs have a parent and no type. This is more or less suggested in the NETWM spec.
    const auto type = WindowType(info->windowType(SUPPORTED_MANAGED_WINDOW_TYPES_MASK));
    return type != WindowType::Unknown ? type : isTransient() ? WindowType::Dialog : WindowType::Normal;
}

xcb_window_t X11Window::window() const
{
    return m_client;
}

// Our frame around the window, or the shadow that the program draws inside of it
static Frame frameAround(const Window *window, const QMarginsF &extents)
{
    const auto ours = window->isDecorated() ? window->decoration() : nullptr;
    return {ours ? QMarginsF(ours->borderLeft(), ours->borderTop(), ours->borderRight(), ours->borderBottom()) : extents, kwinApp()->xwaylandScale(), ours != nullptr};
}

QPointF X11Window::framePosToClientPos(const QPointF &point) const
{
    return facet_x11_position(frameAround(this, m_clientFrameExtents), point, true);
}

QPointF X11Window::nextFramePosToClientPos(const QPointF &point) const
{
    return framePosToClientPos(point);
}

QPointF X11Window::clientPosToFramePos(const QPointF &point) const
{
    return facet_x11_position(frameAround(this, m_clientFrameExtents), point, false);
}

QPointF X11Window::nextClientPosToFramePos(const QPointF &point) const
{
    return clientPosToFramePos(point);
}

QSizeF X11Window::frameSizeToClientSize(const QSizeF &size) const
{
    return facet_x11_size(frameAround(this, m_clientFrameExtents), size, true);
}

QSizeF X11Window::nextFrameSizeToClientSize(const QSizeF &size) const
{
    return frameSizeToClientSize(size);
}

QSizeF X11Window::clientSizeToFrameSize(const QSizeF &size) const
{
    return facet_x11_size(frameAround(this, m_clientFrameExtents), size, false);
}

QSizeF X11Window::nextClientSizeToFrameSize(const QSizeF &size) const
{
    return clientSizeToFrameSize(size);
}

RectF X11Window::nextFrameRectToBufferRect(const RectF &rect) const
{
    return nextFrameRectToClientRect(rect);
}

pid_t X11Window::pid() const
{
    return m_pid;
}

QString X11Window::windowRole() const
{
    return QString::fromLatin1(info->windowRole());
}

bool X11Window::belongsToSameApplication(const Window *other, SameApplicationChecks checks) const
{
    const X11Window *c2 = dynamic_cast<const X11Window *>(other);
    if (!c2) {
        return false;
    }
    return X11Window::belongToSameApplication(this, c2, checks);
}

QSizeF X11Window::resizeIncrements() const
{
    return Xcb::fromXNative(m_geometryHints.resizeIncrements());
}

Xcb::StringProperty X11Window::fetchApplicationMenuServiceName() const
{
    return Xcb::StringProperty(m_client, atoms->kde_net_wm_appmenu_service_name);
}

void X11Window::readApplicationMenuServiceName(Xcb::StringProperty &property)
{
    updateApplicationMenuServiceName(QString::fromUtf8(property));
}

void X11Window::checkApplicationMenuServiceName()
{
    Xcb::StringProperty property = fetchApplicationMenuServiceName();
    readApplicationMenuServiceName(property);
}

Xcb::StringProperty X11Window::fetchApplicationMenuObjectPath() const
{
    return Xcb::StringProperty(m_client, atoms->kde_net_wm_appmenu_object_path);
}

void X11Window::readApplicationMenuObjectPath(Xcb::StringProperty &property)
{
    updateApplicationMenuObjectPath(QString::fromUtf8(property));
}

void X11Window::checkApplicationMenuObjectPath()
{
    Xcb::StringProperty property = fetchApplicationMenuObjectPath();
    readApplicationMenuObjectPath(property);
}

void X11Window::ackSync()
{
    auto sync = syncState(m_syncRequest);
    const bool resume = facet_x11_ack(sync);
    m_syncRequest.pending = sync.pending;
    m_syncRequest.enabled = sync.enabled;
    m_syncRequest.acked = sync.acked;
    if (!resume) {
        return;
    }
    if (m_syncRequest.timeout) {
        m_syncRequest.timeout->stop();
    }

    setAllowCommits(true);
}

void X11Window::ackSyncTimeout()
{
    // If a sync request times out, disable XSync temporarily until the client comes back to its senses.
    m_syncRequest.enabled = false;

    finishSync();
    setAllowCommits(true);
}

void X11Window::finishSync()
{
    if (m_syncRequest.interactiveResize) {
        m_syncRequest.interactiveResize = false;

        moveResize(moveResizeGeometry());
    }

    m_syncRequest.acked = false;
}

bool X11Window::belongToSameApplication(const X11Window *c1, const X11Window *c2, SameApplicationChecks checks)
{
    const auto identity = [](const X11Window *c) -> Identity {
        return {c->window(), c->wmClientLeader(), c->pid()};
    };
    const bool related = c1 == c2 || c1->group() == c2->group()
        || (c1->isTransient() && c2->hasTransient(c1, true)) || (c2->isTransient() && c1->hasTransient(c2, true));
    const auto match = facet_x11_compare(identity(c1), identity(c2), related, checks.testFlag(SameApplicationCheck::AllowCrossProcesses),
                                         c1->wmClientMachine(false) == c2->wmClientMachine(false), c1->resourceClass() == c2->resourceClass());
    return match == Match::Same || (match == Match::Roles && sameAppWindowRoleMatch(c1, c2, checks.testFlag(SameApplicationCheck::RelaxedForActive)));
}

bool X11Window::sameAppWindowRoleMatch(const X11Window *c1, const X11Window *c2, bool active_hack)
{
    const auto main = [](const X11Window *window) {
        while (auto parent = dynamic_cast<const X11Window *>(window->transientFor())) {
            window = parent;
        }
        return window;
    };
    c1 = main(c1);
    if (!c1->groupTransient()) {
        c2 = main(c2);
    }
    return facet_x11_roles(c1->groupTransient() || c2->groupTransient(), c1->group() == c2->group(), c1 == c2,
                           c1->windowRole().contains('#') && c2->windowRole().contains('#'), active_hack, c1->isActive() || c2->isActive());
}

/*

 Transiency stuff: ICCCM 4.1.2.6, NETWM 7.3

 WM_TRANSIENT_FOR is basically means "this is my mainwindow".
 For NET::Unknown windows, transient windows are considered to be NET::Dialog
 windows, for compatibility with non-NETWM clients. KWin may adjust the value
 of this property in some cases (window pointing to itself or creating a loop,
 keeping NET::Splash windows above other windows from the same app, etc.).

 X11Window::transient_for_id is the value of the WM_TRANSIENT_FOR property, after
 possibly being adjusted by KWin. X11Window::transient_for points to the Client
 this Client is transient for, or is NULL. If X11Window::transient_for_id is
 pointing to the root window, the window is considered to be transient
 for the whole window group, as suggested in NETWM 7.3.

 In the case of group transient window, X11Window::transient_for is NULL,
 and X11Window::groupTransient() returns true. Such window is treated as
 if it were transient for every window in its window group that has been
 mapped _before_ it (or, to be exact, was added to the same group before it).
 Otherwise two group transients can create loops, which can lead very very
 nasty things (bug #67914 and all its dupes).

 X11Window::original_transient_for_id is the value of the property, which
 may be different if X11Window::transient_for_id if e.g. forcing NET::Splash
 to be kept on top of its window group, or when the mainwindow is not mapped
 yet, in which case the window is temporarily made group transient,
 and when the mainwindow is mapped, transiency is re-evaluated.

 This can get a bit complicated with with e.g. two Konqueror windows created
 by the same process. They should ideally appear like two independent applications
 to the user. This should be accomplished by all windows in the same process
 having the same window group (needs to be changed in Qt at the moment), and
 using non-group transients pointing to their relevant mainwindow for toolwindows
 etc. KWin should handle both group and non-group transient dialogs well.

 In other words:
 - non-transient windows     : isTransient() == false
 - normal transients         : transientFor() != NULL
 - group transients          : groupTransient() == true

 - list of mainwindows       : mainClients()  (call once and loop over the result)
 - list of transients        : transients()
 - every window in the group : group()->members()
*/

Xcb::TransientFor X11Window::fetchTransient() const
{
    return Xcb::TransientFor(window());
}

void X11Window::readTransientProperty(Xcb::TransientFor &transientFor)
{
    const auto newTransientForId = transientFor.getTransientFor();
    m_originalTransientForId = newTransientForId.value_or(XCB_WINDOW_NONE);
    setTransient(verifyTransientFor(m_originalTransientForId, newTransientForId.has_value()));
}

void X11Window::readTransient()
{
    if (isUnmanaged()) {
        return;
    }
    Xcb::TransientFor transientFor = fetchTransient();
    readTransientProperty(transientFor);
}

void X11Window::setTransient(xcb_window_t new_transient_for_id)
{
    if (new_transient_for_id != m_transientForId) {
        removeFromMainClients();
        X11Window *transient_for = nullptr;
        m_transientForId = new_transient_for_id;
        if (m_transientForId != XCB_WINDOW_NONE && !groupTransient()) {
            transient_for = workspace()->findClient(m_transientForId);
            Q_ASSERT(transient_for != nullptr); // verifyTransient() had to check this
            transient_for->addTransient(this);
        } // checkGroup() will check 'check_active_modal'
        setTransientFor(transient_for);
        checkGroup(nullptr, true); // force, because transiency has changed
        updateLayer();
        Q_EMIT transientChanged();
    }
}

void X11Window::removeFromMainClients()
{
    if (transientFor()) {
        transientFor()->removeTransient(this);
    }
    if (groupTransient()) {
        for (auto it = group()->members().constBegin(); it != group()->members().constEnd(); ++it) {
            (*it)->removeTransient(this);
        }
    }
}

// *sigh* this transiency handling is madness :(
// This one is called when destroying/releasing a window.
// It makes sure this client is removed from all grouping
// related lists.
void X11Window::cleanGrouping()
{
    // We want to break parent-child relationships, but preserve stacking
    // order constraints at the same time for window closing animations.

    if (transientFor()) {
        transientFor()->removeTransientFromList(this);
        setTransientFor(nullptr);
    }

    if (groupTransient()) {
        const auto members = group()->members();
        for (Window *member : members) {
            member->removeTransientFromList(this);
        }
    }

    const auto children = transients();
    for (Window *transient : children) {
        removeTransientFromList(transient);
        transient->setTransientFor(nullptr);
    }

    group()->removeMember(this);
    in_group = nullptr;
    m_transientForId = XCB_WINDOW_NONE;
}

// Windows and their dialogs, by their place in a list. It grows while it's read, until it has everything that hangs together.
struct TransientGraph
{
    std::vector<const X11Window *> windows;
    std::vector<Node> nodes;
    std::vector<Link> links;

    size_t add(const X11Window *window)
    {
        if (!window) {
            return SIZE_MAX;
        }
        const size_t index = std::ranges::find(windows, window) - windows.begin();
        if (index == windows.size()) {
            windows.push_back(window);
        }
        return index;
    }

    void read()
    {
        for (size_t i = 0; i < windows.size(); ++i) {
            const auto window = windows[i];
            const size_t begin = links.size();
            for (auto child : window->transients()) {
                if (auto x11 = dynamic_cast<const X11Window *>(child)) {
                    links.push_back({add(x11), false});
                }
            }
            nodes.push_back({add(dynamic_cast<const X11Window *>(window->transientFor())), uintptr_t(window->group()),
                             window->isTransient(), window->groupTransient(), begin, links.size()});
        }
    }
};

// Make sure that no group transient is considered transient for a window that is (directly or indirectly) transient for it.
// Loops without group transients are checked in verifyTransientFor().
void X11Window::checkGroupTransients()
{
    const auto &members = group()->members();
    TransientGraph graph;
    graph.windows.assign(members.begin(), members.end());
    graph.read();
    facet_x11_prune(graph.nodes.data(), graph.nodes.size(), graph.links.data(), graph.links.size(), members.size());
    for (size_t i = 0; i < graph.nodes.size(); ++i) {
        for (size_t j = graph.nodes[i].begin; j < graph.nodes[i].end; ++j) {
            if (graph.links[j].removed) {
                // don't use removeTransient(), that would modify the transient too
                const_cast<X11Window *>(graph.windows[i])->removeTransientFromList(const_cast<X11Window *>(graph.windows[graph.links[j].child]));
            }
        }
    }
}

/**
 * Check that the window is not transient for itself, and similar nonsense.
 */
xcb_window_t X11Window::verifyTransientFor(xcb_window_t hint, bool set)
{
    const auto root = kwinApp()->x11RootWindow();
    xcb_window_t id = hint;
    if (id == window()) {
        qCWarning(KWIN_CORE) << "Client " << this << " has WM_TRANSIENT_FOR pointing to itself.";
        id = root;
    }
    // Only the X server knows which top level window contains an embedded window.
    while (id != XCB_WINDOW_NONE && id != root && !workspace()->findClient(id)) {
        Xcb::Tree tree(id);
        if (tree.isNull()) {
            break;
        }
        id = tree->parent;
    }
    xcb_window_t chain[20];
    size_t count = 0;
    while (id != XCB_WINDOW_NONE && id != root && count < std::size(chain)) {
        auto client = workspace()->findClient(id);
        if (!client) {
            break;
        }
        chain[count++] = id;
        id = client->m_transientForId;
    }
    const auto result = facet_x11_verify(window(), root, hint, set, isSplash(), chain, count);
    if (result.cycle) {
        qCWarning(KWIN_CORE) << "Client " << this << " caused WM_TRANSIENT_FOR loop.";
    }
    if (result.property != m_originalTransientForId) {
        Xcb::setTransientFor(window(), result.property);
    }
    return result.parent;
}

void X11Window::addTransient(Window *cl)
{
    Window::addTransient(cl);
    if (workspace()->activeWindow() == this && cl->isModal()) {
        check_active_modal = true;
    }
}

// A new window has been mapped. Check if it's not a mainwindow for this already existing window.
void X11Window::checkTransient(xcb_window_t w)
{
    if (m_originalTransientForId != w) {
        return;
    }
    w = verifyTransientFor(w, true);
    setTransient(w);
}

// returns true if cl is the transient_for window for this client,
// or recursively the transient_for window
bool X11Window::hasTransient(const Window *cl, bool indirect) const
{
    if (const X11Window *c = dynamic_cast<const X11Window *>(cl)) {
        // checkGroupTransients() uses this to break loops, so hasTransient() must detect them
        QList<const X11Window *> set;
        return hasTransientInternal(c, indirect, set);
    }
    return false;
}

bool X11Window::hasTransientInternal(const X11Window *cl, bool indirect, QList<const X11Window *> &) const
{
    // A direct query needs no graph. The visited set for indirect searches lives in Rust.
    if (auto parent = dynamic_cast<const X11Window *>(cl->transientFor())) {
        if (!indirect || parent == this) {
            return parent == this;
        }
    } else {
        if (!cl->isTransient() || cl->group() != group()) {
            return false;
        }
        if (!indirect || transients().contains(cl)) {
            return transients().contains(cl);
        }
    }
    TransientGraph graph;
    const auto parent = graph.add(this);
    const auto child = graph.add(cl);
    graph.read();
    return facet_x11_has(graph.nodes.data(), graph.nodes.size(), graph.links.data(), graph.links.size(), parent, child);
}

QList<Window *> X11Window::mainWindows() const
{
    if (!isTransient()) {
        return QList<Window *>();
    }
    if (const Window *t = transientFor()) {
        return QList<Window *>{const_cast<Window *>(t)};
    }
    QList<Window *> result;
    Q_ASSERT(group());
    for (auto it = group()->members().constBegin(); it != group()->members().constEnd(); ++it) {
        if ((*it)->hasTransient(this, false)) {
            result.append(*it);
        }
    }
    return result;
}

// X11Window::window_group only holds the contents of the hint,
// but it should be used only to find the group, not for anything else
// Argument is only when some specific group needs to be set.
void X11Window::checkGroup(Group *set_group, bool force)
{
    Group *old_group = in_group;
    if (old_group != nullptr) {
        old_group->ref(); // turn off automatic deleting
    }
    // A dialog goes where its parent is, even if another program provides it. Without a parent and a group of its own,
    // a window joins the others with the same client leader.
    auto parent = qobject_cast<X11Window *>(transientFor());
    const auto leader = info->groupLeader();
    Group *new_group = set_group ? set_group : parent ? parent->group() : leader ? workspace()->findGroup(leader) : workspace()->findClientLeaderGroup(this);
    if (new_group == nullptr) { // doesn't exist yet
        new_group = new Group(leader);
    }
    if (new_group != in_group) {
        if (in_group != nullptr) {
            in_group->removeMember(this);
        }
        in_group = new_group;
        in_group->addMember(this);
    }
    if (in_group != old_group || force) {
        for (auto it = transients().constBegin(); it != transients().constEnd();) {
            auto *c = *it;
            // group transients in the old group are no longer transient for it
            if (c->groupTransient() && c->group() != group()) {
                removeTransientFromList(c);
                it = transients().constBegin(); // restart, just in case something more has changed with the list
            } else {
                ++it;
            }
        }
        if (groupTransient()) {
            // no longer transient for ones in the old group
            if (old_group != nullptr) {
                for (auto it = old_group->members().constBegin(); it != old_group->members().constEnd(); ++it) {
                    (*it)->removeTransient(this);
                }
            }
            // and make transient for all in the new group
            for (auto it = group()->members().constBegin(); it != group()->members().constEnd(); ++it) {
                if (*it == this) {
                    break; // this means the window is only transient for windows mapped before it
                }
                (*it)->addTransient(this);
            }
        }
        // group transient splashscreens should be transient even for windows
        // in group mapped later
        for (auto it = group()->members().constBegin(); it != group()->members().constEnd(); ++it) {
            if (!(*it)->isSplash()) {
                continue;
            }
            if (!(*it)->groupTransient()) {
                continue;
            }
            if (*it == this || hasTransient(*it, true)) { // TODO indirect?
                continue;
            }
            addTransient(*it);
        }
    }
    if (old_group != nullptr) {
        old_group->deref(); // can be now deleted if empty
    }
    checkGroupTransients();
    checkActiveModal();
    updateLayer();
}

// used by Workspace::findClientLeaderGroup()
void X11Window::changeClientLeaderGroup(Group *gr)
{
    // transientFor() != NULL are in the group of their mainwindow, so keep them there
    if (transientFor() != nullptr) {
        return;
    }
    // also don't change the group for window which have group set
    if (info->groupLeader()) {
        return;
    }
    checkGroup(gr); // change group
}

bool X11Window::check_active_modal = false;

void X11Window::checkActiveModal()
{
    // if the active window got new modal transient, activate it.
    // cannot be done in AddTransient(), because there may temporarily
    // exist loops, breaking findModal
    X11Window *check_modal = dynamic_cast<X11Window *>(workspace()->activeWindow());
    if (check_modal != nullptr && check_modal->check_active_modal) {
        X11Window *new_modal = dynamic_cast<X11Window *>(check_modal->findModal());
        if (new_modal != nullptr && new_modal != check_modal) {
            if (!new_modal->isManaged()) {
                return; // postpone check until end of manage()
            }
            workspace()->activateWindow(new_modal);
        }
        check_modal->check_active_modal = false;
    }
}

QSizeF X11Window::constrainClientSize(const QSizeF &size) const
{
    const QSizeF borders(borderLeft() + borderRight(), borderTop() + borderBottom());
    return Facet::facet_limits_allowed_x11(size, minSize(), maxSize(), isDecorated() ? &borders : nullptr);
}

xcb_res_query_client_ids_cookie_t X11Window::fetchPid() const
{
    xcb_res_query_client_ids_cookie_t cookie{
        .sequence = 0,
    };

    if (Xcb::Extensions::self()->hasRes()) {
        const xcb_res_client_id_spec_t spec{
            .client = m_client,
            .mask = XCB_RES_CLIENT_ID_MASK_LOCAL_CLIENT_PID,
        };
        cookie = xcb_res_query_client_ids(kwinApp()->x11Connection(), 1, &spec);
    }

    return cookie;
}

void X11Window::readPid(xcb_res_query_client_ids_cookie_t cookie)
{
    if (!cookie.sequence) {
        return;
    }

    if (auto clientIds = xcb_res_query_client_ids_reply(kwinApp()->x11Connection(), cookie, nullptr)) {
        xcb_res_client_id_value_iterator_t it = xcb_res_query_client_ids_ids_iterator(clientIds);
        while (it.rem > 0) {
            if ((it.data->spec.mask & XCB_RES_CLIENT_ID_MASK_LOCAL_CLIENT_PID) && xcb_res_client_id_value_value_length(it.data) > 0) {
                m_pid = *xcb_res_client_id_value_value(it.data);
                break;
            }
        }
        free(clientIds);
    }
}

void X11Window::getResourceClass()
{
    setResourceClass(QString::fromLatin1(info->windowClassName()), QString::fromLatin1(info->windowClassClass()));
}

/**
 * Gets the client's normal WM hints and reconfigures itself respectively.
 */
void X11Window::getWmNormalHints()
{
    if (isUnmanaged()) {
        return;
    }
    const bool hadFixedAspect = m_geometryHints.hasAspect();
    // roundtrip to X server
    m_geometryHints.fetch();
    m_geometryHints.read();

    if (!hadFixedAspect && m_geometryHints.hasAspect()) {
        // align to eventual new constraints
        maximize(max_mode);
    }
    if (isManaged()) {
        // update to match restrictions
        QSizeF new_size = clientSizeToFrameSize(constrainClientSize(clientSize()));
        if (new_size != size() && !isFullScreen()) {
            RectF origClientGeometry = m_clientGeometry;
            moveResize(resizeWithChecks(moveResizeGeometry(), new_size));
            if ((!isSpecialWindow() || isToolbar()) && !isFullScreen()) {
                // try to keep the window in its xinerama screen if possible,
                // if that fails at least keep it visible somewhere
                RectF area = workspace()->clientArea(MovementArea, this, moveResizeOutput());
                if (area.contains(origClientGeometry)) {
                    moveResize(keepInArea(moveResizeGeometry(), area));
                }
                area = workspace()->clientArea(WorkArea, this, moveResizeOutput());
                if (area.contains(origClientGeometry)) {
                    moveResize(keepInArea(moveResizeGeometry(), area));
                }
            }
        }
    }
    updateAllowedActions(); // affects isResizeable()
}

QSizeF X11Window::minSize() const
{
    return rules()->checkMinSize(Xcb::fromXNative(m_geometryHints.minSize()));
}

QSizeF X11Window::maxSize() const
{
    return rules()->checkMaxSize(Xcb::fromXNative(m_geometryHints.maxSize()));
}

/**
 * Auxiliary function to inform the client about the current window
 * configuration.
 */
void X11Window::sendSyntheticConfigureNotify()
{
    // Every X11 event is 32 bytes (see man xcb_send_event), so XCB will copy
    // 32 unconditionally. Use a union to ensure we don't disclose stack memory.
    union {
        xcb_configure_notify_event_t event;
        char buffer[32];
    } u{};
    static_assert(sizeof(u.event) < 32, "wouldn't need the union otherwise");
    xcb_configure_notify_event_t &c = u.event;
    u.event.response_type = XCB_CONFIGURE_NOTIFY;
    u.event.event = window();
    u.event.window = window();
    u.event.x = m_client.x();
    u.event.y = m_client.y();
    u.event.width = m_client.width();
    u.event.height = m_client.height();
    u.event.border_width = 0;
    u.event.above_sibling = XCB_WINDOW_NONE;
    u.event.override_redirect = 0;
    xcb_send_event(kwinApp()->x11Connection(), true, c.event, XCB_EVENT_MASK_STRUCTURE_NOTIFY, reinterpret_cast<const char *>(&u));
    xcb_flush(kwinApp()->x11Connection());
}

void X11Window::handleXwaylandScaleChanged()
{
    // while KWin implicitly considers the window already resized when the scale changes,
    // this is needed to make Xwayland actually resize it as well
    resize(moveResizeGeometry().size());
    getWmOpaqueRegion();
}

void X11Window::handleCommitted()
{
    if (surface()->isMapped()) {
        if (m_syncRequest.acked) {
            finishSync();
        }
    }
}

void X11Window::setAllowCommits(bool allow)
{
    static bool disabled = qEnvironmentVariableIntValue("KWIN_NO_XWAYLAND_ALLOW_COMMITS") == 1;
    if (disabled) {
        return;
    }

    uint32_t value = allow;
    xcb_change_property(kwinApp()->x11Connection(), XCB_PROP_MODE_REPLACE, window(),
                        atoms->xwayland_allow_commits, XCB_ATOM_CARDINAL, 32, 1, &value);
}

const QPointF X11Window::calculateGravitation(bool invert) const
{
    const QPointF adjustment = gravityReferencePoint(frameMargins(), m_geometryHints.windowGravity());

    // translate from client movement to frame movement
    const qreal dx = adjustment.x() - Xcb::nativeRound(borderLeft());
    const qreal dy = adjustment.y() - Xcb::nativeRound(borderTop());

    if (!invert) {
        return QPointF(x() + dx, y() + dy);
    } else {
        return QPointF(x() - dx, y() - dy);
    }
}

// coordinates are in kwin logical
void X11Window::configureRequest(int value_mask, qreal rx, qreal ry, qreal rw, qreal rh, int gravity, bool from_tool)
{
    // X11Window can be moved/resized interactively by the client itself via configureRequest.
    auto outputChangeConnection = connect(this, &Window::outputChanged, this, [this](LogicalOutput *oldOutput) {
        finishInteractiveOutputChange(oldOutput);
    });
    auto disconnectOutputChange = qScopeGuard([outputChangeConnection]() {
        disconnect(outputChangeConnection);
    });
    const int configurePositionMask = XCB_CONFIG_WINDOW_X | XCB_CONFIG_WINDOW_Y;
    const int configureSizeMask = XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT;
    const int configureGeometryMask = configurePositionMask | configureSizeMask;

    // "maximized" is a user setting -> we do not allow the client to resize itself
    // away from this & against the users explicit wish
    qCDebug(KWIN_CORE) << this << bool(value_mask & configureGeometryMask) << bool(requestedMaximizeMode() & MaximizeVertical) << bool(requestedMaximizeMode() & MaximizeHorizontal);

    // The user can force both obedience and disobedience with a rule.
    const Facet::X11Reasons reasons{m_wantsNoDecoration, requestedQuickTileMode() != QuickTileMode(QuickTileFlag::None), uint8_t(requestedMaximizeMode()),
                                    rules()->checkIgnoreGeometry(false), rules()->checkIgnoreGeometry(true)};
    const auto [about, untile] = Facet::facet_wish_permit(reasons, value_mask);
    if (untile) {
        exitQuickTileMode();
    }
    qCDebug(KWIN_CORE) << (about & configureGeometryMask ? "PERMITTED" : "DENIED") << this;

    if (gravity == 0) { // default (nonsense) value for the argument
        gravity = m_geometryHints.windowGravity();
    }
    if (!(about & configureGeometryMask)) {
        return; // bugs #158974, #252314, #321491
    }
    const Facet::X11Wish wish{about, QPointF(rx, ry), QSizeF(rw, rh)};
    const QSizeF requestedClientSize = constrainClientSize(Facet::facet_wish_size(wish, clientSize()));
    const QSizeF requestedFrameSize = rules()->checkSize(clientSizeToFrameSize(requestedClientSize));
    if (about & configurePositionMask) {
        const QPointF shift = gravityReferencePoint(frameMargins(), xcb_gravity_t(gravity));
        const QPointF new_pos = rules()->checkPosition(clientPosToFramePos(Facet::facet_wish_place(wish, framePosToClientPos(pos()), shift)));

        LogicalOutput *newOutput = workspace()->outputAt(RectF(new_pos, requestedFrameSize).center());
        if (newOutput != rules()->checkOutput(newOutput)) {
            return; // not allowed by rule
        }

        RectF geometry = RectF(new_pos, requestedFrameSize);
        const RectF area = workspace()->clientArea(WorkArea, this, geometry.center());
        if (!from_tool && (!isSpecialWindow() || isToolbar()) && !isFullScreen() && area.contains(clientGeometry())) {
            geometry = keepInArea(geometry, area);
        }

        moveResize(geometry);
    } else if (requestedFrameSize != size()) { // pure resize, don't restore if some app sets its own size again
        RectF geometry = resizeWithChecks(moveResizeGeometry(), requestedFrameSize, xcb_gravity_t(gravity));
        if (!from_tool && (!isSpecialWindow() || isToolbar()) && !isFullScreen()) {
            // try to keep the window in its xinerama screen if possible,
            // if that fails at least keep it visible somewhere
            RectF area = workspace()->clientArea(MovementArea, this, geometry.center());
            if (area.contains(clientGeometry())) {
                geometry = keepInArea(geometry, area);
            }
            area = workspace()->clientArea(WorkArea, this, geometry.center());
            if (area.contains(clientGeometry())) {
                geometry = keepInArea(geometry, area);
            }
        }
        moveResize(geometry);
    }
    // No need to send synthetic configure notify event here, either it's sent together
    // with geometry change, or there's no need to send it.
    // Handling of the real ConfigureRequest event forces sending it, as there it's necessary.
}

RectF X11Window::resizeWithChecks(const RectF &geometry, qreal w, qreal h, xcb_gravity_t gravity) const
{
    // don't allow growing larger than workarea
    const QSizeF size = Facet::facet_limits_fitting(QSizeF(w, h), workspace()->clientArea(WorkArea, this, geometry.center()));
    return Facet::facet_limits_resized(geometry, constrainFrameSize(size), gravity ? gravity : m_geometryHints.windowGravity());
}

// _NET_MOVERESIZE_WINDOW
// note coordinates are kwin logical
void X11Window::NETMoveResizeWindow(int flags, qreal x, qreal y, qreal width, qreal height)
{
    configureRequest((flags >> 8) & 15, x, y, width, height, flags & 255, true);
}

// _GTK_SHOW_WINDOW_MENU
void X11Window::GTKShowWindowMenu(qreal x_root, qreal y_root)
{
    QPoint globalPos(x_root, y_root);
    workspace()->showWindowMenu(Rect(globalPos, globalPos), this);
}

bool X11Window::isMovable() const
{
    return !isFullScreen() && isMovableAcrossScreens();
}

bool X11Window::isMovableAcrossScreens() const
{
    return !isUnmanaged() && facet_x11_movable(windowType(), isSpecialWindow(), hasNETSupport(), m_motif.move(),
                                               rules()->checkPosition(invalidPoint) != invalidPoint, options->interactiveWindowMoveEnabled());
}

bool X11Window::isResizable() const
{
    return !isUnmanaged() && facet_x11_resizable({hasNETSupport(), m_motif.resize(), isFullScreen(), isSpecialWindow(), isAppletPopup(),
                                                 rules()->checkSize(QSize()).isValid(), rules()->checkPosition(invalidPoint) != invalidPoint,
                                                 interactiveMoveResizeGravity(), minSize(), maxSize()});
}

bool X11Window::isMaximizable() const
{
    return !isUnmanaged() && facet_x11_maximizable(windowType(), isResizable(), rules()->checkMaximize(MaximizeRestore), rules()->checkMaximize(MaximizeFull));
}

void X11Window::blockGeometryUpdates(bool block)
{
    if (block) {
        ++m_blockGeometryUpdates;
    } else {
        if (--m_blockGeometryUpdates == 0) {
            configure(Xcb::toXNative(m_bufferGeometry));
        }
    }
}

/**
 * Reimplemented to inform the client about the new window position.
 */
void X11Window::moveResizeInternal(const RectF &rect, MoveResizeMode mode)
{
    if (isUnmanaged()) {
        qCWarning(KWIN_CORE) << "Cannot move or resize unmanaged window" << this;
        return;
    }

    const RectF frameGeometry = Xcb::fromXNative(Xcb::toXNative(rect));
    const RectF clientGeometry = nextFrameRectToClientRect(frameGeometry);
    const RectF bufferGeometry = nextFrameRectToBufferRect(frameGeometry);
    const qreal bufferScale = kwinApp()->xwaylandScale();

    if (m_bufferGeometry == bufferGeometry && m_clientGeometry == clientGeometry && m_frameGeometry == frameGeometry && m_bufferScale == bufferScale) {
        return;
    }

    Q_EMIT frameGeometryAboutToChange();

    const RectF oldBufferGeometry = m_bufferGeometry;
    const RectF oldFrameGeometry = m_frameGeometry;
    const RectF oldClientGeometry = m_clientGeometry;
    LogicalOutput *oldOutput = m_output;

    m_frameGeometry = frameGeometry;
    m_clientGeometry = clientGeometry;
    m_bufferGeometry = bufferGeometry;
    m_bufferScale = bufferScale;
    m_output = workspace()->outputAt(frameGeometry.center());

    if (!areGeometryUpdatesBlocked()) {
        configure(Xcb::toXNative(m_bufferGeometry));
    }

    updateWindowRules(Rules::Position | Rules::Size);

    if (isActive()) {
        workspace()->setActiveOutput(output());
    }
    workspace()->updateStackingOrder();

    if (oldBufferGeometry != m_bufferGeometry) {
        Q_EMIT bufferGeometryChanged(oldBufferGeometry);
    }
    if (oldClientGeometry != m_clientGeometry) {
        Q_EMIT clientGeometryChanged(oldClientGeometry);
    }
    if (oldFrameGeometry != m_frameGeometry) {
        Q_EMIT frameGeometryChanged(oldFrameGeometry);
    }
    if (oldOutput != m_output) {
        Q_EMIT outputChanged(oldOutput);
    }

    if (oldBufferGeometry.size() != bufferGeometry.size()) {
        updateShapeRegion();
    }
}

void X11Window::configure(const Rect &nativeGeometry)
{
    // handle xrandr emulation: If a fullscreen client requests mode changes,
    // - Xwayland will set _XWAYLAND_RANDR_EMU_MONITOR_RECTS on all windows of the client
    // - we need to configure the window to match the emulated size
    // - Xwayland will set up the viewport to present the window properly on the Wayland side
    Rect effectiveGeometry = nativeGeometry;
    if (m_fullscreenMode == X11Window::FullScreenMode::FullScreenNormal) {
        Xcb::Property property(0, m_client, atoms->xwayland_xrandr_emulation, XCB_ATOM_CARDINAL, 0, workspace()->outputs().size() * 4);
        const auto values = property.array<uint32_t>();
        if (values.has_value()) {
            const QPoint xwaylandOutputPos = Xcb::toXNative(m_moveResizeOutput->geometryF().topLeft());
            effectiveGeometry = facet_x11_emulated(nativeGeometry, xwaylandOutputPos.x(), xwaylandOutputPos.y(), values->data(), values->size());
        }
    }
    if (m_client.size() != effectiveGeometry.size()) {
        m_client.setGeometry(effectiveGeometry);
    } else if (m_client.position() != effectiveGeometry.topLeft()) {
        m_client.move(effectiveGeometry.topLeft());

        // A synthetic configure notify event has to be sent if the client window is not
        // resized to let the client know about the new position. See ICCCM 4.1.5.
        sendSyntheticConfigureNotify();
    }
}

static bool changeMaximizeRecursion = false;
void X11Window::maximize(MaximizeMode mode, const RectF &restore)
{
    if (isUnmanaged()) {
        qCWarning(KWIN_CORE) << "Cannot change maximized state of unmanaged window" << this;
        return;
    }

    if (changeMaximizeRecursion) {
        return;
    }

    if (!isMaximizable() && mode != MaximizeRestore) {
        return;
    }

    RectF clientArea;
    if (isElectricBorderMaximizing()) {
        clientArea = workspace()->clientArea(MaximizeArea, this, interactiveMoveResizeAnchor());
    } else {
        clientArea = workspace()->clientArea(MaximizeArea, this, moveResizeOutput());
    }

    MaximizeMode old_mode = max_mode;

    mode = rules()->checkMaximize(mode);
    if (max_mode == mode) {
        return;
    }

    blockGeometryUpdates(true);

    // maximing one way and unmaximizing the other way shouldn't happen,
    // so restore first and then maximize the other way. If a rule makes this mode out of restoring as well,
    // it would call itself for ever, so go there directly.
    if (((old_mode == MaximizeVertical && mode == MaximizeHorizontal)
         || (old_mode == MaximizeHorizontal && mode == MaximizeVertical))
        && rules()->checkMaximize(MaximizeRestore) != mode) {
        maximize(MaximizeRestore); // restore
    }

    Q_EMIT maximizedAboutToChange(mode);
    max_mode = mode;

    // save sizes for restoring, if maximalizing
    if (!restore.isNull()) {
        setGeometryRestore(restore);
    } else {
        if (requestedQuickTileMode() == QuickTileMode(QuickTileFlag::None)) {
            setGeometryRestore(Facet::facet_maximize_mix(geometryRestore(), RectF(pos(), size()), ~old_mode));
        }
    }

    // call into decoration update borders
    if (isDecorated() && decoration()->window() && !(options->borderlessMaximizedWindows() && max_mode == KWin::MaximizeFull)) {
        changeMaximizeRecursion = true;
        const auto c = decoration()->window();
        if ((max_mode & MaximizeVertical) != (old_mode & MaximizeVertical)) {
            Q_EMIT c->maximizedVerticallyChanged(max_mode & MaximizeVertical);
        }
        if ((max_mode & MaximizeHorizontal) != (old_mode & MaximizeHorizontal)) {
            Q_EMIT c->maximizedHorizontallyChanged(max_mode & MaximizeHorizontal);
        }
        if ((max_mode == MaximizeFull) != (old_mode == MaximizeFull)) {
            Q_EMIT c->maximizedChanged(max_mode == MaximizeFull);
        }
        changeMaximizeRecursion = false;
    }

    if (options->borderlessMaximizedWindows()) {
        // triggers a maximize change.
        // The next setNoBorder iteration will exit since there's no change but the first recursion pullutes the restore geometry
        changeMaximizeRecursion = true;
        setNoBorder(max_mode == MaximizeFull);
        changeMaximizeRecursion = false;
    }

    auto [geometry, search] = Facet::facet_maximize_x11(frameGeometry(), moveResizeGeometry(), clientArea, geometryRestore(), old_mode, max_mode);
    if (search) {
        QSizeF size = constrainFrameSize(geometry.size());
        if (max_mode & MaximizeHorizontal) {
            size.setWidth(geometry.width());
        }
        if (max_mode & MaximizeVertical) {
            size.setHeight(geometry.height());
        }
        resize(size);
        if (const auto placement = workspace()->placement()->placeSmart(this, clientArea)) {
            place(*placement);
        }
    }
    if (max_mode == MaximizeRestore) {
        if (search) {
            geometry = moveResizeGeometry();
            if (geometryRestore().width() > 0) {
                geometry.moveLeft(geometryRestore().x());
            }
            if (geometryRestore().height() > 0) {
                geometry.moveTop(geometryRestore().y());
            }
            setGeometryRestore(geometry); // relevant for mouse pos calculation, bug #298646
        }

        geometry.setSize(constrainFrameSize(geometry.size()));

        if (isFullScreen()) {
            if (info->fullscreenMonitors().isSet()) {
                geometry = fullscreenMonitorsArea(info->fullscreenMonitors());
            } else {
                geometry = workspace()->clientArea(FullScreenArea, this, moveResizeOutput());
            }
        } else if (isInteractiveMove()) {
            geometry = Facet::facet_drag_hang(geometry, interactiveMoveOffset(), interactiveMoveResizeAnchor());
        }
    }
    if (!search || max_mode == MaximizeRestore) {
        moveResize(geometry);
    }
    if (max_mode != MaximizeRestore) {
        exitQuickTileMode();
    }
    static const NET::States states[]{NET::States(), NET::MaxVert, NET::MaxHoriz, NET::Max}; // by MaximizeMode
    info->setState(states[max_mode], NET::Max);

    markAsPlaced();

    blockGeometryUpdates(false);
    updateAllowedActions();
    updateWindowRules(Rules::MaximizeVert | Rules::MaximizeHoriz | Rules::Position | Rules::Size);

    if (max_mode != old_mode) {
        Q_EMIT maximizedChanged();
    }
}

void X11Window::setFullScreen(bool set)
{
    set = rules()->checkFullScreen(set);

    const bool wasFullscreen = isFullScreen();
    if (wasFullscreen == set) {
        return;
    }
    if (!isFullScreenable()) {
        return;
    }

    if (wasFullscreen) {
        workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event
    } else {
        setFullscreenGeometryRestore(moveResizeGeometry());
    }

    if (set) {
        m_fullscreenMode = FullScreenNormal;
        workspace()->raiseWindow(this);
    } else {
        m_fullscreenMode = FullScreenNone;
    }

    StackingUpdatesBlocker blocker1(workspace());
    X11GeometryUpdatesBlocker blocker2(this);

    // active fullscreens get different layer
    updateLayer();

    info->setState(isFullScreen() ? NET::FullScreen : NET::States(), NET::FullScreen);
    updateDecoration(false, false);

    if (set) {
        if (info->fullscreenMonitors().isSet()) {
            moveResize(fullscreenMonitorsArea(info->fullscreenMonitors()));
        } else {
            moveResize(workspace()->clientArea(FullScreenArea, this, moveResizeOutput()));
        }
    } else {
        Q_ASSERT(!fullscreenGeometryRestore().isNull());
        moveResize(RectF(fullscreenGeometryRestore().topLeft(), constrainFrameSize(fullscreenGeometryRestore().size())));
    }

    markAsPlaced();

    updateWindowRules(Rules::Fullscreen | Rules::Position | Rules::Size);
    updateAllowedActions(false);
    Q_EMIT fullScreenChanged();
}

void X11Window::updateFullscreenMonitors(NETFullscreenMonitors topology)
{
    const int outputCount = workspace()->outputs().count();

    //    qDebug() << "incoming request with top: " << topology.top << " bottom: " << topology.bottom
    //                   << " left: " << topology.left << " right: " << topology.right
    //                   << ", we have: " << nscreens << " screens.";

    if (topology.top >= outputCount || topology.bottom >= outputCount || topology.left >= outputCount || topology.right >= outputCount) {
        qCWarning(KWIN_CORE) << "fullscreenMonitors update failed. request higher than number of screens.";
        return;
    }

    info->setFullscreenMonitors(topology);
    if (isFullScreen()) {
        moveResize(fullscreenMonitorsArea(topology));
    }
}

/**
 * Calculates the bounding rectangle defined by the 4 monitor indices indicating the
 * top, bottom, left, and right edges of the window when the fullscreen state is enabled.
 */
Rect X11Window::fullscreenMonitorsArea(NETFullscreenMonitors requestedTopology) const
{
    Rect total;
    for (const int index : {requestedTopology.top, requestedTopology.bottom, requestedTopology.left, requestedTopology.right}) {
        if (auto output = workspace()->xineramaIndexToOutput(index)) {
            total = total.united(output->geometry());
        }
    }
    return total;
}

bool X11Window::isWaitingForInteractiveResizeSync() const
{
    return facet_x11_waiting(syncState(m_syncRequest));
}

void X11Window::doInteractiveResizeSync(const RectF &rect)
{
    const RectF moveResizeFrameGeometry = Xcb::fromXNative(Xcb::toXNative(rect));
    const RectF moveResizeBufferGeometry = nextFrameRectToBufferRect(moveResizeFrameGeometry);
    const Rect nativeBufferGeometry = Xcb::toXNative(moveResizeBufferGeometry);

    if (m_client.geometry() == nativeBufferGeometry) {
        return;
    }

    if (!m_syncRequest.enabled) {
        moveResize(rect);
    } else {
        setMoveResizeGeometry(moveResizeFrameGeometry);
        sendSyncRequest();
        configure(nativeBufferGeometry);
    }
}

void X11Window::applyWindowRules()
{
    Window::applyWindowRules();
    updateAllowedActions();
}

bool X11Window::supportsWindowRules() const
{
    return !isUnmanaged();
}

void X11Window::updateWindowRules(Rules::Types selection)
{
    if (!isManaged()) { // not fully setup yet
        return;
    }
    Window::updateWindowRules(selection);
}

void X11Window::associate(XwaylandSurfaceV1Interface *shellSurface)
{
    if (surface()) {
        disconnect(surface(), &SurfaceInterface::committed, this, &X11Window::handleCommitted);
    }

    setSurface(shellSurface->surface());

    if (surface()->isMapped()) {
        if (m_syncRequest.acked) {
            finishSync();
        }
    }

    connect(surface(), &SurfaceInterface::committed, this, &X11Window::handleCommitted);
}

void X11Window::checkOutput()
{
    setOutput(workspace()->outputAt(frameGeometry().center()));
}

void X11Window::getWmOpaqueRegion()
{
    const auto rects = info->opaqueRegion();
    RegionF new_opaque_region;
    for (const auto &r : rects) {
        new_opaque_region += Xcb::fromXNative(Rect(r.pos.x, r.pos.y, r.size.width, r.size.height));
    }
    opaque_region = new_opaque_region;
}

RegionF X11Window::shapeRegion() const
{
    return m_shapeRegion;
}

void X11Window::updateShapeRegion()
{
    const RectF bufferRect(0, 0, m_bufferGeometry.width(), m_bufferGeometry.height());
    const auto previousRegion = m_shapeRegion;
    if (Xcb::Extensions::self()->hasShape(window())) {
        auto cookie = xcb_shape_get_rectangles_unchecked(kwinApp()->x11Connection(), window(), XCB_SHAPE_SK_BOUNDING);
        UniqueCPtr<xcb_shape_get_rectangles_reply_t> reply(xcb_shape_get_rectangles_reply(kwinApp()->x11Connection(), cookie, nullptr));
        if (reply) {
            // The shape rectangles are sorted in the Y-X lexicographical order. It should be okay
            // to pass them as is to the Region or RegionF without running the union algorithm.
            const std::span shapeRects(xcb_shape_get_rectangles_rectangles(reply.get()),
                                       xcb_shape_get_rectangles_rectangles_length(reply.get()));

            QList<RectF> rects;
            rects.reserve(shapeRects.size());
            for (const auto &rect : shapeRects) {
                rects.append(Xcb::fromXNative(Rect(rect.x, rect.y, rect.width, rect.height)));
            }

            // The shape region should be clipped because the X shape and the buffer geometry are async.
            m_shapeRegion = RegionF::fromSortedRects(rects).intersected(bufferRect);
        } else {
            m_shapeRegion = bufferRect;
        }
    } else {
        m_shapeRegion = bufferRect;
    }

    if (m_shapeRegion != previousRegion) {
        Q_EMIT shapeChanged();
    }
}

Xcb::Property X11Window::fetchWmClientLeader() const
{
    return Xcb::Property(false, window(), atoms->wm_client_leader, XCB_ATOM_WINDOW, 0, 10000);
}

void X11Window::readWmClientLeader(Xcb::Property &prop)
{
    m_wmClientLeader = prop.value<xcb_window_t>().value_or(window());
}

void X11Window::getWmClientLeader()
{
    if (isUnmanaged()) {
        return;
    }
    auto prop = fetchWmClientLeader();
    readWmClientLeader(prop);
}

int X11Window::desktopId() const
{
    return m_desktops.isEmpty() ? -1 : m_desktops.last()->x11DesktopNumber();
}

/**
 * Returns sessionId for this window,
 * taken either from its window or from the leader window.
 */
QByteArray X11Window::sessionId() const
{
    QByteArray result = Xcb::StringProperty(window(), atoms->sm_client_id);
    if (result.isEmpty() && m_wmClientLeader && m_wmClientLeader != window()) {
        result = Xcb::StringProperty(m_wmClientLeader, atoms->sm_client_id);
    }
    return result;
}

/**
 * Returns command property for this window,
 * taken either from its window or from the leader window.
 */
QString X11Window::wmCommand()
{
    QByteArray result = Xcb::StringProperty(window(), XCB_ATOM_WM_COMMAND);
    if (result.isEmpty() && m_wmClientLeader && m_wmClientLeader != window()) {
        result = Xcb::StringProperty(m_wmClientLeader, XCB_ATOM_WM_COMMAND);
    }
    result.replace(0, ' ');
    return result;
}

/**
 * Returns client leader window for this client.
 * Returns the client window itself if no leader window is defined.
 */
xcb_window_t X11Window::wmClientLeader() const
{
    if (m_wmClientLeader != XCB_WINDOW_NONE) {
        return m_wmClientLeader;
    }
    return window();
}

void X11Window::getWmClientMachine()
{
    clientMachine()->resolve(window(), wmClientLeader());
}

Xcb::Property X11Window::fetchSkipCloseAnimation() const
{
    return Xcb::Property(false, window(), atoms->kde_skip_close_animation, XCB_ATOM_CARDINAL, 0, 1);
}

void X11Window::readSkipCloseAnimation(Xcb::Property &property)
{
    setSkipCloseAnimation(property.toBool().value_or(false));
}

void X11Window::getSkipCloseAnimation()
{
    Xcb::Property property = fetchSkipCloseAnimation();
    readSkipCloseAnimation(property);
}

//********************************************
// Client
//********************************************

void X11Window::updateUserTime(xcb_timestamp_t time)
{
    m_userTime = facet_x11_update(m_userTime, time, kwinApp()->x11Time());
    group()->updateUserTime(m_userTime);
}

xcb_timestamp_t X11Window::readUserCreationTime() const
{
    Xcb::Property prop(false, window(), atoms->kde_net_wm_user_creation_time, XCB_ATOM_CARDINAL, 0, 1);
    return prop.value<xcb_timestamp_t>().value_or(-1);
}

xcb_timestamp_t X11Window::readUserTimeMapTimestamp(const KStartupInfoId *asn_id, const KStartupInfoData *asn_data,
                                                    bool session) const
{
    const auto time = facet_x11_startup(info->userTime(), asn_data ? asn_id->timestamp() : 0, false);
    if (time != -1U) {
        return time;
    }
    const auto active = dynamic_cast<X11Window *>(workspace()->activeWindow());
    const bool other = active && !belongToSameApplication(active, this, SameApplicationCheck::RelaxedForActive);
    const auto same = [this](const X11Window *candidate) {
        return candidate != this && facet_x11_main_window(candidate->windowType())
            && belongToSameApplication(candidate, this, SameApplicationCheck::RelaxedForActive);
    };
    bool running = false;
    if (other && groupTransient()) {
        running = std::ranges::any_of(mainWindows(), [&](const Window *parent) {
            const auto client = dynamic_cast<const X11Window *>(parent);
            return client && same(client);
        });
    } else if (other && !isTransient()) {
        running = workspace()->findClient(same);
    }
    const bool prevent = rules()->checkFSP(options->focusStealingPreventionLevel()) > FocusStealingPreventionLevel::None;
    const auto missing = facet_x11_missing(session, prevent, other, isTransient(), other && isTransient() && active->hasTransient(this, true), groupTransient(), running);
    if (missing == Missing::Creation) {
        return readUserCreationTime();
    }
    return missing == Missing::Refuse ? 0 : -1U;
}

xcb_timestamp_t X11Window::userTime() const
{
    return facet_x11_used(m_userTime, m_userTime ? group()->userTime() : 0);
}

void X11Window::doSetActive()
{
    if (isDeleted()) {
        return;
    }
    updateUrgency(); // demand attention again if it's still urgent
    info->setState(isActive() ? NET::Focused : NET::States(), NET::Focused);
}

void X11Window::startupIdChanged()
{
    KStartupInfoId asn_id;
    KStartupInfoData asn_data;
    bool asn_valid = workspace()->checkStartupNotification(window(), asn_id, asn_data);
    if (!asn_valid) {
        return;
    }

    if (asn_data.xinerama() != -1) {
        LogicalOutput *output = workspace()->xineramaIndexToOutput(asn_data.xinerama());
        if (output) {
            sendToOutput(output);
        }
    }
    const xcb_timestamp_t timestamp = asn_id.timestamp();
    if (timestamp != 0) {
        bool activate = allowWindowActivation(timestamp);
        if (activate) {
            workspace()->activateWindow(this);
        } else {
            demandAttention();
        }
    }
}

void X11Window::updateUrgency()
{
    if (info->urgency()) {
        demandAttention();
    }
}

// focus_in -> the window got FocusIn event
bool X11Window::allowWindowActivation(xcb_timestamp_t time)
{
    // options->focusStealingPreventionLevel :
    // 0 - none    - old KWin behaviour, new windows always get focus
    // 1 - low     - focus stealing prevention is applied normally, when unsure, activation is allowed
    // 2 - normal  - focus stealing prevention is applied normally, when unsure, activation is not allowed,
    //              this is the default
    // 3 - high    - new window gets focus only if it belongs to the active application,
    //              or when no window is currently active
    // 4 - extreme - no window gets focus without user intervention
    if (time == -1U) {
        time = userTime();
    }
    const Facet::Claim claim{rules()->checkFSP(options->focusStealingPreventionLevel()), time, workspace()->sessionManager()->state() == SessionState::Saving};
    if (time == 0 && !rules()->checkAcceptFocus(false)) { // explicitly asked not to get focus
        return claim.saving && claim.level <= FocusStealingPreventionLevel::Medium;
    }
    const Window *active = workspace()->activeWindow();
    if (!active) {
        return Facet::facet_permission_focus(claim, nullptr);
    }
    const Facet::Holder holder{active->rules()->checkFPP(FocusStealingPreventionLevel::Medium), active->userTime(), active->isDesktop(),
                               Window::belongToSameApplication(this, active, Window::SameApplicationCheck::RelaxedForActive)};
    return Facet::facet_permission_focus(claim, &holder);
}

bool X11Window::allowWindowActivationOnMap(xcb_timestamp_t time)
{
    if (isSplash()) {
        if (workspace()->activeWindow()) {
            return false;
        } else {
            return isOnActiveOutput();
        }
    }

    return allowWindowActivation(time);
}

void X11Window::restackWindow(xcb_window_t above, int detail, NET::RequestSource src, xcb_timestamp_t timestamp)
{
    X11Window *other = workspace()->findClient(above);
    const bool opposite = detail == XCB_STACK_MODE_OPPOSITE && other;
    const auto &stack = workspace()->stackingOrder();
    const auto action = facet_x11_stack(detail, other, other && other->frameGeometry().intersects(frameGeometry()),
                                        opposite ? stack.indexOf(this) : -1, opposite ? stack.indexOf(other) : -1);
    switch (action) {
    case Stack::Toggle:
        workspace()->raiseOrLowerWindow(this);
        break;
    case Stack::Raise:
        workspace()->raiseWindowRequest(this, src, timestamp);
        break;
    case Stack::Lower:
        workspace()->lowerWindowRequest(this, src, timestamp);
        break;
    case Stack::Above:
        workspace()->stackAbove(this, other);
        break;
    case Stack::Below:
        workspace()->stackBelow(this, other);
        break;
    case Stack::Ignore:
        break;
    }
}

bool X11Window::belongsToDesktop() const
{
    const auto members = group()->members();
    for (const X11Window *window : members) {
        if (window->isDesktop()) {
            return true;
        }
    }
    return false;
}

void X11Window::setShortcutInternal()
{
    updateCaption();
#if 0
    workspace()->windowShortcutUpdated(this);
#else
    // Workaround for kwin<->kglobalaccel deadlock, when KWin has X grab and the kded
    // kglobalaccel module tries to create the key grab. KWin should preferably grab
    // they keys itself anyway :(.
    QTimer::singleShot(0, this, std::bind(&Workspace::windowShortcutUpdated, workspace(), this));
#endif
}

bool X11Window::hitTest(const QPointF &point) const
{
    if (isDecorated()) {
        if (m_decoration.inputRegion.contains(mapToFrame(point))) {
            return true;
        }
    }
    if (!m_surface || (m_surface->isMapped() && !m_surface->inputSurfaceAt(mapToLocal(point)))) {
        return false;
    }
    return std::ranges::any_of(m_shapeRegion.rects(), [local = mapToLocal(point)](const RectF &rect) {
        return rect.contains(local);
    });
}

} // namespace

#include "moc_x11window.cpp"
