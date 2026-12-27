/*
    SPDX-FileCopyrightText: 2016 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/

#include "pointerconstraints_v1.h"
#include "display.h"
#include "facet/constraint.h"
#include "pointer.h"
#include "pointerconstraints_v1_p.h"
#include "region_p.h"
#include "surface_p.h"
#include "transaction.h"

namespace KWin
{

static const int s_version = 1;

PointerConstraintsV1InterfacePrivate::PointerConstraintsV1InterfacePrivate(Display *display)
    : QtWaylandServer::zwp_pointer_constraints_v1(*display, s_version)
{
}

// A region that a program sent, in the compositor's measure. No region stands for the whole surface.
static RegionF regionOn(SurfaceInterface *surface, ::wl_resource *resource)
{
    const RegionInterface *region = RegionInterface::get(resource);
    return (region ? region->region() : Region()).scaled(1.0 / surface->clientToCompositorScale() / surface->serverScale());
}

// Changes the constraint together with the commits that are still on their way, or else right away.
template<typename Change>
static void changeConstraint(SurfaceInterface *surface, std::optional<RegionF> SurfaceInterfacePrivate::*effective, const std::optional<RegionF> &region, void (SurfaceInterface::*changed)(), Change change)
{
    auto priv = SurfaceInterfacePrivate::get(surface);
    if (priv->lastTransaction) {
        priv->lastTransaction->amend(surface, change);
        return;
    }
    change(priv->current.get());
    change(priv->pending.get());
    priv->*effective = priv->mapConfinementRegion(region);
    Q_EMIT surface->pointerConfinementChangedWithoutCommit();
    Q_EMIT (surface->*changed)();
}

template<typename Constraint>
void PointerConstraintsV1InterfacePrivate::constrain(Resource *resource, uint32_t id, const wl_interface *interface, ::wl_resource *surface_resource, ::wl_resource *pointer_resource, ::wl_resource *region_resource, uint32_t lifetime)
{
    if (!PointerInterface::get(pointer_resource)) {
        wl_resource_post_error(resource->handle, WL_DISPLAY_ERROR_INVALID_OBJECT, "invalid pointer");
        return;
    }
    SurfaceInterface *surface = SurfaceInterface::get(surface_resource);
    if (!surface) {
        wl_resource_post_error(resource->handle, WL_DISPLAY_ERROR_INVALID_OBJECT, "invalid surface");
        return;
    }

    switch (Facet::facet_constraint_refusal(std::is_same_v<Constraint, LockedPointerV1Interface>, surface->lockedPointer() || surface->confinedPointer(), lifetime)) {
    case Facet::ConstraintRefusal::None:
        break;
    case Facet::ConstraintRefusal::Taken:
        wl_resource_post_error(resource->handle, error_already_constrained, "the surface is already constrained");
        return;
    case Facet::ConstraintRefusal::Lifetime:
        wl_resource_post_error(resource->handle, WL_DISPLAY_ERROR_INVALID_OBJECT, "unknown lifetime %d", lifetime);
        return;
    }

    wl_resource *constraint = wl_resource_create(resource->client(), interface, resource->version(), id);
    if (!constraint) {
        wl_resource_post_no_memory(resource->handle);
        return;
    }
    new Constraint(surface, PointerConstraintLifetime(lifetime), regionOn(surface, region_resource), constraint);
}

void PointerConstraintsV1InterfacePrivate::zwp_pointer_constraints_v1_lock_pointer(Resource *resource, uint32_t id, ::wl_resource *surface, ::wl_resource *pointer, ::wl_resource *region, uint32_t lifetime)
{
    constrain<LockedPointerV1Interface>(resource, id, &zwp_locked_pointer_v1_interface, surface, pointer, region, lifetime);
}

void PointerConstraintsV1InterfacePrivate::zwp_pointer_constraints_v1_confine_pointer(Resource *resource, uint32_t id, ::wl_resource *surface, ::wl_resource *pointer, ::wl_resource *region, uint32_t lifetime)
{
    constrain<ConfinedPointerV1Interface>(resource, id, &zwp_confined_pointer_v1_interface, surface, pointer, region, lifetime);
}

void PointerConstraintsV1InterfacePrivate::zwp_pointer_constraints_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

PointerConstraintsV1Interface::PointerConstraintsV1Interface(Display *display, QObject *parent)
    : QObject(parent)
    , d(new PointerConstraintsV1InterfacePrivate(display))
{
}

PointerConstraintsV1Interface::~PointerConstraintsV1Interface()
{
}

LockedPointerV1InterfacePrivate *LockedPointerV1InterfacePrivate::get(LockedPointerV1Interface *q)
{
    return q->d.get();
}

LockedPointerV1InterfacePrivate::LockedPointerV1InterfacePrivate(LockedPointerV1Interface *q,
                                                                 SurfaceInterface *surface,
                                                                 PointerConstraintLifetime lifeTime,
                                                                 const RegionF &region,
                                                                 ::wl_resource *resource)
    : QtWaylandServer::zwp_locked_pointer_v1(resource)
    , q(q)
    , lifeTime(lifeTime)
    , m_surface(surface)
{
}

LockedPointerV1InterfacePrivate::~LockedPointerV1InterfacePrivate()
{
}

void LockedPointerV1InterfacePrivate::zwp_locked_pointer_v1_destroy_resource(Resource *resource)
{
    delete q;
}

void LockedPointerV1InterfacePrivate::zwp_locked_pointer_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void LockedPointerV1InterfacePrivate::zwp_locked_pointer_v1_set_cursor_position_hint(Resource *resource, wl_fixed_t surface_x, wl_fixed_t surface_y)
{
    if (Q_UNLIKELY(!m_surface)) {
        return;
    }
    auto priv = SurfaceInterfacePrivate::get(m_surface);
    priv->pending->pointerLockHint = QPointF(wl_fixed_to_double(surface_x), wl_fixed_to_double(surface_y)) / m_surface->clientToCompositorScale() / m_surface->serverScale();
    priv->pending->committed |= SurfaceState::Field::PointerLockHint;
}

void LockedPointerV1InterfacePrivate::zwp_locked_pointer_v1_set_region(Resource *resource, ::wl_resource *region_resource)
{
    if (Q_UNLIKELY(!m_surface)) {
        return;
    }
    auto priv = SurfaceInterfacePrivate::get(m_surface);
    priv->pending->pointerLockRegion = regionOn(m_surface, region_resource);
    priv->pending->committed |= SurfaceState::Field::PointerLockRegion;
}

LockedPointerV1Interface::LockedPointerV1Interface(SurfaceInterface *surface,
                                                   PointerConstraintLifetime lifeTime,
                                                   const RegionF &region,
                                                   ::wl_resource *resource)
    : d(new LockedPointerV1InterfacePrivate(this, surface, lifeTime, region, resource))
{
    SurfaceInterfacePrivate::get(surface)->lockedPointer = this;
    changeConstraint(surface, &SurfaceInterfacePrivate::effectivePointerLock, region, &SurfaceInterface::lockedPointerRegionChanged, [&](SurfaceState *state) {
        state->pointerLockHint.reset();
        state->pointerLockRegion = region;
        state->confinementLifetime = lifeTime;
        state->committed |= SurfaceState::Field::PointerLockHint | SurfaceState::Field::PointerLockRegion;
    });
}

LockedPointerV1Interface::~LockedPointerV1Interface()
{
    if (d->m_surface) {
        // NOTE the position hint is intentionally not reset,
        // since it will be used when the next commit is applied.
        SurfaceInterfacePrivate::get(d->m_surface)->lockedPointer = nullptr;
        changeConstraint(d->m_surface.get(), &SurfaceInterfacePrivate::effectivePointerLock, std::nullopt, &SurfaceInterface::lockedPointerRegionChanged, [](SurfaceState *state) {
            state->pointerLockRegion.reset();
            state->committed |= SurfaceState::Field::PointerLockRegion;
        });
    }
}

PointerConstraintLifetime LockedPointerV1Interface::lifeTime() const
{
    return d->lifeTime;
}

bool LockedPointerV1Interface::isLocked() const
{
    return d->isLocked;
}

void LockedPointerV1Interface::setLocked(bool locked)
{
    if (d->isLocked == locked) {
        return;
    }
    if (!locked) {
        auto priv = SurfaceInterfacePrivate::get(d->m_surface);
        priv->pending->pointerLockHint.reset();
        priv->pending->committed |= SurfaceState::Field::PointerLockHint;
    }
    d->isLocked = locked;
    if (d->isLocked) {
        d->send_locked();
    } else {
        d->send_unlocked();
    }
    Q_EMIT lockedChanged();
    if (!locked && d->lifeTime == PointerConstraintLifetime::OneShot) {
        delete this;
    }
}

ConfinedPointerV1InterfacePrivate *ConfinedPointerV1InterfacePrivate::get(ConfinedPointerV1Interface *q)
{
    return q->d.get();
}

ConfinedPointerV1InterfacePrivate::ConfinedPointerV1InterfacePrivate(ConfinedPointerV1Interface *q,
                                                                     SurfaceInterface *surface,
                                                                     PointerConstraintLifetime lifeTime,
                                                                     const RegionF &region,
                                                                     ::wl_resource *resource)
    : QtWaylandServer::zwp_confined_pointer_v1(resource)
    , q(q)
    , lifeTime(lifeTime)
    , m_surface(surface)
{
}

ConfinedPointerV1InterfacePrivate::~ConfinedPointerV1InterfacePrivate()
{
}

void ConfinedPointerV1InterfacePrivate::zwp_confined_pointer_v1_destroy_resource(Resource *resource)
{
    delete q;
}

void ConfinedPointerV1InterfacePrivate::zwp_confined_pointer_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void ConfinedPointerV1InterfacePrivate::zwp_confined_pointer_v1_set_region(Resource *resource, ::wl_resource *region_resource)
{
    if (Q_UNLIKELY(!m_surface)) {
        return;
    }
    auto priv = SurfaceInterfacePrivate::get(m_surface);
    priv->pending->pointerConfinementRegion = regionOn(m_surface, region_resource);
    priv->pending->committed |= SurfaceState::Field::PointerConfinementRegion;
}

ConfinedPointerV1Interface::ConfinedPointerV1Interface(SurfaceInterface *surface,
                                                       PointerConstraintLifetime lifeTime,
                                                       const RegionF &region,
                                                       ::wl_resource *resource)
    : d(new ConfinedPointerV1InterfacePrivate(this, surface, lifeTime, region, resource))
{
    SurfaceInterfacePrivate::get(surface)->confinedPointer = this;
    changeConstraint(surface, &SurfaceInterfacePrivate::effectivePointerConfinement, region, &SurfaceInterface::confinedPointerRegionChanged, [&](SurfaceState *state) {
        state->pointerConfinementRegion = region;
        state->confinementLifetime = lifeTime;
        state->committed |= SurfaceState::Field::PointerConfinementRegion;
    });
}

ConfinedPointerV1Interface::~ConfinedPointerV1Interface()
{
    if (d->m_surface) {
        SurfaceInterfacePrivate::get(d->m_surface)->confinedPointer = nullptr;
        changeConstraint(d->m_surface.get(), &SurfaceInterfacePrivate::effectivePointerConfinement, std::nullopt, &SurfaceInterface::confinedPointerRegionChanged, [](SurfaceState *state) {
            state->pointerConfinementRegion.reset();
            state->committed |= SurfaceState::Field::PointerConfinementRegion;
        });
    }
}

PointerConstraintLifetime ConfinedPointerV1Interface::lifeTime() const
{
    return d->lifeTime;
}

bool ConfinedPointerV1Interface::isConfined() const
{
    return d->isConfined;
}

void ConfinedPointerV1Interface::setConfined(bool confined)
{
    if (d->isConfined == confined) {
        return;
    }
    d->isConfined = confined;
    if (d->isConfined) {
        d->send_confined();
    } else {
        d->send_unconfined();
    }
    Q_EMIT confinedChanged();
    if (!confined && d->lifeTime == PointerConstraintLifetime::OneShot) {
        delete this;
    }
}

} // namespace KWin

#include "moc_pointerconstraints_v1.cpp"
