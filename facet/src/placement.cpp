/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 1997-2002 Cristian Tibirna <tibirna@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2022 Natalie Clarius <natalie_clarius@yahoo.de>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

// Where a window goes is worked out in Rust, in rust/placement. What is left here is finding out about the windows.

#include "placement.h"
#include "cursor.h"
#include "facet/placement.h"
#include "options.h"
#include "rules.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"

#include <QTextStream>
#include <QTimer>
#include <QVarLengthArray>

namespace KWin
{

Placement::Placement()
{
}

/**
 * Places the client \a c according to the workspace's layout policy
 */
std::optional<PlacementCommand> Placement::place(const Window *c, const RectF &area)
{
    PlacementPolicy policy = c->rules()->checkPlacement(PlacementDefault);
    if (policy != PlacementDefault) {
        return place(c, area, policy);
    }

    if (c->isUtility()) {
        return placeUtility(c, area.toRect(), options->placement());
    } else if (c->isDialog()) {
        return placeDialog(c, area.toRect(), options->placement());
    } else if (c->isSplash()) {
        return placeOnMainWindow(c, area.toRect()); // on mainwindow, if any, otherwise centered
    } else if (c->isOnScreenDisplay() || c->isNotification() || c->isCriticalNotification()) {
        return placeOnScreenDisplay(c, area.toRect());
    } else if (c->isTransient() && c->surface()) {
        return placeDialog(c, area.toRect(), options->placement());
    } else if (c->isPictureInPicture()) {
        return placePictureInPicture(c, area.toRect());
    } else {
        return place(c, area, options->placement());
    }
}

std::optional<PlacementCommand> Placement::place(const Window *c, const RectF &area, PlacementPolicy policy, PlacementPolicy nextPlacement)
{
    if (policy == PlacementUnknown || policy == PlacementDefault) {
        policy = options->placement();
    }

    switch (policy) {
    case PlacementNone:
        return std::nullopt;
    case PlacementRandom:
        return placeAtRandom(c, area.toRect(), nextPlacement);
    case PlacementCentered:
        return placeCentered(c, area, nextPlacement);
    case PlacementZeroCornered:
        return placeZeroCornered(c, area.toRect(), nextPlacement);
    case PlacementUnderMouse:
        return placeUnderMouse(c, area.toRect(), nextPlacement);
    case PlacementOnMainWindow:
        return placeOnMainWindow(c, area.toRect(), nextPlacement);
    case PlacementMaximizing:
        return placeMaximizing(c, area.toRect(), nextPlacement);
    default:
        return placeSmart(c, area, nextPlacement);
    }
}

/**
 * Place the client \a c according to a simply "random" placement algorithm.
 */
std::optional<PlacementCommand> Placement::placeAtRandom(const Window *c, const Rect &area, PlacementPolicy /*next*/)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    static Facet::Stagger stagger;
    int x, y;
    Facet::facet_place_staggered(stagger, size.width(), size.height(), area, x, y);
    const RectF placed = cascadeIfCovering(c, RectF(QPointF(x, y), size), area);
    return placed.topLeft();
}

static inline bool isIrrelevant(const Window *window, const Window *regarding, VirtualDesktop *desktop)
{
    return window == regarding
        || !window->isClient()
        || !window->isShown()
        || !window->isOnDesktop(desktop)
        || !window->isOnCurrentActivity()
        || window->isDesktop();
}

using Others = QVarLengthArray<Facet::Other, 32>;

static Others others(const Window *regarding, const QList<Window *> &windows)
{
    VirtualDesktop *const desktop = regarding->isOnCurrentDesktop() ? VirtualDesktopManager::self()->currentDesktop(regarding->output()) : regarding->desktops().front();
    Others ret;
    for (const Window *window : windows) {
        if (isIrrelevant(window, regarding, desktop)) {
            continue;
        }
        int weight = 1;
        if (window->keepAbove()) {
            weight = 16;
        } else if (window->keepBelow() && !window->isDock()) { // see X11Window::belongsToLayer() for docks
            weight = 0;
        }
        ret.append({window->frameGeometry(), weight});
    }
    return ret;
}

