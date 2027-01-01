/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2007 Christian Nitschkowski <christian.nitschkowski@kdemail.net>
    SPDX-FileCopyrightText: 2023 Andrew Shark <ashark at linuxcomp.ru>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "mousemark.h"
#include "mousemarklogging.h"

// KConfigSkeleton
#include "mousemarkconfig.h"

#include "core/rendertarget.h"
#include "core/renderviewport.h"
#include "effect/effecthandler.h"
#include "opengl/glplatform.h"
#include <KGlobalAccel>
#include <KLocalizedString>
#include <QAction>

namespace KWin
{

MouseMarkEffect::MouseMarkEffect()
{
    MouseMarkConfig::instance(effects->config());
    QAction *a = new QAction(this);
    a->setObjectName(QStringLiteral("ClearMouseMarks"));
    a->setText(i18n("Clear All Mouse Marks"));
    KGlobalAccel::self()->setGlobalShortcut(a, QKeySequence(Qt::SHIFT | Qt::META | Qt::Key_F11));
    connect(a, &QAction::triggered, this, &MouseMarkEffect::clear);
    a = new QAction(this);
    a->setObjectName(QStringLiteral("ClearLastMouseMark"));
    a->setText(i18n("Clear Last Mouse Mark"));
    KGlobalAccel::self()->setGlobalShortcut(a, QKeySequence(Qt::SHIFT | Qt::META | Qt::Key_F12));
    connect(a, &QAction::triggered, this, &MouseMarkEffect::clearLast);

    connect(effects, &EffectsHandler::mouseChanged, this, &MouseMarkEffect::slotMouseChanged);
    connect(effects, &EffectsHandler::screenLockingChanged, this, &MouseMarkEffect::screenLockingChanged);
    reconfigure(ReconfigureAll);
}

MouseMarkEffect::~MouseMarkEffect()
{
}

void MouseMarkEffect::reconfigure(ReconfigureFlags)
{
    m_freedraw_modifiers = Qt::KeyboardModifiers();
    m_arrowdraw_modifiers = Qt::KeyboardModifiers();
    MouseMarkConfig::self()->read();
    // What the settings offer. Without any width nothing gets painted again.
    width = std::clamp<qint64>(MouseMarkConfig::lineWidth(), 1, 10);
    color = MouseMarkConfig::color();
    color.setAlphaF(1.0);
    if (MouseMarkConfig::freedrawshift()) {
        m_freedraw_modifiers |= Qt::ShiftModifier;
    }
    if (MouseMarkConfig::freedrawalt()) {
        m_freedraw_modifiers |= Qt::AltModifier;
    }
    if (MouseMarkConfig::freedrawcontrol()) {
        m_freedraw_modifiers |= Qt::ControlModifier;
    }
    if (MouseMarkConfig::freedrawmeta()) {
        m_freedraw_modifiers |= Qt::MetaModifier;
    }

    if (MouseMarkConfig::arrowdrawshift()) {
        m_arrowdraw_modifiers |= Qt::ShiftModifier;
    }
    if (MouseMarkConfig::arrowdrawalt()) {
        m_arrowdraw_modifiers |= Qt::AltModifier;
    }
    if (MouseMarkConfig::arrowdrawcontrol()) {
        m_arrowdraw_modifiers |= Qt::ControlModifier;
    }
    if (MouseMarkConfig::arrowdrawmeta()) {
        m_arrowdraw_modifiers |= Qt::MetaModifier;
    }
}

// What a finger or the mouse has done to the drawing. Returns whether the finger belongs to it.
bool MouseMarkEffect::repaint(const Facet::MarkDrawn &drawn)
{
    if (drawn.what == Facet::MarkNew::All) {
        effects->addRepaintFull();
    } else if (drawn.what == Facet::MarkNew::Area) {
        effects->addRepaint(drawn.area);
    }
    return drawn.isTaken;
}

bool MouseMarkEffect::paintScreen(const RenderTarget &renderTarget, const RenderViewport &viewport, int mask, const Region &deviceRegion, LogicalOutput *screen)
{
    if (!effects->paintScreen(renderTarget, viewport, mask, deviceRegion, screen)) { // paint normal screen
        return false;
    }
    if (Facet::facet_marks_empty(m_marks.get())) {
        return true;
    }
    if (effects->openglContext()) {
        glLineWidth(width);
        GLVertexBuffer *vbo = GLVertexBuffer::streamingBuffer();
        vbo->reset();
        ShaderBinder binder(ShaderTrait::UniformColor | ShaderTrait::TransformColorspace);
        binder.shader()->setUniform(GLShader::Mat4Uniform::ModelViewProjectionMatrix, viewport.projectionMatrix());
        binder.shader()->setColorspaceUniforms(ColorDescription::sRGB, renderTarget.colorDescription(), RenderingIntent::Perceptual);
        binder.shader()->setUniform(GLShader::ColorUniform::Color, color);
        Facet::facet_marks_lines(m_marks.get(), viewport.scale(), vbo, [](void *vbo, const QVector2D *line, size_t len) {
            static_cast<GLVertexBuffer *>(vbo)->setVertices(std::span(line, len));
            static_cast<GLVertexBuffer *>(vbo)->render(GL_LINE_STRIP);
        });
        glLineWidth(1.0);
    }
    return true;
}

bool MouseMarkEffect::touchDown(qint32 id, const QPointF &pos, std::chrono::microseconds time)
{
    qCDebug(KWIN_MOUSEMARK) << "touchDown id=" << id << " pos=" << pos;
    const auto drawn = Facet::facet_marks_down(m_marks.get(), id, pos, width);
    if (drawn.wasThere) {
        // Will this happen?
        qCWarning(KWIN_MOUSEMARK) << "WARNING: Touch started twice! " << __FILE__ << __LINE__;
    }
    return repaint(drawn);
}

bool MouseMarkEffect::touchMotion(qint32 id, const QPointF &pos, std::chrono::microseconds time)
{
    qCDebug(KWIN_MOUSEMARK) << "touchMotion id=" << id << " pos=" << pos;
    return repaint(Facet::facet_marks_motion(m_marks.get(), id, pos, width));
}

bool MouseMarkEffect::touchUp(qint32 id, std::chrono::microseconds time)
{
    qCDebug(KWIN_MOUSEMARK) << "touchUp id=" << id;
    return repaint(Facet::facet_marks_up(m_marks.get(), id));
}

void MouseMarkEffect::touchCancel()
{
    repaint(Facet::facet_marks_cancel(m_marks.get()));
}

void MouseMarkEffect::slotMouseChanged(const QPointF &pos, const QPointF &,
                                       Qt::MouseButtons, Qt::MouseButtons,
                                       Qt::KeyboardModifiers modifiers, Qt::KeyboardModifiers)
{
    if (effects->isScreenLocked()) {
        return;
    }
    qCDebug(KWIN_MOUSEMARK) << "MouseChanged pos=" << pos;

    const auto pen = Facet::facet_marks_pen(modifiers.toInt(), m_freedraw_modifiers.toInt(), m_arrowdraw_modifiers.toInt());
    repaint(Facet::facet_marks_mouse(m_marks.get(), pen, pos, width));
}

void MouseMarkEffect::clear()
{
    Facet::facet_marks_clear(m_marks.get());
    effects->addRepaintFull();
}

void MouseMarkEffect::clearLast()
{
    if (Facet::facet_marks_clear_last(m_marks.get())) {
        effects->addRepaintFull();
    }
}

void MouseMarkEffect::screenLockingChanged(bool locked)
{
    if (!Facet::facet_marks_empty(m_marks.get())) {
        effects->addRepaintFull();
    }
}

bool MouseMarkEffect::isActive() const
{
    return !effects->isScreenLocked() && Facet::facet_marks_visible(m_marks.get());
}

int MouseMarkEffect::requestedEffectChainPosition() const
{
    return 10;
}

} // namespace

#include "moc_mousemark.cpp"
