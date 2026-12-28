// What programs say about how their surfaces look on a screen, for one side of the comparison of requests.
#pragma once

namespace KWin
{

void World::makeColors()
{
    const auto parent = display.get();
    new ColorManagerV1(parent, parent);
    new ColorRepresentationManagerV1(parent, parent);
    new AlphaModifierManagerV1(parent, parent);
    new ContentTypeManagerV1Interface(parent, parent);
    new TearingControlManagerV1Interface(parent, parent);
    new FractionalScaleManagerV1Interface(parent, parent);
}

bool World::color(Act what, const double (&n)[6])
{
    if (what != Prefer) {
        return false;
    }
    if (const auto it = surface(n[0], n[1])) {
        static const auto wide = std::make_shared<ColorDescription>(Colorimetry::BT2020, TransferFunction(TransferFunction::PerceptualQuantizer), 203, 0.01, 400, 1000);
        static const auto odd = std::make_shared<ColorDescription>(Colorimetry{xy{0.7, 0.3}, xy{0.2, 0.7}, xy{0.14, 0.05}, xy{0.31, 0.33}}, TransferFunction(TransferFunction::BT1886, 0.1, 333.3), 120.5, 0.12345, std::nullopt, std::nullopt);
        switch (int(n[2])) {
        case 0: it->setPreferredBufferScale(n[3] / 8); break;
        case 1: it->setPreferredBufferTransform(OutputTransform::Kind(int(n[3]) % 8)); break;
        default: it->setPreferredColorDescription(n[3] < 6 ? wide : n[3] < 12 ? odd : ColorDescription::sRGB); break;
        }
    }
    return true;
}

std::string World::lookAtColors()
{
    std::string text;
    for (int i = 0; i < programs; ++i) {
        for (const Object &object : objects(i)) {
            const auto it = strcmp(object.kind, "wl_surface") ? nullptr : surface(i, object.id);
            if (!it) {
                continue;
            }
            const size_t before = text.size();
            const auto numbers = [&](const char *what, std::initializer_list<double> all) {
                text += what;
                for (const double number : all) {
                    text += " " + numberOf(number);
                }
            };
            if (it->contentType() != ContentType::None || it->presentationModeHint() != PresentationModeHint::VSync || it->alphaMultiplier() != 1) {
                numbers(" shows", {double(int(it->contentType())), double(int(it->presentationModeHint())), it->alphaMultiplier()});
            }
            const auto &colors = *it->colorDescription();
            if (it->colorDescription() != ColorDescription::sRGB) {
                numbers(" colors", {double(int(it->colorDescriptionType())), double(int(it->renderingIntent())), double(int(colors.yuvCoefficients())), double(int(colors.range())), double(colors.transferFunction().type),
                    colors.transferFunction().minLuminance, colors.transferFunction().maxLuminance, colors.referenceLuminance(), colors.minLuminance(), colors.maxAverageLuminance().value_or(-1), colors.maxHdrLuminance().value_or(-1)});
                for (const Colorimetry &place : {colors.containerColorimetry(), colors.masteringColorimetry(), colors.sdrColorimetry()}) {
                    for (const XYZ &corner : {place.red(), place.green(), place.blue(), place.white()}) {
                        for (const double part : {corner.X, corner.Y, corner.Z}) {
                            text += " ~" + numberOf(part);
                        }
                    }
                }
            }
            if (text.size() > before) {
                text.insert(before, nameOf(it)), text += "\n";
            }
        }
    }
    return text;
}

}
