/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2010 Sebastian Sauer <sebsauer@kdab.com>
    SPDX-FileCopyrightText: 2025 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "zoom.h"
#include "core/rendertarget.h"
#include "core/renderviewport.h"
#include "cursor.h"
#include "effect/effecthandler.h"
#include "focustracker.h"
#include "opengl/glutils.h"
#include "textcarettracker.h"
#include "utils/keys.h"
#include "zoomconfig.h"

#include <KConfigGroup>
#include <KGlobalAccel>
#include <KLocalizedString>
#include <KStandardActions>

#include <QAction>
#include <QTimer>
#include <QVarLengthArray>

using namespace std::chrono_literals;

static void ensureResources()
{
    // Must initialize resources manually because the effect is a static lib.
    Q_INIT_RESOURCE(zoom);
}

namespace KWin
{

ZoomEffect::ZoomEffect()
{
    ensureResources();

    m_configurationTimer = std::make_unique<QTimer>();
    m_configurationTimer->setInterval(1s);
    m_configurationTimer->setSingleShot(true);
    connect(m_configurationTimer.get(), &QTimer::timeout, this, &ZoomEffect::saveInitialZoom);

    ZoomConfig::instance(effects->config());

    QAction *a = nullptr;

    a = KStandardActions::zoomIn(this, &ZoomEffect::zoomIn, this);
    KGlobalAccel::setGlobalShortcut(a, QList<QKeySequence>{{Qt::META | Qt::Key_Plus}, {Qt::META | Qt::Key_Equal}});
    QAction *zoomInAction = a;

    a = KStandardActions::zoomOut(this, &ZoomEffect::zoomOut, this);
    KGlobalAccel::setGlobalShortcut(a, QKeySequence(Qt::META | Qt::Key_Minus));
    QAction *zoomOutAction = a;

    KGlobalAccel::setInverseShortcutActions(zoomInAction, zoomOutAction);

    a = KStandardActions::actualSize(this, &ZoomEffect::actualSize, this);
    KGlobalAccel::setGlobalShortcut(a, QKeySequence(Qt::META | Qt::Key_0));

    m_touchpadAction = std::make_unique<QAction>();
    connect(m_touchpadAction.get(), &QAction::triggered, this, [this]() {
        wish(Facet::ZoomWish::LetGo);
    });
    effects->registerTouchpadPinchShortcut(PinchDirection::Expanding, 3, m_touchpadAction.get(), [this](qreal progress) {
        wish(Facet::ZoomWish::Spread, progress, true);
    });
    effects->registerTouchpadPinchShortcut(PinchDirection::Contracting, 3, m_touchpadAction.get(), [this](qreal progress) {
        wish(Facet::ZoomWish::Squeeze, progress, true);
    });

    a = new QAction(this);
    a->setObjectName(QStringLiteral("MoveZoomLeft"));
    a->setText(i18n("Move Zoomed Area to Left"));
    KGlobalAccel::setGlobalShortcut(a, QList<QKeySequence>());
    connect(a, &QAction::triggered, this, &ZoomEffect::moveZoomLeft);
    QAction *moveZoomLeftAction = a;

    a = new QAction(this);
    a->setObjectName(QStringLiteral("MoveZoomRight"));
    a->setText(i18n("Move Zoomed Area to Right"));
    KGlobalAccel::setGlobalShortcut(a, QList<QKeySequence>());
    connect(a, &QAction::triggered, this, &ZoomEffect::moveZoomRight);
    QAction *moveZoomRightAction = a;

    KGlobalAccel::setInverseShortcutActions(moveZoomLeftAction, moveZoomRightAction);

    a = new QAction(this);
    a->setObjectName(QStringLiteral("MoveZoomUp"));
    a->setText(i18n("Move Zoomed Area Upwards"));
    KGlobalAccel::setGlobalShortcut(a, QList<QKeySequence>());
    connect(a, &QAction::triggered, this, &ZoomEffect::moveZoomUp);
    QAction *moveZoomUpAction = a;

    a = new QAction(this);
    a->setObjectName(QStringLiteral("MoveZoomDown"));
    a->setText(i18n("Move Zoomed Area Downwards"));
    KGlobalAccel::setGlobalShortcut(a, QList<QKeySequence>());
    connect(a, &QAction::triggered, this, &ZoomEffect::moveZoomDown);
    QAction *moveZoomDownAction = a;

    KGlobalAccel::setInverseShortcutActions(moveZoomUpAction, moveZoomDownAction);

    m_timeline.setDuration(350);
    m_timeline.setFrameRange(0, 100);
    connect(&m_timeline, &QTimeLine::frameChanged, this, &ZoomEffect::timelineFrameChanged);
    connect(effects, &EffectsHandler::windowAdded, this, &ZoomEffect::slotWindowAdded);
    connect(effects, &EffectsHandler::screenRemoved, this, &ZoomEffect::slotScreenRemoved);

    const auto windows = effects->stackingOrder();
    for (EffectWindow *w : windows) {
        slotWindowAdded(w);
    }

    reconfigure(ReconfigureAll);

    const double initialZoom = ZoomConfig::initialZoom();
    if (initialZoom > 1.0) {
        wish(Facet::ZoomWish::To, initialZoom);
    }
}

ZoomEffect::~ZoomEffect()
{
    // Save the zoom value.
    saveInitialZoom();
}

void ZoomEffect::reconfigure(ReconfigureFlags)
{
    ZoomConfig::self()->read();
    m_pixelGridZoom = ZoomConfig::pixelGridZoom();

    if (ZoomConfig::enableFocusTracking()) {
        if (m_state.target > 1) {
            trackFocus();
        }
    } else {
#if KWIN_BUILD_QACCESSIBILITYCLIENT
        m_focusTracker.reset();
#endif
    }

    if (ZoomConfig::enableTextCaretTracking()) {
        if (m_state.target > 1) {
            trackTextCaret();
        }
    } else {
        m_textCaretTracker.reset();
    }

    const Facet::ZoomSettings settings{
        .factor = ZoomConfig::zoomFactor(),
        .moving = ZoomConfig::moveFactor(),
        .tracking = ZoomConfig::mouseTracking(),
        .delay = int32_t(ZoomConfig::focusDelay()),
    };
    Facet::facet_zoom_configure(m_state, settings, ZoomConfig::enableFocusTracking() || ZoomConfig::enableTextCaretTracking());

    const Qt::KeyboardModifiers pointerAxisModifiers = stringToKeyboardModifiers(ZoomConfig::pointerAxisGestureModifiers());
    if (m_axisModifiers != pointerAxisModifiers) {
        m_zoomInAxisAction.reset();
        m_zoomOutAxisAction.reset();
        m_axisModifiers = pointerAxisModifiers;

        if (pointerAxisModifiers) {
            m_zoomInAxisAction = std::make_unique<QAction>();
            connect(m_zoomInAxisAction.get(), &QAction::triggered, this, [this]() {
                wish(Facet::ZoomWish::In, 0, true);
            });
            effects->registerAxisShortcut(pointerAxisModifiers, PointerAxisUp, m_zoomInAxisAction.get());

            m_zoomOutAxisAction = std::make_unique<QAction>();
            connect(m_zoomOutAxisAction.get(), &QAction::triggered, this, [this]() {
                wish(Facet::ZoomWish::Out, 0, true);
            });
            effects->registerAxisShortcut(pointerAxisModifiers, PointerAxisDown, m_zoomOutAxisAction.get());
        }
    }

    bool usePatternUpscaler = ZoomConfig::usePatternUpscaler();
    if (usePatternUpscaler != m_usePatternUpscaler) {
        m_usePatternUpscaler = usePatternUpscaler;
        effects->addRepaintFull();
    }
}

void ZoomEffect::prePaintScreen(ScreenPrePaintData &data)
{
    data.mask |= PAINT_SCREEN_TRANSFORMED;
    const int time = m_state.zoom != m_state.target ? m_clock.tick(data.view).count() : 0;
    const auto total = animationTime(std::chrono::milliseconds(Facet::facet_zoom_duration(m_state)));

    QVarLengthArray<Rect, 8> screens;
    if (Facet::facet_zoom_pushes(m_state)) {
        const auto outputs = effects->screens();
        for (const LogicalOutput *output : outputs) {
            screens.append(output->geometry());
        }
    }
    Facet::facet_zoom_frame(m_state, time, total.count(), effects->virtualScreenSize(), screens.constData(), screens.size());

    effects->prePaintScreen(data);
}

ZoomEffect::OffscreenData *ZoomEffect::ensureOffscreenData(const RenderTarget &renderTarget, const RenderViewport &viewport, LogicalOutput *screen)
{
    const QSize nativeSize = viewport.deviceSize();

    // TODO this should be per view, rather than per logical screen.
    OffscreenData &data = m_offscreenData[screen];
    data.viewport = viewport.renderRect();
    data.color = renderTarget.colorDescription();

    const GLenum textureFormat = renderTarget.colorDescription() == ColorDescription::sRGB ? GL_RGBA8 : GL_RGBA16F;
    if (!data.texture || data.texture->size() != nativeSize || data.texture->internalFormat() != textureFormat) {
        data.texture = GLTexture::allocate(textureFormat, nativeSize);
        if (!data.texture) {
            return nullptr;
        }
        data.texture->setFilter(GL_LINEAR);
        data.texture->setWrapMode(GL_CLAMP_TO_EDGE);
        data.framebuffer = std::make_unique<GLFramebuffer>(data.texture.get());
    }

    return &data;
}

GLShader *ZoomEffect::shaderForZoom(double zoom)
{
    if (zoom >= m_pixelGridZoom) {
        if (!m_pixelGridShader) {
            m_pixelGridShader = ShaderManager::instance()->generateShaderFromFile(ShaderTrait::MapTexture, QString(), QStringLiteral(":/effects/zoom/shaders/pixelgrid.frag"));
        }
        if (m_pixelGridShader) {
            return m_pixelGridShader.get();
        }
    }

    if (m_usePatternUpscaler) {
        if (!m_upscalerShader) {
            m_upscalerShader = ShaderManager::instance()->generateShaderFromFile(ShaderTrait::MapTexture, QString(), QStringLiteral(":/effects/zoom/shaders/upscaler.frag"));
        }
        if (m_upscalerShader) {
            return m_upscalerShader.get();
        }

        // if the shader doesn't load, disable the setting so we don't keep trying each repaint.
        m_usePatternUpscaler = false;
    }

    return ShaderManager::instance()->shader(ShaderTrait::MapTexture | ShaderTrait::TransformColorspace);
}

bool ZoomEffect::paintScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int mask, const Region &deviceRegion, LogicalOutput *screen)
{
    OffscreenData *offscreenData = ensureOffscreenData(renderTarget, viewport, screen);
    if (!offscreenData) {
        EglContext::currentContext()->setFailed();
        return false;
    }

    // Render the scene in an offscreen texture and then upscale it.
    RenderTarget offscreenRenderTarget(offscreenData->framebuffer.get(), renderTarget.colorDescription());
    RenderViewport offscreenViewport(viewport.renderRect(), viewport.scale(), offscreenRenderTarget, QPoint());
    GLFramebuffer::pushFramebuffer(offscreenData->framebuffer.get());
    if (!effects->paintScreen(offscreenRenderTarget, offscreenViewport, mask, deviceRegion, screen)) {
        return false;
    }
    GLFramebuffer::popFramebuffer();

    const auto scale = viewport.scale();

    // Render transformed offscreen texture.
    glClearColor(0.0, 0.0, 0.0, 0.0);
    glClear(GL_COLOR_BUFFER_BIT);

    GLShader *shader = shaderForZoom(m_state.zoom);
    ShaderManager::instance()->pushShader(shader);
    shader->setUniform("zoomLevel", m_state.zoom);
    for (auto &[screen, offscreen] : m_offscreenData) {
        QMatrix4x4 matrix;
        matrix.translate(m_state.translation.x() * scale, m_state.translation.y() * scale);
        matrix.scale(m_state.zoom, m_state.zoom);
        matrix.translate(offscreen.viewport.x() * scale, offscreen.viewport.y() * scale);

        shader->setUniform(GLShader::Mat4Uniform::ModelViewProjectionMatrix, viewport.projectionMatrix() * matrix);
        shader->setUniform(GLShader::IntUniform::TextureWidth, offscreen.texture->width());
        shader->setUniform(GLShader::IntUniform::TextureHeight, offscreen.texture->height());
        shader->setColorspaceUniforms(offscreen.color, renderTarget.colorDescription(), RenderingIntent::Perceptual);

        offscreen.texture->render(offscreen.viewport.size() * scale);
    }
    ShaderManager::instance()->popShader();
    return true;
}