/**
 * Place the client \a c according to a really smart placement algorithm :-)
 */
std::optional<PlacementCommand> Placement::placeSmart(const Window *window, const RectF &area, PlacementPolicy /*next*/)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = window->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    const Others others = KWin::others(window, workspace()->stackingOrder());
    int x, y;
    Facet::facet_place_smart(size.width(), size.height(), area, others.data(), others.size(), x, y);
    return QPointF(x, y);
}

QPointF Workspace::cascadeOffset(const RectF &area) const
{
    return QPointF(area.width() / 48.0, area.height() / 48.0);
}

/**
 * Place windows centered, on top of all others
 */
std::optional<PlacementCommand> Placement::placeCentered(const Window *c, const RectF &area, PlacementPolicy /*next*/)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    const QPoint position(std::max(area.left() + (area.width() - size.width()) / 2, area.left()),
                          std::max(area.top() + (area.height() - size.height()) / 2, area.top()));

    const RectF placed = cascadeIfCovering(c, RectF(position, size), area);
    return placed.topLeft();
}

/**
 * Place windows in the (0,0) corner, on top of all others
 */
std::optional<PlacementCommand> Placement::placeZeroCornered(const Window *c, const Rect &area, PlacementPolicy /*next*/)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    // get the maximum allowed windows space and desk's origin
    const RectF placed = cascadeIfCovering(c, RectF(area.topLeft(), size), area);
    return placed.topLeft();
}

std::optional<PlacementCommand> Placement::placeUtility(const Window *c, const Rect &area, PlacementPolicy /*next*/)
{
    // TODO kwin should try to place utility windows next to their mainwindow,
    // preferably at the right edge, and going down if there are more of them
    // if there's not enough place outside the mainwindow, it should prefer
    // top-right corner
    // use the default placement for now
    return place(c, area, PlacementDefault);
}

std::optional<PlacementCommand> Placement::placeOnScreenDisplay(const Window *c, const Rect &area)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    // place at lower area of the screen
    const int x = area.left() + (area.width() - size.width()) / 2;
    const int y = area.top() + 2 * area.height() / 3 - size.height() / 2;

    return QPointF(x, y);
}

std::optional<PlacementCommand> Placement::placeDialog(const Window *c, const Rect &area, PlacementPolicy nextPlacement)
{
    return placeOnMainWindow(c, area, nextPlacement);
}

std::optional<PlacementCommand> Placement::placePictureInPicture(const Window *c, const Rect &area)
{
    Q_ASSERT(area.isValid());

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    const int margin = options->pictureInPictureMargin();
    switch (options->pictureInPictureHomeCorner()) {
    case Qt::TopLeftCorner:
        return QPointF(area.x() + margin, area.y() + margin);

    case Qt::TopRightCorner:
        return QPointF(area.x() + area.width() - size.width() - margin, area.y() + margin);

    case Qt::BottomRightCorner:
        return QPointF(area.x() + area.width() - size.width() - margin,
                       area.y() + area.height() - size.height() - margin);

    case Qt::BottomLeftCorner:
        return QPointF(area.x() + margin, area.y() + area.height() - size.height() - margin);
    }

    Q_UNREACHABLE();
}

std::optional<PlacementCommand> Placement::placeUnderMouse(const Window *c, const Rect &area, PlacementPolicy /*next*/)
{
    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    const QPointF cursorPos = Cursors::self()->mouse()->pos();
    const RectF centered(cursorPos.x() - size.width() / 2,
                         cursorPos.y() - size.height() / 2,
                         size.width(),
                         size.height());

    const RectF screenArea = workspace()->clientArea(PlacementArea, c, cursorPos);
    const RectF placed = cascadeIfCovering(c, c->keepInArea(centered, screenArea), screenArea);
    return placed.topLeft();
}

