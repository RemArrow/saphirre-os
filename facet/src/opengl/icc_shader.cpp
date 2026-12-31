/*
    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "icc_shader.h"
#include "core/colorlut3d.h"
#include "core/colortransformation.h"
#include "core/iccprofile.h"
#include "facet/color.h"
#include "facet/shader.h"
#include "opengl/gllut.h"
#include "opengl/gllut3D.h"
#include "opengl/glshader.h"
#include "opengl/glshadermanager.h"
#include "utils/common.h"

namespace KWin
{

static constexpr size_t lutSize = 1 << 12;

static std::unique_ptr<GlLookUpTable> sampleCurves(const std::function<QVector3D(const QVector3D &)> &curves)
{
    return GlLookUpTable::create([&curves](size_t x) {
        const float relativeX = x / double(lutSize - 1);
        return curves(QVector3D(relativeX, relativeX, relativeX));
    }, lutSize);
}

static std::unique_ptr<GlLookUpTable> createCurves(const ColorTransformation *first, const ColorTransformation *second = nullptr)
{
    return sampleCurves([first, second](const QVector3D &color) {
        const QVector3D ret = first->transform(color);
        return second ? second->transform(ret) : ret;
    });
}

static uint8_t kindOf(const ColorOp &op)
{
    if (std::holds_alternative<std::shared_ptr<ColorTransformation>>(op.operation)) {
        return 1;
    } else if (std::holds_alternative<ColorMatrix>(op.operation) || std::holds_alternative<ColorMultiplier>(op.operation)) {
        return 2;
    }
    return std::holds_alternative<std::shared_ptr<ColorLUT3D>>(op.operation) ? 3 : 0;
}

std::unique_ptr<IccShader> IccShader::create()
{
    if (auto shader = ShaderManager::instance()->generateShaderFromFile(ShaderTrait::MapTexture, QString(), QStringLiteral(":/opengl/icc.frag"))) {
        return std::make_unique<IccShader>(std::move(shader));
    }
    return nullptr;
}

IccShader::IccShader(std::unique_ptr<GLShader> &&shader)
    : m_shader(std::move(shader))
{
    m_locations = {
        .src = m_shader->uniformLocation("src"),
        .toXYZD50 = m_shader->uniformLocation("toXYZD50"),
        .bsize = m_shader->uniformLocation("Bsize"),
        .bsampler = m_shader->uniformLocation("Bsampler"),
        .matrix2 = m_shader->uniformLocation("matrix2"),
        .msize = m_shader->uniformLocation("Msize"),
        .msampler = m_shader->uniformLocation("Msampler"),
        .csize = m_shader->uniformLocation("Csize"),
        .csampler = m_shader->uniformLocation("Csampler"),
        .asize = m_shader->uniformLocation("Asize"),
        .asampler = m_shader->uniformLocation("Asampler"),
    };
}

IccShader::~IccShader()
{
}

bool IccShader::setProfile(const std::shared_ptr<IccProfile> &profile, const std::shared_ptr<ColorDescription> &inputColor, const Colorimetry &wireColor, const TransferFunction::Type &wireTransfer, RenderingIntent intent)
{
    if (!profile) {
        m_toXYZD50.setToIdentity();
        m_B.reset();
        m_matrix2.setToIdentity();
        m_M.reset();
        m_C.reset();
        m_A.reset();
        m_profile.reset(); // so that it's read again if it comes back
        return false;
    }
    if (m_profile != profile || *m_inputColor != *inputColor || m_intent != intent) {
        const auto vcgt = profile->vcgt();
        QMatrix4x4 toXYZD50;
        std::unique_ptr<GlLookUpTable> B;
        QMatrix4x4 matrix2;
        std::unique_ptr<GlLookUpTable> M;
        std::unique_ptr<GlLookUpTable3D> C;
        std::unique_ptr<GlLookUpTable> A;
        const ColorDescription linearizedInput(inputColor->containerColorimetry(), TransferFunction(TransferFunction::linear, 0, 1), 1, 0, 1, 1);
        const ColorDescription linearizedProfile(profile->colorimetry(), TransferFunction(TransferFunction::linear, 0, 1), 1, 0, 1, 1);

        // NOTE that the MHC2 tag forces the shaper+matrix path,
        // as the spec doesn't describe how it would work with BToA.
        if (const auto tag = profile->BToATag(intent); tag && profile->mhc2Matrix().isIdentity()) {
            if (intent == RenderingIntent::AbsoluteColorimetricNoAdaptation) {
                // There's no BToA tag for absolute colorimetric, we have to piece it together ourselves with
                // input white point -(absolute colorimetric)-> display white point
                // -(relative colorimetric)-> XYZ D50 -(BToA1, also relative colorimetric)-> display white point

                // First, transform from the input color to the display color space in absolute colorimetric mode
                const QMatrix4x4 toLinearDisplay = linearizedInput.toOther(linearizedProfile, RenderingIntent::AbsoluteColorimetricNoAdaptation);

                // Now transform that display color space to XYZ D50 in relative colorimetric mode.
                // the BToA1 tag goes from XYZ D50 to the native white point of the display,
                // so this matrix gets reverted by it
                const QMatrix4x4 toXYZ = linearizedProfile.toOther(IccProfile::s_connectionSpace, RenderingIntent::RelativeColorimetric);

                toXYZD50 = toXYZ * toLinearDisplay;
            } else {
                toXYZD50 = linearizedInput.toOther(IccProfile::s_connectionSpace, intent);
            }
            // while the above converts to XYZ D50, the encoding the ICC profile tag
            // wants is CIEXYZ -> add the (absolute colorimetric) transform to that
            toXYZD50 = IccProfile::s_connectionSpace.containerColorimetry().toXYZ() * toXYZD50;

            std::vector<uint8_t> kinds;
            std::ranges::transform(tag->ops, std::back_inserter(kinds), kindOf);
            int places[5];
            const size_t used = Facet::facet_shader_profile(kinds.data(), kinds.size(), places);
            const auto curves = [&](int part) {
                return places[part] < 0 ? nullptr : std::get<std::shared_ptr<ColorTransformation>>(tag->ops[places[part]].operation).get();
            };
            if (curves(0)) {
                B = createCurves(curves(0));
                if (!B) {
                    return false;
                }
            }
            if (places[1] >= 0) {
                const auto &operation = tag->ops[places[1]].operation;
                if (const auto matrix = std::get_if<ColorMatrix>(&operation)) {
                    matrix2 = matrix->mat;
                } else {
                    matrix2.scale(std::get<ColorMultiplier>(operation).factors);
                }
            }
            if (curves(2)) {
                M = createCurves(curves(2));
                if (!M) {
                    return false;
                }
            }
            if (places[3] >= 0) {
                const auto &op = std::get<std::shared_ptr<ColorLUT3D>>(tag->ops[places[3]].operation);
                C = GlLookUpTable3D::create([&op](size_t x, size_t y, size_t z) {
                    return op->sample(x, y, z);
                }, op->xSize(), op->ySize(), op->zSize());
                if (!C) {
                    return false;
                }
            }
            if (curves(4)) {
                A = createCurves(curves(4), vcgt.get());
                if (!A) {
                    return false;
                }
            } else if (vcgt) {
                A = createCurves(vcgt.get());
            }
            if (used != tag->ops.size()) {
                qCCritical(KWIN_OPENGL, "Couldn't represent ICC profile in the ICC shader!");
                return false;
            }
        } else if (profile->hasMHC2Tag()) {
            toXYZD50 = wireColor.fromXYZ() * profile->mhc2Matrix() * inputColor->containerColorimetry().toXYZ();

            TransferFunction wireTF(wireTransfer, 0, 1);
            A = sampleCurves([&](const QVector3D &color) {
                const QVector3D ret = wireTF.nitsToEncoded(color);
                return vcgt ? vcgt->transform(ret) : ret;
            });
            if (!A) {
                return false;
            }
        } else {
            toXYZD50 = linearizedInput.toOther(linearizedProfile, intent);

            const auto inverseEOTF = profile->inverseTransferFunction();
            A = createCurves(inverseEOTF.get(), vcgt.get());
            if (!A) {
                return false;
            }
        }
        m_toXYZD50 = toXYZD50;
        m_B = std::move(B);
        m_matrix2 = matrix2;
        m_M = std::move(M);
        m_C = std::move(C);
        m_A = std::move(A);
        m_profile = profile;
        m_inputColor = inputColor;
        m_intent = intent;
    }
    return true;
}

GLShader *IccShader::shader() const
{
    return m_shader.get();
}

void IccShader::setUniforms(const std::shared_ptr<IccProfile> &profile, const std::shared_ptr<ColorDescription> &inputColor, const Colorimetry &wireColor, const TransferFunction::Type &wireTransfer, RenderingIntent intent)
{
    // this failing can be silently ignored, it should only happen with GPU resets and gets corrected later
    setProfile(profile, inputColor, wireColor, wireTransfer, intent);

    m_shader->setUniform(m_locations.toXYZD50, m_toXYZD50);
    m_shader->setUniform(GLShader::IntUniform::SourceNamedTransferFunction, inputColor->transferFunction().type);
    m_shader->setUniform(GLShader::Vec2Uniform::SourceTransferFunctionParams, Facet::facet_curve_parameters(inputColor->transferFunction()));
    m_shader->setUniform(GLShader::FloatUniform::SourceReferenceLuminance, inputColor->referenceLuminance());
    m_shader->setUniform(GLShader::FloatUniform::DestinationReferenceLuminance, inputColor->referenceLuminance());
    if (wireTransfer == TransferFunction::Type::PerceptualQuantizer && profile && profile->hasMHC2Tag()) {
        m_shader->setUniform(GLShader::FloatUniform::MaxDestinationLuminance, 10'000);
    } else {
        m_shader->setUniform(GLShader::FloatUniform::MaxDestinationLuminance, inputColor->transferFunction().maxLuminance);
    }

    glActiveTexture(GL_TEXTURE1);
    if (m_B) {
        m_shader->setUniform(m_locations.bsize, int(m_B->size()));
        m_shader->setUniform(m_locations.bsampler, 1);
        m_B->bind();
    } else {
        m_shader->setUniform(m_locations.bsize, 0);
        m_shader->setUniform(m_locations.bsampler, 1);
        glBindTexture(GL_TEXTURE_2D, 0);
    }

    m_shader->setUniform(m_locations.matrix2, m_matrix2);

    glActiveTexture(GL_TEXTURE2);
    if (m_M) {
        m_shader->setUniform(m_locations.msize, int(m_M->size()));
        m_shader->setUniform(m_locations.msampler, 2);
        m_M->bind();
    } else {
        m_shader->setUniform(m_locations.msize, 0);
        m_shader->setUniform(m_locations.msampler, 1);
        glBindTexture(GL_TEXTURE_2D, 0);
    }

    glActiveTexture(GL_TEXTURE3);
    if (m_C) {
        m_shader->setUniform(m_locations.csize, m_C->xSize(), m_C->ySize(), m_C->zSize());
        m_shader->setUniform(m_locations.csampler, 3);
        m_C->bind();
    } else {
        m_shader->setUniform(m_locations.csize, 0, 0, 0);
        m_shader->setUniform(m_locations.csampler, 3);
        glBindTexture(GL_TEXTURE_3D, 0);
    }

    glActiveTexture(GL_TEXTURE4);
    if (m_A) {
        m_shader->setUniform(m_locations.asize, int(m_A->size()));
        m_shader->setUniform(m_locations.asampler, 4);
        m_A->bind();
    } else {
        m_shader->setUniform(m_locations.asize, 0);
        m_shader->setUniform(m_locations.asampler, 4);
        glBindTexture(GL_TEXTURE_2D, 0);
    }

    glActiveTexture(GL_TEXTURE0);
    m_shader->setUniform(m_locations.src, 0);
}

}