void ZoomEffect::postPaintScreen()
{
    if (m_state.zoom == m_state.target) {
        m_clock.reset();
    }

    if (m_state.zoom == 1.0 || m_state.zoom != m_state.target) {
        // Either animation is running or the zoom effect has stopped.
        effects->addRepaintFull();
    }

    effects->postPaintScreen();
}

void ZoomEffect::wish(Facet::ZoomWish wish, double number, bool withPointer)
{
    const Facet::ZoomChange change = Facet::facet_zoom_wish(m_state, wish, number, effects->cursorPos().toPoint());
    if (change == Facet::ZoomChange::Nothing) {
        return;
    }
    if (change == Facet::ZoomChange::Begins) {
        if (ZoomConfig::enableTextCaretTracking()) {
            trackTextCaret();
            // It says when it moves, but not where it is already. With the wheel or the fingers, it begins at the pointer.
            if (const auto caret = m_textCaretTracker->caret(); caret && !withPointer) {
                moveFocus(caret->center());
            }
        }
        if (ZoomConfig::enableFocusTracking()) {
            trackFocus();
        }
        connect(effects, &EffectsHandler::mouseChanged, this, &ZoomEffect::slotMouseChanged);
    } else if (change == Facet::ZoomChange::Ends) {
        m_textCaretTracker.reset();
#if KWIN_BUILD_QACCESSIBILITYCLIENT
        m_focusTracker.reset();
#endif
        disconnect(effects, &EffectsHandler::mouseChanged, this, &ZoomEffect::slotMouseChanged);
    }
    m_configurationTimer->start();
    effects->addRepaintFull();
}