std::optional<PlacementCommand> Placement::placeOnMainWindow(const Window *c, const Rect &area, PlacementPolicy nextPlacement)
{
    Q_ASSERT(area.isValid());

    if (nextPlacement == PlacementUnknown) {
        nextPlacement = PlacementCentered;
    }
    if (nextPlacement == PlacementMaximizing) { // maximize if needed
        if (const auto placed = placeMaximizing(c, area, PlacementNone)) {
            return placed;
        }
    }

    const QSizeF size = c->size();
    if (size.isEmpty()) {
        return std::nullopt;
    }

    auto mainwindows = c->mainWindows();
    Window *place_on = nullptr;
    Window *place_on2 = nullptr;
    int mains_count = 0;
    for (auto it = mainwindows.constBegin(); it != mainwindows.constEnd(); ++it) {
        if (mainwindows.count() > 1 && (*it)->isSpecialWindow()) {
            continue; // don't consider toolbars etc when placing
        }
        ++mains_count;
        place_on2 = *it;
        if ((*it)->isOnCurrentDesktop()) {
            if (place_on == nullptr) {
                place_on = *it;
            } else {
                // two or more on current desktop -> center
                // That's the default at least. However, with maximizing placement
                // policy as the default, the dialog should be either maximized or
                // made as large as its maximum size and then placed centered.
                // So the nextPlacement argument allows chaining. In this case, nextPlacement
                // is Maximizing and it will call placeCentered().
                return place(c, area, PlacementCentered);
            }
        }
    }
    if (place_on == nullptr) {
        // 'mains_count' is used because it doesn't include ignored mainwindows
        if (mains_count != 1) {
            return place(c, area, PlacementCentered);
        }
        place_on = place_on2; // use the only window filtered together with 'mains_count'
    }
    if (place_on->isDesktop()) {
        return place(c, area, PlacementCentered);
    }

    RectF geom(QPointF(0, 0), size);
    geom.moveCenter(place_on->frameGeometry().center().toPoint());

    // get area again, because the mainwindow may be on different xinerama screen
    const Rect placementArea = workspace()->clientArea(PlacementArea, c, geom.center()).toRect();
    return c->keepInArea(geom, placementArea).topLeft(); // make sure it's kept inside workarea
}

std::optional<PlacementCommand> Placement::placeMaximizing(const Window *c, const Rect &area, PlacementPolicy nextPlacement)
{
    Q_ASSERT(area.isValid());

    if (nextPlacement == PlacementUnknown) {
        nextPlacement = PlacementCentered;
    }
    if (c->isMaximizable()) {
        return MaximizeFull;
    } else {
        return place(c, area, nextPlacement);
    }
}

/**
 * Cascade the window until it no longer fully overlaps any other window
 */
RectF Placement::cascadeIfCovering(const Window *window, const RectF &geometry, const RectF &area) const
{
    const QPointF offset = workspace()->cascadeOffset(area);
    Q_ASSERT(!offset.isNull());

    const Others others = KWin::others(window, workspace()->stackingOrder());
    return Facet::facet_place_cascade(geometry, area, offset.x(), offset.y(), others.data(), others.size());
}

const char *Placement::policyToString(PlacementPolicy policy)
{
    const char *const policies[] = {
        "NoPlacement", "Default", "XXX should never see", "Random", "Smart", "Centered",
        "ZeroCornered", "UnderMouse", "OnMainWindow", "Maximizing"};
    Q_ASSERT(policy < int(sizeof(policies) / sizeof(policies[0])));
    return policies[policy];
}

// ********************
// Workspace
// ********************

void Window::packTo(qreal left, qreal top)
{
    workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event;

    exitQuickTileMode();

    const LogicalOutput *oldOutput = moveResizeOutput();
    move(QPoint(left, top));
    if (moveResizeOutput() != oldOutput) {
        sendToOutput(moveResizeOutput()); // checks rule validity
        if (requestedMaximizeMode() != MaximizeRestore) {
            checkWorkspacePosition();
        }
    }
}

/**
 * Moves active window left until in bumps into another window or workarea edge.
 */
void Workspace::slotWindowMoveLeft()
{
    if (m_activeWindow && m_activeWindow->isMovable()) {
        const RectF geometry = m_activeWindow->moveResizeGeometry();
        m_activeWindow->packTo(packPositionLeft(m_activeWindow, geometry.left(), true),
                               geometry.y());
    }
}

