/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2010 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "screenshot.h"
#include "screenshotdbusinterface2.h"

#include "compositor.h"
#include "core/output.h"
#include "core/renderdevice.h"
#include "core/rendertarget.h"
#include "core/renderviewport.h"
#include "effect/effect.h"
#include "facet/shot.h"
#include "opengl/eglbackend.h"
#include "opengl/glplatform.h"
#include "opengl/glutils.h"
#include "scene/decorationitem.h"
#include "scene/item.h"
#include "scene/itemrenderer.h"
#include "scene/shadowitem.h"
#include "scene/surfaceitem.h"
#include "scene/windowitem.h"
#include "scene/workspacescene.h"
#include "screenshotlayer.h"
#include "window.h"
#include "workspace.h"

namespace KWin
{

static bool shouldFilterWindowFromCapture(Window *window, std::optional<pid_t> pidToHide)
{
    return window->excludeFromCapture() || (pidToHide.has_value() && window->pid() == *pidToHide);
}

ScreenShotManager::ScreenShotManager()
    : m_dbusInterface2(new ScreenShotDBusInterface2(this))
{
}

ScreenShotManager::~ScreenShotManager()
{
}

// TODO share code with the screencast plugin?

// If the graphics card can't give the picture, nobody gets to see what was in that memory before.
static std::optional<QImage> readBack(EglContext &context, GLFramebuffer *from, const GLTexture *texture, QImage::Format format, double scale)
{
    QImage snapshot(texture->size(), format);
    if (snapshot.isNull()) {
        return std::nullopt;
    }
    checkGLError("before a screenshot"); // Those of others don't count.
    GLFramebuffer::pushFramebuffer(from);
    context.glReadnPixels(0, 0, snapshot.width(), snapshot.height(), GL_RGBA, GL_UNSIGNED_BYTE, snapshot.sizeInBytes(), snapshot.bits());
    GLFramebuffer::popFramebuffer();
    if (checkGLError("a screenshot")) {
        return std::nullopt;
    }
    snapshot.setDevicePixelRatio(scale);
    return snapshot;
}

// The screen is the one that the picture is for, or any if it's of a part of the desktop.
static std::optional<QImage> takeScreenShot(const Facet::Shot &shot, LogicalOutput *screen, ScreenShotFlags flags, std::optional<pid_t> pidToHide)
{
    RenderDevice *device = Compositor::self()->primaryDevice();
    const auto context = device->eglContext();
    if (!context || !context->makeCurrent()) {
        return std::nullopt;
    }

    if (!Facet::facet_shot_fits(shot)) {
        return std::nullopt;
    }
    const auto offscreenTexture = GLTexture::allocate(GL_RGBA8, shot.size);
    if (!offscreenTexture) {
        return std::nullopt;
    }
    offscreenTexture->setContentTransform(OutputTransform::FlipY);
    offscreenTexture->setFilter(GL_LINEAR);
    offscreenTexture->setWrapMode(GL_CLAMP_TO_EDGE);
    const auto target = std::make_unique<GLFramebuffer>(offscreenTexture.get());
    if (!target->valid()) {
        return std::nullopt;
    }

    ScreenshotLayer layer(screen, target.get());
    if (!layer.preparePresentationTest()) {
        return std::nullopt;
    }

    SceneView sceneView(kwinApp()->scene(), screen, nullptr, &layer, device);
    std::unique_ptr<ItemTreeView> cursorView;
    if (!(flags & ScreenShotIncludeCursor)) {
        cursorView = std::make_unique<ItemTreeView>(&sceneView, kwinApp()->scene()->cursorItem(), workspace()->outputs().front(), nullptr, nullptr);
        cursorView->setExclusive(true);
    }
    sceneView.addWindowFilter([pidToHide](Window *window) {
        return shouldFilterWindowFromCapture(window, pidToHide);
    });
    const Rect fullDamage = Rect(QPoint(), target->size());
    sceneView.setViewport(shot.area);
    sceneView.setScale(shot.scale);

    sceneView.prePaint();
    const auto _ = qScopeGuard([&sceneView]() {
        sceneView.postPaint();
    });

    const auto beginInfo = layer.beginFrame();
    if (!beginInfo) {
        return std::nullopt;
    }
    sceneView.paint(beginInfo->renderTarget, QPoint(), fullDamage);
    if (!layer.endFrame(fullDamage, fullDamage, nullptr)) {
        return std::nullopt;
    }

    return readBack(*context, target.get(), offscreenTexture.get(), QImage::Format_RGBX8888, shot.scale);
}

std::optional<QImage> ScreenShotManager::takeScreenShot(LogicalOutput *screen, ScreenShotFlags flags, std::optional<pid_t> pidToHide)
{
    return KWin::takeScreenShot(Facet::facet_shot_screen(screen->geometryF(), screen->scale(), flags), screen, flags, pidToHide);
}

std::optional<QImage> ScreenShotManager::takeScreenShot(const Rect &area, ScreenShotFlags flags, std::optional<pid_t> pidToHide)
{
    const auto outputs = workspace()->outputs();
    QVarLengthArray<double, 8> scales;
    for (const LogicalOutput *output : outputs) {
        scales.append(output->scale());
    }
    return KWin::takeScreenShot(Facet::facet_shot_part(area, scales.data(), scales.size(), flags), outputs.front(), flags, pidToHide);
}

std::optional<QImage> ScreenShotManager::takeScreenShot(Window *window, ScreenShotFlags flags)
{
    if (window->excludeFromCapture()) {
        return std::nullopt;
    }

    RenderDevice *device = Compositor::self()->primaryDevice();
    const auto context = device->eglContext();
    if (!context || !context->makeCurrent()) {
        return std::nullopt;
    }

    WindowItem *item = window->windowItem();
    const auto shot = Facet::facet_shot_window({window->visibleGeometry(), window->frameGeometry(), window->clientGeometry()}, item->decorationItem(), window->targetScale(), flags);
    if (!Facet::facet_shot_fits(shot)) {
        return std::nullopt;
    }
    const auto offscreenTexture = GLTexture::allocate(GL_RGBA8, shot.size);
    if (!offscreenTexture) {
        return std::nullopt;
    }
    offscreenTexture->setContentTransform(OutputTransform::FlipY);

    GLFramebuffer offscreenTarget(offscreenTexture.get());
    if (!offscreenTarget.valid()) {
        return std::nullopt;
    }

    RenderTarget renderTarget(&offscreenTarget);
    RenderViewport viewport(shot.area, shot.scale, renderTarget, QPoint());

    WorkspaceScene *scene = kwinApp()->scene();
    auto renderer = scene->renderer(device);

    if (!renderer->beginFrame(renderTarget, viewport)) {
        return std::nullopt;
    }
    glClearColor(0.0, 0.0, 0.0, 0.0);
    glClear(GL_COLOR_BUFFER_BIT);
    const bool withDecoration = flags & ScreenShotIncludeDecoration, withShadow = Facet::facet_shot_has_shadow(flags);
    const bool windowRender = renderer->renderItem(renderTarget, viewport, item, Scene::PAINT_WINDOW_TRANSFORMED, Region::infinite(), WindowPaintData{}, [=](Item *part) {
        return (!withDecoration && part == item->decorationItem()) || (!withShadow && part == item->shadowItem());
    }, {});
    if (!windowRender) {
        return std::nullopt;
    }
    if ((flags & ScreenShotFlag::ScreenShotIncludeCursor) && scene->cursorItem()->isVisible()) {
        if (!renderer->renderItem(renderTarget, viewport, scene->cursorItem(), 0, Region::infinite(), WindowPaintData{}, {}, {})) {
            return std::nullopt;
        }
    }
    renderer->endFrame();

    return readBack(*context, &offscreenTarget, offscreenTexture.get(), QImage::Format_RGBA8888_Premultiplied, shot.scale);
}

} // namespace KWin

#include "moc_screenshot.cpp"