void ZoomEffect::zoomIn()
{
    wish(Facet::ZoomWish::In);
}

void ZoomEffect::zoomOut()
{
    wish(Facet::ZoomWish::Out);
}

void ZoomEffect::actualSize()
{
    wish(Facet::ZoomWish::Off);
}

void ZoomEffect::timelineFrameChanged(int /* frame */)
{
    Facet::facet_zoom_glide(m_state, effects->virtualScreenSize());
    effects->addRepaintFull();
}

void ZoomEffect::moveZoom(int x, int y)
{
    if (m_timeline.state() == QTimeLine::Running) {
        m_timeline.stop();
    }
    Facet::facet_zoom_shove(m_state, x, y, effects->virtualScreenSize());
    m_timeline.start();
}

void ZoomEffect::moveZoomLeft()
{
    moveZoom(-1, 0);
}

void ZoomEffect::moveZoomRight()
{
    moveZoom(1, 0);
}

void ZoomEffect::moveZoomUp()
{
    moveZoom(0, -1);
}

void ZoomEffect::moveZoomDown()
{
    moveZoom(0, 1);
}

static int64_t now()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

void ZoomEffect::slotMouseChanged(const QPointF &pos, const QPointF &old)
{
    if (pos != old && Facet::facet_zoom_pointer(m_state, pos.toPoint(), now())) {
        effects->addRepaintFull();
    }
}