void Workspace::slotWindowMoveRight()
{
    if (m_activeWindow && m_activeWindow->isMovable()) {
        const RectF geometry = m_activeWindow->moveResizeGeometry();
        m_activeWindow->packTo(packPositionRight(m_activeWindow, geometry.right(), true) - geometry.width(),
                               geometry.y());
    }
}

void Workspace::slotWindowMoveUp()
{
    if (m_activeWindow && m_activeWindow->isMovable()) {
        const RectF geometry = m_activeWindow->moveResizeGeometry();
        m_activeWindow->packTo(geometry.x(),
                               packPositionUp(m_activeWindow, geometry.top(), true));
    }
}

void Workspace::slotWindowMoveDown()
{
    if (m_activeWindow && m_activeWindow->isMovable()) {
        const RectF geometry = m_activeWindow->moveResizeGeometry();
        m_activeWindow->packTo(geometry.x(),
                               packPositionDown(m_activeWindow, geometry.bottom(), true) - geometry.height());
    }
}

/** Moves the active window to the center of the screen. */
void Workspace::slotWindowCenter()
{
    if (m_activeWindow && m_activeWindow->isMovable()) {
        const RectF geometry = m_activeWindow->moveResizeGeometry();
        QPointF center = clientArea(MaximizeArea, m_activeWindow).center();
        m_activeWindow->packTo(center.x() - (geometry.width() / 2),
                               center.y() - (geometry.height() / 2));
    }
}

void Workspace::slotWindowExpandHorizontal()
{
    if (m_activeWindow) {
        m_activeWindow->growHorizontal();
    }
}

void Window::growHorizontal()
{
    if (!isResizable()) {
        return;
    }
    RectF geom = moveResizeGeometry();
    geom.setRight(workspace()->packPositionRight(this, geom.right(), true));
    QSizeF adjsize = constrainFrameSize(geom.size());
    if (moveResizeGeometry().size() == adjsize && geom.size() != adjsize && resizeIncrements().width() > 1) { // take care of size increments
        qreal newright = workspace()->packPositionRight(this, geom.right() + resizeIncrements().width() - 1, true);
        // check that it hasn't grown outside of the area, due to size increments
        // TODO this may be wrong?
        if (workspace()->clientArea(MovementArea,
                                    this,
                                    QPoint((x() + newright) / 2, moveResizeGeometry().center().y()))
                .right()
            >= newright) {
            geom.setRight(newright);
        }
    }
    geom.setSize(constrainFrameSize(geom.size()));
    geom.setSize(constrainFrameSize(geom.size()));
    workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event;
    exitQuickTileMode();
    moveResize(geom);
}

void Workspace::slotWindowShrinkHorizontal()
{
    if (m_activeWindow) {
        m_activeWindow->shrinkHorizontal();
    }
}

void Window::shrinkHorizontal()
{
    if (!isResizable()) {
        return;
    }
    RectF geom = moveResizeGeometry();
    geom.setRight(workspace()->packPositionLeft(this, geom.right(), false) + 1);
    if (geom.width() <= 1) {
        return;
    }
    geom.setSize(constrainFrameSize(geom.size()));
    if (geom.width() > 20) {
        workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event;
        exitQuickTileMode();
        moveResize(geom);
    }
}

void Workspace::slotWindowExpandVertical()
{
    if (m_activeWindow) {
        m_activeWindow->growVertical();
    }
}

void Window::growVertical()
{
    if (!isResizable()) {
        return;
    }
    RectF geom = moveResizeGeometry();
    geom.setBottom(workspace()->packPositionDown(this, geom.bottom(), true));
    QSizeF adjsize = constrainFrameSize(geom.size());
    if (moveResizeGeometry().size() == adjsize && geom.size() != adjsize && resizeIncrements().height() > 1) { // take care of size increments
        qreal newbottom = workspace()->packPositionDown(this, geom.bottom() + resizeIncrements().height(), true);
        // check that it hasn't grown outside of the area, due to size increments
        if (workspace()->clientArea(MovementArea,
                                    this,
                                    QPoint(moveResizeGeometry().center().x(), (y() + newbottom) / 2))
                .bottom()
            >= newbottom) {
            geom.setBottom(newbottom);
        }
    }
    geom.setSize(constrainFrameSize(geom.size()));
    workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event;
    exitQuickTileMode();
    moveResize(geom);
}

