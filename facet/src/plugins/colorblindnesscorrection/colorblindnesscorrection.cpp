/*
    SPDX-FileCopyrightText: 2023 Fushan Wen <qydwhotmail@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "colorblindnesscorrection.h"

#include "effect/effecthandler.h"
#include "opengl/glshader.h"

#include "colorblindnesscorrectionconfig.h"

Q_LOGGING_CATEGORY(KWIN_COLORBLINDNESS_CORRECTION, "kwin_effect_colorblindnesscorrection", QtWarningMsg)

static void ensureResources()
{
    // Must initialize resources manually because the effect is a static lib.
    Q_INIT_RESOURCE(colorblindnesscorrection);
}

namespace KWin
{

ColorBlindnessCorrectionEffect::ColorBlindnessCorrectionEffect()
    : OffscreenEffect()
{
    ColorBlindnessCorrectionSettings::instance(effects->config());
    m_sight = configured();

    loadData();
}

Facet::ColorSight ColorBlindnessCorrectionEffect::configured()
{
    return Facet::facet_sight(ColorBlindnessCorrectionSettings::mode(), ColorBlindnessCorrectionSettings::intensity());
}

ColorBlindnessCorrectionEffect::~ColorBlindnessCorrectionEffect()
{
}

bool ColorBlindnessCorrectionEffect::supported()
{
    return effects->isOpenGLCompositing();
}

void ColorBlindnessCorrectionEffect::loadData()
{
    ensureResources();

    float defectMatrix[9];
    const bool hasColors = Facet::facet_sight_matrix(m_sight, defectMatrix);
    const QString fragPath = hasColors ? QStringLiteral(":/effects/colorblindnesscorrection/shaders/colorblindnesscorrection.frag")
                                       : QStringLiteral(":/effects/colorblindnesscorrection/shaders/monochrome.frag");
    m_shader = ShaderManager::instance()->generateShaderFromFile(ShaderTrait::MapTexture, QString(), fragPath);

    if (!m_shader) {
        qCCritical(KWIN_COLORBLINDNESS_CORRECTION) << "Failed to load the shader!";
        return;
    }

    ShaderBinder binder{m_shader.get()};

    if (hasColors) {
        // These uniforms aren't present in the monochrome shader, so we shouldn't set them there.
        m_shader->setUniform("intensity", m_sight.strength);
        m_shader->setUniform("defectMatrix", QMatrix3x3(defectMatrix));
    }

    for (const auto windows = effects->stackingOrder(); EffectWindow *w : windows) {
        correctColor(w);
    }
    effects->addRepaintFull();

    connect(effects, &EffectsHandler::windowDeleted, this, &ColorBlindnessCorrectionEffect::slotWindowDeleted);
    connect(effects, &EffectsHandler::windowAdded, this, &ColorBlindnessCorrectionEffect::correctColor);
}

bool ColorBlindnessCorrectionEffect::drawWindow(const RenderTarget &renderTarget,
                                                const RenderViewport &viewport,
                                                EffectWindow *w,
                                                int mask,
                                                const Region &logicalRegion,
                                                WindowPaintData &data)
{
    // The 'saturation' uniform is exported in the base function, so we have to modify its value beforehand.
    data.setSaturation(Facet::facet_sight_saturation(m_sight, data.saturation()));

    return OffscreenEffect::drawWindow(renderTarget, viewport, w, mask, logicalRegion, data);
}

void ColorBlindnessCorrectionEffect::correctColor(KWin::EffectWindow *w)
{
    if (m_windows.contains(w)) {
        return;
    }

    redirect(w);
    setShader(w, m_shader.get());
    m_windows.insert(w);
}

void ColorBlindnessCorrectionEffect::slotWindowDeleted(EffectWindow *w)
{
    if (auto it = m_windows.find(w); it != m_windows.end()) {
        m_windows.erase(it);
    }
}

bool ColorBlindnessCorrectionEffect::isActive() const
{
    return !m_windows.empty();
}

bool ColorBlindnessCorrectionEffect::provides(Feature f)
{
    return f == Contrast;
}

void ColorBlindnessCorrectionEffect::reconfigure(ReconfigureFlags flags)
{
    if (flags != Effect::ReconfigureAll) {
        return;
    }

    ColorBlindnessCorrectionSettings::self()->read();
    const auto sight = configured();
    if (Facet::facet_sight_same(m_sight, sight)) {
        return;
    }
    m_sight = sight;

    disconnect(effects, &EffectsHandler::windowDeleted, this, &ColorBlindnessCorrectionEffect::slotWindowDeleted);
    disconnect(effects, &EffectsHandler::windowAdded, this, &ColorBlindnessCorrectionEffect::correctColor);

    for (EffectWindow *w : m_windows) {
        unredirect(w);
    }
    m_windows.clear();

    loadData();
}

int ColorBlindnessCorrectionEffect::requestedEffectChainPosition() const
{
    return 98;
}

} // namespace

#include "moc_colorblindnesscorrection.cpp"
