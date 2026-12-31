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
#include "facet/plan.h"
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
    Q_ASSERT(area.isValid());

    const auto mainWindows = c->mainWindows();
    QVarLengthArray<Facet::NewcomerParent, 8> parents;
    for (const Window *parent : mainWindows) {
        parents.append({parent->isSpecialWindow(), parent->isOnCurrentDesktop(), parent->isDesktop()});
    }
    const auto plan = Facet::facet_plan({
        .rule = int(c->rules()->checkPlacement(PlacementDefault)),
        .usual = int(options->placement()),
        .type = int(c->windowType()),
        .child = c->isTransient() && c->surface(),
        .picture = c->isPictureInPicture(),
        .maximizable = c->isMaximizable(),
    }, parents.data(), parents.size());

    const QSizeF size = c->size();
    const RectF room = plan.whole ? RectF(area.toRect()) : area;
    switch (plan.way) {
    case Facet::Way::Maximize:
        return MaximizeFull;
    case Facet::Way::Smart:
        return placeSmart(c, room);
    case Facet::Way::Random:
        return placeAtRandom(c, area.toRect());
    case Facet::Way::Center:
        return placeCentered(c, room);
    default:
        break;
    }
    if (size.isEmpty() || plan.way == Facet::Way::Nowhere) {
        return std::nullopt;
    }

    if (plan.way == Facet::Way::Parent) {
        RectF geom(QPointF(0, 0), size);
        geom.moveCenter(mainWindows[plan.parent]->frameGeometry().center().toPoint());

        // get area again, because the mainwindow may be on different xinerama screen
        const Rect placementArea = workspace()->clientArea(PlacementArea, c, geom.center()).toRect();
        return c->keepInArea(geom, placementArea).topLeft(); // make sure it's kept inside workarea
    }
    if (plan.way == Facet::Way::Pointer) {
        const QPointF cursorPos = Cursors::self()->mouse()->pos();
        const RectF centered(cursorPos.x() - size.width() / 2,
                             cursorPos.y() - size.height() / 2,
                             size.width(),
                             size.height());

        const RectF screenArea = workspace()->clientArea(PlacementArea, c, cursorPos);
        return cascadeIfCovering(c, c->keepInArea(centered, screenArea), screenArea).topLeft();
    }
    const QPointF spot = Facet::facet_plan_spot(plan.way, size, room, options->pictureInPictureHomeCorner(), options->pictureInPictureMargin());
    return plan.way == Facet::Way::Corner ? cascadeIfCovering(c, RectF(spot, size), room).topLeft() : spot;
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

    const QPointF position = Facet::facet_plan_spot(Facet::Way::Center, size, area, Qt::TopLeftCorner, 0);
    return cascadeIfCovering(c, RectF(position, size), area).topLeft();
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

// \a behind is a place on the screen that comes after the one that the window is on.
static qreal packPosition(const Window *window, const QList<Window *> &windows, Facet::Side side, const QPointF &behind, qreal from, bool before)
{
    const RectF area = workspace()->clientArea(MaximizeArea, window);
    const RectF beyond = workspace()->clientArea(MaximizeArea, window, behind);
    const Others others = KWin::others(window, windows);
    return Facet::facet_place_pack(window->frameGeometry(), area, beyond, others.data(), others.size(), side, from, before);
}

qreal Workspace::packPositionLeft(const Window *window, qreal oldX, bool leftEdge) const
{
    const RectF frame = window->frameGeometry();
    return packPosition(window, m_windows, Facet::Side::Left, QPointF(frame.left() - 1, frame.center().y()), oldX, leftEdge);
}

qreal Workspace::packPositionRight(const Window *window, qreal oldX, bool rightEdge) const
{
    const RectF frame = window->frameGeometry();
    return packPosition(window, m_windows, Facet::Side::Right, QPointF(frame.right(), frame.center().y()), oldX, rightEdge);
}

qreal Workspace::packPositionUp(const Window *window, qreal oldY, bool topEdge) const
{
    const RectF frame = window->frameGeometry();
    return packPosition(window, m_windows, Facet::Side::Up, QPointF(frame.center().x(), frame.top() - 1), oldY, topEdge);
}

qreal Workspace::packPositionDown(const Window *window, qreal oldY, bool bottomEdge) const
{
    const RectF frame = window->frameGeometry();
    return packPosition(window, m_windows, Facet::Side::Down, QPointF(frame.center().x(), frame.bottom()), oldY, bottomEdge);
}

} // namespace
