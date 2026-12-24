/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2011 Thomas Lübking <thomas.luebking@web.de>
    SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "effect/animationeffect.h"
#include "core/renderviewport.h"
#include "effect/anidata_p.h"
#include "effect/effecthandler.h"
#include "facet/animate.h"
#include "opengl/glshader.h"
#include "opengl/glshadermanager.h"
#include "scene/windowitem.h"

#include <QDateTime>
#include <QTimer>
#include <QVector3D>
#include <QtDebug>

namespace KWin
{

QDebug operator<<(QDebug dbg, const KWin::FPx2 &fpx2)
{
    dbg.nospace() << fpx2[0] << "," << fpx2[1] << QString(fpx2.isValid() ? QStringLiteral(" (valid)") : QStringLiteral(" (invalid)"));
    return dbg.space();
}

QElapsedTimer AnimationEffect::s_clock;

class AnimationEffectPrivate
{
public:
    AnimationEffectPrivate()
    {
        m_animationsTouched = m_isInitialized = false;
        m_justEndedAnimation = 0;
    }
    AnimationEffect::AniMap m_animations;
    static quint64 m_animCounter;
    quint64 m_justEndedAnimation; // protect against cancel
    std::weak_ptr<FullScreenEffectLock> m_fullScreenEffectLock;
    bool m_needSceneRepaint, m_animationsTouched, m_isInitialized;
};

quint64 AnimationEffectPrivate::m_animCounter = 0;

AnimationEffect::AnimationEffect()
    : CrossFadeEffect()
    , d(std::make_unique<AnimationEffectPrivate>())
{
    if (!s_clock.isValid()) {
        s_clock.start();
    }
    /* this is the same as the QTimer::singleShot(0, SLOT(init())) kludge
     * deferring the init and esp. the connection to the windowClosed slot */
    QMetaObject::invokeMethod(this, &AnimationEffect::init, Qt::QueuedConnection);
}

AnimationEffect::~AnimationEffect()
{
    if (d->m_isInitialized) {
        disconnect(effects, &EffectsHandler::windowDeleted, this, &AnimationEffect::_windowDeleted);
    }
    d->m_animations.clear();
}

void AnimationEffect::init()
{
    if (d->m_isInitialized) {
        return; // not more than once, please
    }
    d->m_isInitialized = true;
    /* by connecting the signal from a slot AFTER the inheriting class constructor had the chance to
     * connect it we can provide auto-referencing of animated and closed windows, since at the time
     * our slot will be called, the slot of the subclass has been (SIGNAL/SLOT connections are FIFO)
     * and has pot. started an animation so we have the window in our hash :) */
    connect(effects, &EffectsHandler::windowClosed, this, &AnimationEffect::_windowClosed);
    connect(effects, &EffectsHandler::windowDeleted, this, &AnimationEffect::_windowDeleted);
}

bool AnimationEffect::isActive() const
{
    return !d->m_animations.empty();
}

// Scripts may ask for attributes that don't exist. Those do as little as a shader that isn't there.
static uint32_t known(AnimationEffect::Attribute attribute)
{
    return std::min<uint32_t>(attribute, AnimationEffect::ShaderUniform);
}

static Facet::Change change(const AniData &anim)
{
    return {known(anim.attribute), anim.meta, anim.from, anim.to};
}

void AnimationEffect::validate(Attribute a, uint &meta, FPx2 *from, FPx2 *to, const EffectWindow *w) const
{
    Facet::facet_animation_complete(known(a), meta, from, to, effects->clientArea(ScreenArea, w), w->frameGeometry());
}

quint64 AnimationEffect::p_animate(EffectWindow *w, Attribute a, uint meta, std::chrono::milliseconds duration, FPx2 to, const QEasingCurve &curve, int delay, FPx2 from, bool keepAtTarget, bool fullScreenEffect, bool keepAlive, GLShader *shader)
{
    const bool waitAtSource = from.isValid();
    validate(a, meta, &from, &to, w);

    if (!d->m_isInitialized) {
        init(); // needs to ensure the window gets removed if deleted in the same event cycle
    }
    AniMap::iterator it = d->m_animations.find(w);
    if (it == d->m_animations.end()) {
        connect(w, &EffectWindow::windowExpandedGeometryChanged,
                this, &AnimationEffect::_windowExpandedGeometryChanged);
        it = d->m_animations.emplace(std::make_pair(w, std::pair<std::vector<AniData>, RectF>{})).first;
    }
    auto &[animations, rect] = it->second;

    std::shared_ptr<FullScreenEffectLock> fullscreen;
    if (fullScreenEffect) {
        fullscreen = d->m_fullScreenEffectLock.lock();
        if (!fullscreen) {
            fullscreen = std::make_shared<FullScreenEffectLock>(this);
            d->m_fullScreenEffectLock = fullscreen;
        }
    }

    if (a == CrossFadePrevious) {
        CrossFadeEffect::redirect(w);
    }

    animations.push_back(AniData(
        a, // Attribute
        meta, // Metadata
        to, // Target
        delay, // Delay
        from, // Source
        waitAtSource, // Whether the animation should be kept at source
        fullscreen, // Full screen effect lock
        keepAlive, // Keep alive flag
        shader));

    const quint64 ret_id = ++d->m_animCounter;
    AniData &animation = animations.back();
    animation.id = ret_id;

    animation.visibleRef = EffectWindowVisibleRef(w, EffectWindow::PAINT_DISABLED_BY_MINIMIZE | EffectWindow::PAINT_DISABLED_BY_DESKTOP | EffectWindow::PAINT_DISABLED);
    animation.timeLine.setDirection(TimeLine::Forward);
    animation.timeLine.setDuration(duration);
    animation.timeLine.setEasingCurve(curve);
    animation.timeLine.setSourceRedirectMode(TimeLine::RedirectMode::Strict);
    animation.timeLine.setTargetRedirectMode(TimeLine::RedirectMode::Relaxed);
    animation.itemEffect = ItemEffect(w->windowItem());

    animation.terminationFlags = TerminateAtSource;
    if (!keepAtTarget) {
        animation.terminationFlags |= TerminateAtTarget;
    }

    rect = RectF();

    d->m_animationsTouched = true;

    if (delay > 0) {
        QTimer::singleShot(delay, this, &AnimationEffect::triggerRepaint);
        if (waitAtSource) {
            w->addLayerRepaint(effects->virtualScreenGeometry());
        }
    } else {
        triggerRepaint();
    }
    if (shader) {
        CrossFadeEffect::redirect(w);
    }
    return ret_id;
}

bool AnimationEffect::retarget(quint64 animationId, FPx2 newTarget, std::optional<std::chrono::milliseconds> newRemainingTime)
{
    if (animationId == d->m_justEndedAnimation) {
        return false; // this is just ending, do not try to retarget it
    }
    for (auto &[window, pair] : d->m_animations) {
        auto &[animations, rect] = pair;
        const auto anim = std::ranges::find_if(animations, [animationId](const auto &anim) {
            return anim.id == animationId;
        });
        if (anim != animations.end()) {
            anim->from.set(interpolated(*anim, 0), interpolated(*anim, 1));
            validate(anim->attribute, anim->meta, nullptr, &newTarget, window);
            anim->to.set(newTarget[0], newTarget[1]);

            anim->timeLine.setDirection(TimeLine::Forward);
            if (newRemainingTime) {
                anim->timeLine.setDuration(*newRemainingTime);
            }
            anim->timeLine.reset();

            if (anim->attribute == CrossFadePrevious) {
                CrossFadeEffect::redirect(window);
            }

            triggerRepaint();
            return true;
        }
    }
    return false;
}

bool AnimationEffect::freezeInTime(quint64 animationId, qint64 frozenTime)
{
    if (animationId == d->m_justEndedAnimation) {
        return false; // this is just ending, do not try to retarget it
    }
    for (auto &[window, pair] : d->m_animations) {
        auto &[animations, rect] = pair;
        const auto anim = std::ranges::find_if(animations, [animationId](const auto &anim) {
            return anim.id == animationId;
        });
        if (anim != animations.end()) {
            if (frozenTime >= 0) {
                anim->timeLine.setElapsed(std::chrono::milliseconds(frozenTime));
            }
            anim->frozenTime = frozenTime;
            return true;
        }
    }
    return false;
}

bool AnimationEffect::redirect(quint64 animationId, Direction direction, TerminationFlags terminationFlags)
{
    if (animationId == d->m_justEndedAnimation) {
        return false;
    }
    for (auto &[window, pair] : d->m_animations) {
        auto &[animations, rect] = pair;
        const auto anim = std::ranges::find_if(animations, [animationId](const auto &anim) {
            return anim.id == animationId;
        });
        if (anim != animations.end()) {
            switch (direction) {
            case Backward:
                anim->timeLine.setDirection(TimeLine::Backward);
                break;
            case Forward:
                anim->timeLine.setDirection(TimeLine::Forward);
                break;
            }
            anim->terminationFlags = terminationFlags & ~TerminateAtTarget;
            return true;
        }
    }
    return false;
}

bool AnimationEffect::complete(quint64 animationId)
{
    if (animationId == d->m_justEndedAnimation) {
        return false;
    }
    for (auto &[window, pair] : d->m_animations) {
        auto &[animations, rect] = pair;
        const auto anim = std::ranges::find_if(animations, [animationId](const auto &anim) {
            return anim.id == animationId;
        });
        if (anim != animations.end()) {
            anim->timeLine.setElapsed(anim->timeLine.duration());
            unredirect(window);
            return true;
        }
    }
    return false;
}

bool AnimationEffect::cancel(quint64 animationId)
{
    if (animationId == d->m_justEndedAnimation) {
        return true; // this is just ending, do not try to cancel it but fake success
    }
    for (auto &[window, pair] : d->m_animations) {
        auto &[animations, rect] = pair;
        const auto anim = std::ranges::find_if(animations, [animationId](const auto &anim) {
            return anim.id == animationId;
        });
        if (anim != animations.end()) {
            EffectWindowDeletedRef ref = std::move(anim->deletedRef); // delete window once we're done updating m_animations
            if (std::ranges::none_of(animations, [animationId](const auto &anim) {
                return anim.id != animationId && (anim.shader || anim.attribute == AnimationEffect::CrossFadePrevious);
            })) {
                unredirect(window);
            }
            animations.erase(anim);
            if (animations.empty()) { // no other animations on the window, release it.
                disconnect(window, &EffectWindow::windowExpandedGeometryChanged,
                           this, &AnimationEffect::_windowExpandedGeometryChanged);
                d->m_animations.erase(window);
            }
            d->m_animationsTouched = true; // could be called from animationEnded
            return true;
        }
    }
    return false;
}

void AnimationEffect::animationEnded(EffectWindow *w, Attribute a, uint meta)
{
}

void AnimationEffect::genericAnimation(EffectWindow *w, WindowPaintData &data, float progress, uint meta)
{
}

Rect AnimationEffect::clipRect(const Rect &geo, const AniData &anim) const
{
    return Facet::facet_animation_clip(change(anim), geo, progress(anim));
}

void AnimationEffect::prePaintWindow(RenderView *view, EffectWindow *w, WindowPrePaintData &data)
{
    auto entry = d->m_animations.find(w);
    if (entry != d->m_animations.end()) {
        auto &[window, pair] = *entry;
        auto &[list, rect] = pair;
        for (auto &anim : list) {
            if (anim.startTime > clock() && !anim.waitAtSource) {
                continue;
            }

            if (anim.frozenTime < 0) {
                anim.timeLine.advance(view);
            }

            if (anim.attribute == Opacity || anim.attribute == CrossFadePrevious) {
                data.setTranslucent();
            } else if (!(anim.attribute == Brightness || anim.attribute == Saturation)) {
                data.setTransformed();
            }
        }
    }
    effects->prePaintWindow(view, w, data);
}

bool AnimationEffect::paintWindow(const RenderTarget &renderTarget, const RenderViewport &viewport, EffectWindow *w, int mask, const Region &deviceRegion, WindowPaintData &data)
{
    auto it = d->m_animations.find(w);
    if (it == d->m_animations.end()) {
        return effects->paintWindow(renderTarget, viewport, w, mask, deviceRegion, data);
    }
    Region effectiveDeviceRegion = deviceRegion;
    auto &[window, pair] = *it;
    auto &[list, rect] = pair;
    for (auto &anim : list) {
        if (anim.startTime > clock() && !anim.waitAtSource) {
            continue;
        }

        switch (anim.attribute) {
        case Opacity:
            data.multiplyOpacity(interpolated(anim));
            break;
        case Brightness:
            data.multiplyBrightness(interpolated(anim));
            break;
        case Saturation:
            data.multiplySaturation(interpolated(anim));
            break;
        case Scale:
        case Size:
        case Position:
        case Translation: {
            const Facet::Motion motion = Facet::facet_animation_motion(change(anim), anim.timeLine.value(), progress(anim), w->frameGeometry());
            data += motion.by;
            data.setXScale(data.xScale() * motion.scale.x());
            data.setYScale(data.yScale() * motion.scale.y());
            break;
        }
        case Clip:
            effectiveDeviceRegion &= viewport.mapToDeviceCoordinatesAligned(clipRect(w->expandedGeometry().toAlignedRect(), anim));
            break;
        case Rotation: {
            const Facet::Turn turn = Facet::facet_animation_turn(change(anim), progress(anim), w->frameGeometry());
            data.setRotationAxis((Qt::Axis)metaData(Axis, anim.meta));
            data.setRotationAngle(turn.angle);
            data.setRotationOrigin(QVector3D(turn.around));
            break;
        }
        case Generic:
            genericAnimation(w, data, progress(anim), anim.meta);
            break;
        case CrossFadePrevious:
            data.setCrossFadeProgress(progress(anim));
            break;
        case Shader:
            if (anim.shader) {
                ShaderBinder binder{anim.shader};
                anim.shader->setUniform("animationProgress", progress(anim));
                setShader(w, anim.shader);
            }
            break;
        case ShaderUniform:
            if (anim.shader) {
                ShaderBinder binder{anim.shader};
                anim.shader->setUniform("animationProgress", progress(anim));
                anim.shader->setUniform(anim.meta, interpolated(anim));
                setShader(w, anim.shader);
            }
            break;
        default:
            break;
        }
    }
    return effects->paintWindow(renderTarget, viewport, w, mask, effectiveDeviceRegion, data);
}

void AnimationEffect::postPaintScreen()
{
    d->m_animationsTouched = false;
    bool damageDirty = false;
    std::vector<EffectWindowDeletedRef> zombies;

    for (auto entry = d->m_animations.begin(); entry != d->m_animations.end();) {
        bool invalidateLayerRect = false;
        EffectWindow *const window = entry->first;
        for (auto anim = entry->second.first.begin(); anim != entry->second.first.end();) {
            if (anim->isActive() || (anim->startTime > clock() && !anim->waitAtSource)) {
                ++anim;
                continue;
            }
            const quint64 ended = anim->id;
            d->m_justEndedAnimation = ended;
            if (std::ranges::none_of(entry->second.first, [anim](const auto &other) {
                return anim->id != other.id && (other.shader || other.attribute == AnimationEffect::CrossFadePrevious);
            })) {
                unredirect(window);
            }
            animationEnded(window, anim->attribute, anim->meta);
            d->m_justEndedAnimation = 0;
            // NOTICE animationEnded is an external call and might have called "::animate"
            // as a result our iterators could now point random junk on the heap
            // so we've to restore the former states, ie. find our window list and animation
            if (d->m_animationsTouched) {
                d->m_animationsTouched = false;
                entry = std::ranges::find_if(d->m_animations, [window](const auto &pair) {
                    return pair.first == window;
                });
                if (entry == d->m_animations.end()) {
                    break; // the window is gone
                }
                // It may also have cancelled others, so this one isn't necessarily where it was.
                anim = std::ranges::find(entry->second.first, ended, &AniData::id);
                if (anim == entry->second.first.end()) {
                    anim = entry->second.first.begin();
                    continue;
                }
            }
            // If it's a closed window, keep it alive for a little bit longer until we're done
            // updating m_animations. Otherwise our windowDeleted slot can access m_animations
            // while we still modify it.
            if (!anim->deletedRef.isNull()) {
                zombies.emplace_back(std::move(anim->deletedRef));
            }
            anim = entry->second.first.erase(anim);
            invalidateLayerRect = damageDirty = true;
        }
        if (entry == d->m_animations.end()) {
            // Nobody knows which ones were already looked at. Those that ended are no longer there, so this doesn't take long.
            entry = d->m_animations.begin();
            damageDirty = true;
            continue;
        }
        if (entry->second.first.empty()) {
            disconnect(window, &EffectWindow::windowExpandedGeometryChanged,
                       this, &AnimationEffect::_windowExpandedGeometryChanged);
            effects->addRepaint(entry->second.second);
            entry = d->m_animations.erase(entry);
        } else {
            if (invalidateLayerRect) {
                entry->second.second = RectF(); // invalidate
            }
            ++entry;
        }
    }

    if (damageDirty) {
        updateLayerRepaints();
    }
    if (d->m_needSceneRepaint) {
        effects->addRepaintFull();
    } else {
        for (const auto &[window, pair] : d->m_animations) {
            const auto &[data, rect] = pair;
            for (const auto &anim : data) {
                if (anim.startTime > clock()) {
                    continue;
                }
                if (!anim.timeLine.done()) {
                    window->addLayerRepaint(rect);
                    break;
                }
            }
        }
    }

    effects->postPaintScreen();
}

float AnimationEffect::interpolated(const AniData &a, int i) const
{
    return a.from[i] + a.timeLine.value() * (a.to[i] - a.from[i]);
}

float AnimationEffect::progress(const AniData &a) const
{
    return a.startTime < clock() ? a.timeLine.value() : 0.0;
}

// TODO - get this out of the header - the functionpointer usage of QEasingCurve somehow sucks ;-)
// qreal AnimationEffect::qecGaussian(qreal progress) // exp(-5*(2*x-1)^2)
// {
//     progress = 2*progress - 1;
//     progress *= -5*progress;
//     return qExp(progress);
// }

int AnimationEffect::metaData(MetaType type, uint meta)
{
    switch (type) {
    case SourceAnchor:
        return ((meta >> 5) & 0x1f);
    case TargetAnchor:
        return (meta & 0x1f);
    case RelativeSourceX:
    case RelativeSourceY:
    case RelativeTargetX:
    case RelativeTargetY: {
        const int shift = 10 + type - RelativeSourceX;
        return ((meta >> shift) & 1);
    }
    case Axis:
        return ((meta >> 10) & 3);
    default:
        return 0;
    }
}

void AnimationEffect::setMetaData(MetaType type, uint value, uint &meta)
{
    switch (type) {
    case SourceAnchor:
        meta &= ~(0x1f << 5);
        meta |= ((value & 0x1f) << 5);
        break;
    case TargetAnchor:
        meta &= ~(0x1f);
        meta |= (value & 0x1f);
        break;
    case RelativeSourceX:
    case RelativeSourceY:
    case RelativeTargetX:
    case RelativeTargetY: {
        const int shift = 10 + type - RelativeSourceX;
        if (value) {
            meta |= (1 << shift);
        } else {
            meta &= ~(1 << shift);
        }
        break;
    }
    case Axis:
        meta &= ~(3 << 10);
        meta |= ((value & 3) << 10);
        break;
    default:
        break;
    }
}

void AnimationEffect::triggerRepaint()
{
    for (auto &[window, pair] : d->m_animations) {
        pair.second = RectF();
    }
    updateLayerRepaints();
    if (d->m_needSceneRepaint) {
        effects->addRepaintFull();
    } else {
        for (const auto &[window, pair] : d->m_animations) {
            window->addLayerRepaint(pair.second);
        }
    }
}

static Facet::Running running(const AniData &anim)
{
    Facet::Running result{change(anim), 0, 1};
    // Most curves stay between the start and the target.
    if (const QEasingCurve curve = anim.timeLine.easingCurve(); curve.type() >= QEasingCurve::InElastic) {
        for (int i = 0; i <= 128; ++i) {
            const qreal value = curve.valueForProgress(i / 128.0);
            result.lowest = std::min(result.lowest, value);
            result.highest = std::max(result.highest, value);
        }
        // The highest point may be between two of these.
        result.lowest -= result.lowest < 0 ? 0.002 : 0;
        result.highest += result.highest > 1 ? 0.002 : 0;
    }
    return result;
}

void AnimationEffect::updateLayerRepaints()
{
    d->m_needSceneRepaint = false;
    for (auto &[window, pair] : d->m_animations) {
        auto &[data, rect] = pair;
        if (!rect.isNull()) {
            continue;
        }
        std::vector<Facet::Running> visible;
        for (const AniData &anim : data) {
            // Before the start, it may already be where it starts from.
            if (anim.startTime <= clock() || (anim.waitAtSource && anim.attribute != Generic)) {
                visible.push_back(running(anim));
            }
        }
        switch (Facet::facet_animation_extent(visible.data(), visible.size(), window->frameGeometry(), window->expandedGeometry(), rect)) {
        case Facet::Extent::Nothing:
        case Facet::Extent::Window:
            break;
        case Facet::Extent::AllScreens:
            rect = Rect(QPoint(0, 0), effects->virtualScreenSize());
            break;
        case Facet::Extent::Scene:
            d->m_needSceneRepaint = true; // we don't know whether this will change visual stacking order
            return;
        }
    }
}

void AnimationEffect::_windowExpandedGeometryChanged(KWin::EffectWindow *w)
{
    const auto entry = d->m_animations.find(w);
    if (entry != d->m_animations.end()) {
        auto &[data, rect] = entry->second;
        rect = RectF();
        updateLayerRepaints();
        if (!rect.isNull()) { // actually got updated, ie. is in use - ensure it gets a repaint
            w->addLayerRepaint(rect);
        }
    }
}

void AnimationEffect::_windowClosed(EffectWindow *w)
{
    auto it = d->m_animations.find(w);
    if (it == d->m_animations.end()) {
        return;
    }
    auto &[animations, rect] = it->second;
    for (auto &animation : animations) {
        if (animation.keepAlive) {
            animation.deletedRef = EffectWindowDeletedRef(w);
        }
    }
}

void AnimationEffect::_windowDeleted(EffectWindow *w)
{
    d->m_animations.erase(w);
    d->m_animationsTouched = true; // could be called from animationEnded
}

QString AnimationEffect::debug(const QString &parameter) const
{
    QString dbg;
    if (d->m_animations.empty()) {
        dbg = QStringLiteral("No window is animated");
    } else {
        for (const auto &[window, pair] : d->m_animations) {
            const auto &[data, rect] = pair;
            QString caption = window->isDeleted() ? QStringLiteral("[Deleted]") : window->caption();
            if (caption.isEmpty()) {
                caption = QStringLiteral("[Untitled]");
            }
            dbg += QLatin1StringView("Animating window: ") + caption + QLatin1Char('\n');
            for (const auto &anim : data) {
                dbg += anim.debugInfo();
            }
        }
    }
    return dbg;
}

const AnimationEffect::AniMap &AnimationEffect::state() const
{
    return d->m_animations;
}

} // namespace KWin

#include "moc_animationeffect.cpp"