void ZoomEffect::slotWindowAdded(EffectWindow *w)
{
    connect(w, &EffectWindow::windowDamaged, this, &ZoomEffect::slotWindowDamaged);
}

void ZoomEffect::slotWindowDamaged()
{
    if (m_state.zoom != 1.0) {
        effects->addRepaintFull();
    }
}

void ZoomEffect::slotScreenRemoved(LogicalOutput *screen)
{
    if (auto it = m_offscreenData.find(screen); it != m_offscreenData.end()) {
        effects->makeOpenGLContextCurrent();
        m_offscreenData.erase(it);
    }
}

void ZoomEffect::moveFocus(const QPointF &point)
{
    if (Facet::facet_zoom_focus(m_state, point.toPoint(), now())) {
        effects->addRepaintFull();
    }
}

bool ZoomEffect::isActive() const
{
    return Facet::facet_zoom_active(m_state);
}

int ZoomEffect::requestedEffectChainPosition() const
{
    return 10;
}

qreal ZoomEffect::configuredZoomFactor() const
{
    return m_state.settings.factor;
}

int ZoomEffect::configuredMouseTracking() const
{
    return m_state.settings.tracking;
}

int ZoomEffect::configuredFocusDelay() const
{
    return m_state.settings.delay;
}

qreal ZoomEffect::configuredMoveFactor() const
{
    return m_state.settings.moving;
}

qreal ZoomEffect::targetZoom() const
{
    return m_state.target;
}

void ZoomEffect::saveInitialZoom()
{
    ZoomConfig::setInitialZoom(m_state.target);
    ZoomConfig::self()->save();
}

void ZoomEffect::trackTextCaret()
{
    m_textCaretTracker = std::make_unique<TextCaretTracker>();
    connect(m_textCaretTracker.get(), &TextCaretTracker::moved, this, &ZoomEffect::moveFocus);
}

void ZoomEffect::trackFocus()
{
#if KWIN_BUILD_QACCESSIBILITYCLIENT
    // Dbus-based focus tracking is disabled on wayland because libqaccessibilityclient has
    // blocking dbus calls, which can result in kwin_wayland lockups.

    static bool forceFocusTracking = qEnvironmentVariableIntValue("KWIN_WAYLAND_ZOOM_FORCE_LEGACY_FOCUS_TRACKING");
    if (!forceFocusTracking) {
        return;
    }

    m_focusTracker = std::make_unique<FocusTracker>();
    connect(m_focusTracker.get(), &FocusTracker::moved, this, &ZoomEffect::moveFocus);
#endif
}

} // namespace

#include "moc_zoom.cpp"