void Workspace::slotWindowShrinkVertical()
{
    if (m_activeWindow) {
        m_activeWindow->shrinkVertical();
    }
}

void Window::shrinkVertical()
{
    if (!isResizable()) {
        return;
    }
    RectF geom = moveResizeGeometry();
    geom.setBottom(workspace()->packPositionUp(this, geom.bottom(), false) + 1);
    if (geom.height() <= 1) {
        return;
    }
    geom.setSize(constrainFrameSize(geom.size()));
    if (geom.height() > 20) {
        workspace()->updateFocusMousePosition(Cursors::self()->mouse()->pos()); // may cause leave event;
        exitQuickTileMode();
        moveResize(geom);
    }
}

void Workspace::quickTileWindow(QuickTileMode mode)
{
    if (!m_activeWindow) {
        return;
    }

    m_activeWindow->handleQuickTileShortcut(mode);
}

void Workspace::customQuickTileWindow(QuickTileMode mode)
{
    if (!m_activeWindow) {
        return;
    }

    m_activeWindow->handleCustomQuickTileShortcut(mode);
}

qreal Workspace::packPositionLeft(const Window *window, qreal oldX, bool leftEdge) const
{
    qreal newX = clientArea(MaximizeArea, window).left();
    if (oldX <= newX) { // try another Xinerama screen
        newX = clientArea(MaximizeArea,
                          window,
                          QPointF(window->frameGeometry().left() - 1, window->frameGeometry().center().y()))
                   .left();
    }
    if (oldX <= newX) {
        return oldX;
    }
    const Others others = KWin::others(window, m_windows);
    return Facet::facet_place_next_edge(window->frameGeometry(), others.data(), others.size(), Facet::Side::Left, oldX, newX, leftEdge);
}

qreal Workspace::packPositionRight(const Window *window, qreal oldX, bool rightEdge) const
{
    qreal newX = clientArea(MaximizeArea, window).right();
    if (oldX >= newX) { // try another Xinerama screen
        newX = clientArea(MaximizeArea,
                          window,
                          QPointF(window->frameGeometry().right(), window->frameGeometry().center().y()))
                   .right();
    }
    if (oldX >= newX) {
        return oldX;
    }
    const Others others = KWin::others(window, m_windows);
    return Facet::facet_place_next_edge(window->frameGeometry(), others.data(), others.size(), Facet::Side::Right, oldX, newX, rightEdge);
}

qreal Workspace::packPositionUp(const Window *window, qreal oldY, bool topEdge) const
{
    qreal newY = clientArea(MaximizeArea, window).top();
    if (oldY <= newY) { // try another Xinerama screen
        newY = clientArea(MaximizeArea,
                          window,
                          QPointF(window->frameGeometry().center().x(), window->frameGeometry().top() - 1))
                   .top();
    }
    if (oldY <= newY) {
        return oldY;
    }
    const Others others = KWin::others(window, m_windows);
    return Facet::facet_place_next_edge(window->frameGeometry(), others.data(), others.size(), Facet::Side::Up, oldY, newY, topEdge);
}

qreal Workspace::packPositionDown(const Window *window, qreal oldY, bool bottomEdge) const
{
    qreal newY = clientArea(MaximizeArea, window).bottom();
    if (oldY >= newY) { // try another Xinerama screen
        newY = clientArea(MaximizeArea,
                          window,
                          QPointF(window->frameGeometry().center().x(), window->frameGeometry().bottom()))
                   .bottom();
    }
    if (oldY >= newY) {
        return oldY;
    }
    const Others others = KWin::others(window, m_windows);
    return Facet::facet_place_next_edge(window->frameGeometry(), others.data(), others.size(), Facet::Side::Down, oldY, newY, bottomEdge);
}

} // namespace
