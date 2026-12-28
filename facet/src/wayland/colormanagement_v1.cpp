/*
    SPDX-FileCopyrightText: 2024 Xaver Hugl <xaver.hugl@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#include "colormanagement_v1.h"
#include "clientconnection.h"
#include "display.h"
#include "facet/color.h"
#include "surface.h"
#include "surface_p.h"
#include "utils/resource.h"
#include "wayland/output.h"

namespace KWin
{

ColorManagerV1::ColorManagerV1(Display *display, QObject *parent)
    : QObject(parent)
    , QtWaylandServer::wp_color_manager_v1(*display, 3)
{
}

// The colors that have a name, in the order in which programs hear of them
static const struct NamedPrimaries
{
    uint32_t number;
    const Colorimetry &colors;
} s_primaries[] = {
    {WP_COLOR_MANAGER_V1_PRIMARIES_SRGB, Colorimetry::BT709},
    {WP_COLOR_MANAGER_V1_PRIMARIES_PAL_M, Colorimetry::PAL_M},
    {WP_COLOR_MANAGER_V1_PRIMARIES_PAL, Colorimetry::PAL},
    {WP_COLOR_MANAGER_V1_PRIMARIES_NTSC, Colorimetry::NTSC},
    {WP_COLOR_MANAGER_V1_PRIMARIES_GENERIC_FILM, Colorimetry::GenericFilm},
    {WP_COLOR_MANAGER_V1_PRIMARIES_BT2020, Colorimetry::BT2020},
    {WP_COLOR_MANAGER_V1_PRIMARIES_CIE1931_XYZ, Colorimetry::CIEXYZ},
    {WP_COLOR_MANAGER_V1_PRIMARIES_DCI_P3, Colorimetry::DCIP3},
    {WP_COLOR_MANAGER_V1_PRIMARIES_DISPLAY_P3, Colorimetry::DisplayP3},
    {WP_COLOR_MANAGER_V1_PRIMARIES_ADOBE_RGB, Colorimetry::AdobeRGB},
};

// The same for how light becomes numbers. TRANSFER_FUNCTION_SRGB is left out on purpose: it's confusing, and deprecated in
// version 2 of the protocol. TODO add more
static constexpr struct NamedTransferFunction
{
    uint32_t number;
    TransferFunction::Type type;
    int since = 1;
} s_transferFunctions[] = {
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_GAMMA22, TransferFunction::gamma22},
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_ST2084_PQ, TransferFunction::PerceptualQuantizer},
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_EXT_LINEAR, TransferFunction::linear},
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_BT1886, TransferFunction::BT1886},
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_HLG, TransferFunction::HLG},
    {WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_COMPOUND_POWER_2_4, TransferFunction::sRGB, WP_COLOR_MANAGER_V1_TRANSFER_FUNCTION_COMPOUND_POWER_2_4_SINCE_VERSION},
};

void ColorManagerV1::wp_color_manager_v1_bind_resource(Resource *resource)
{
    send_supported_feature(resource->handle, feature::feature_parametric);
    send_supported_feature(resource->handle, feature::feature_extended_target_volume);
    send_supported_feature(resource->handle, feature::feature_set_mastering_display_primaries);
    send_supported_feature(resource->handle, feature::feature_set_primaries);
    send_supported_feature(resource->handle, feature::feature_set_luminances);
    send_supported_feature(resource->handle, feature::feature_windows_scrgb);
    if (resource->version() >= 3) {
        send_supported_feature(resource->handle, feature::feature_windows_bt2100);
    }

    for (const auto &[number, colors] : s_primaries) {
        send_supported_primaries_named(resource->handle, number);
    }
    for (const auto &[number, type, since] : s_transferFunctions) {
        if (resource->version() >= since) {
            send_supported_tf_named(resource->handle, number);
        }
    }

    send_supported_intent(resource->handle, render_intent::render_intent_perceptual);
    send_supported_intent(resource->handle, render_intent::render_intent_relative);
    send_supported_intent(resource->handle, render_intent::render_intent_absolute);
    send_supported_intent(resource->handle, render_intent::render_intent_relative_bpc);
    if (resource->version() >= WP_COLOR_MANAGER_V1_RENDER_INTENT_ABSOLUTE_NO_ADAPTATION_SINCE_VERSION) {
        send_supported_intent(resource->handle, render_intent::render_intent_absolute_no_adaptation);
    }

    send_done(resource->handle);
}

void ColorManagerV1::wp_color_manager_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void ColorManagerV1::wp_color_manager_v1_get_output(Resource *resource, uint32_t id, struct ::wl_resource *output)
{
    new ColorManagementOutputV1(resource->client(), id, resource->version(), OutputInterface::get(output));
}

void ColorManagerV1::wp_color_manager_v1_get_surface(Resource *resource, uint32_t id, struct ::wl_resource *surface)
{
    const auto surf = SurfaceInterface::get(surface);
    const auto priv = SurfaceInterfacePrivate::get(surf);
    if (priv->colorSurface) {
        wl_resource_post_error(resource->handle, error_surface_exists, "there's already a color management surface for this wl_surface");
        return;
    }
    priv->colorSurface = new ColorSurfaceV1(resource->client(), id, resource->version(), surf);
}

void ColorManagerV1::wp_color_manager_v1_get_surface_feedback(Resource *resource, uint32_t id, struct ::wl_resource *surface)
{
    const auto surf = SurfaceInterface::get(surface);
    const auto priv = SurfaceInterfacePrivate::get(surf);
    priv->colorFeedbackSurfaces.push_back(new ColorFeedbackSurfaceV1(resource->client(), id, resource->version(), surf));
}

void ColorManagerV1::wp_color_manager_v1_create_icc_creator(Resource *resource, uint32_t obj)
{
    wl_resource_post_error(resource->handle, error::error_unsupported_feature, "ICC profiles are not supported");
}

void ColorManagerV1::wp_color_manager_v1_create_parametric_creator(Resource *resource, uint32_t obj)
{
    new ColorParametricCreatorV1(resource->client(), obj, resource->version());
}

void ColorManagerV1::wp_color_manager_v1_create_windows_scrgb(Resource *resource, uint32_t image_description)
{
    const auto scrgb = std::make_shared<ColorDescription>(ColorDescription{
        Colorimetry::BT709,
        TransferFunction(TransferFunction::linear, 0, 80),
        203,
        0,
        std::nullopt,
        std::nullopt,
        Colorimetry::BT2020,
        Colorimetry::BT709,
    });
    ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), scrgb, ColorDescriptionType::Windows);
}

void ColorManagerV1::wp_color_manager_v1_create_windows_bt2100(Resource *resource, uint32_t image_description)
{
    const auto bt2100 = std::make_shared<ColorDescription>(ColorDescription{
        Colorimetry::BT2020,
        TransferFunction(TransferFunction::PerceptualQuantizer, 0.005, 10'000),
        203,
        0,
        std::nullopt,
        std::nullopt,
        Colorimetry::BT2020,
        Colorimetry::BT709,
    });
    ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), bt2100, ColorDescriptionType::Windows);
}

ColorFeedbackSurfaceV1::ColorFeedbackSurfaceV1(wl_client *client, uint32_t id, uint32_t version, SurfaceInterface *surface)
    : QtWaylandServer::wp_color_management_surface_feedback_v1(client, id, version)
    , m_surface(surface)
    , m_preferred(SurfaceInterfacePrivate::get(surface)->preferredColorDescription.value_or(ColorDescription::sRGB))
{
}

ColorFeedbackSurfaceV1::~ColorFeedbackSurfaceV1()
{
    if (m_surface) {
        SurfaceInterfacePrivate::get(m_surface)->colorFeedbackSurfaces.removeOne(this);
    }
}

static uint32_t highPart(uint64_t number)
{
    return number >> 32;
}

static uint32_t lowPart(uint64_t number)
{
    return number & 0xFFFFFFFF;
}

void ColorFeedbackSurfaceV1::setPreferredColorDescription(const std::shared_ptr<ColorDescription> &descr)
{
    if (m_preferred != descr) {
        m_preferred = descr;
        ImageDescriptionV1::s_idCounter++;
        if (resource()->version() >= WP_COLOR_MANAGEMENT_SURFACE_FEEDBACK_V1_PREFERRED_CHANGED2_SINCE_VERSION) {
            send_preferred_changed2(resource()->handle, highPart(ImageDescriptionV1::s_idCounter), lowPart(ImageDescriptionV1::s_idCounter));
        } else {
            send_preferred_changed(resource()->handle, lowPart(ImageDescriptionV1::s_idCounter));
        }
    }
}

void ColorFeedbackSurfaceV1::wp_color_management_surface_feedback_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void ColorFeedbackSurfaceV1::wp_color_management_surface_feedback_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void ColorFeedbackSurfaceV1::wp_color_management_surface_feedback_v1_get_preferred(Resource *resource, uint32_t image_description)
{
    ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), m_preferred, ColorDescriptionType::Normal);
}

void ColorFeedbackSurfaceV1::wp_color_management_surface_feedback_v1_get_preferred_parametric(Resource *resource, uint32_t image_description)
{
    ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), m_preferred, ColorDescriptionType::Normal);
}

ColorSurfaceV1::ColorSurfaceV1(wl_client *client, uint32_t id, uint32_t version, SurfaceInterface *surface)
    : QtWaylandServer::wp_color_management_surface_v1(client, id, version)
    , m_surface(surface)
{
}

ColorSurfaceV1::~ColorSurfaceV1()
{
    if (m_surface) {
        const auto priv = SurfaceInterfacePrivate::get(m_surface);
        priv->pending->colorDescription = ColorDescription::sRGB;
        priv->pending->colorDescriptionType = ColorDescriptionType::Normal;
        priv->pending->committed |= SurfaceState::Field::ColorDescription;
        priv->colorSurface = nullptr;
    }
}

void ColorSurfaceV1::wp_color_management_surface_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void ColorSurfaceV1::wp_color_management_surface_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

static std::optional<RenderingIntent> waylandToKwinIntent(uint32_t intent)
{
    switch (intent) {
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_perceptual:
        return RenderingIntent::Perceptual;
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_relative:
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_absolute:
        return RenderingIntent::RelativeColorimetric;
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_absolute_no_adaptation:
        return RenderingIntent::AbsoluteColorimetricNoAdaptation;
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_relative_bpc:
        return RenderingIntent::RelativeColorimetricWithBPC;
    case QtWaylandServer::wp_color_manager_v1::render_intent::render_intent_saturation:
        return std::nullopt;
    }
    return std::nullopt;
}

void ColorSurfaceV1::wp_color_management_surface_v1_set_image_description(Resource *resource, struct ::wl_resource *image_description, uint32_t render_intent)
{
    if (!m_surface) {
        wl_resource_post_error(resource->handle, WP_COLOR_MANAGEMENT_SURFACE_V1_ERROR_INERT, "the associated surface was already destroyed");
        return;
    }
    const std::optional<RenderingIntent> intent = waylandToKwinIntent(render_intent);
    if (!intent) {
        wl_resource_post_error(resource->handle, WP_COLOR_MANAGER_V1_ERROR_UNSUPPORTED_FEATURE, "rendering intent is not supported");
        return;
    }
    const auto description = ImageDescriptionV1::get(image_description);
    if (!description->description().has_value()) {
        wl_resource_post_error(resource->handle, error_image_description, "failed image description can't be used");
        return;
    }
    const auto priv = SurfaceInterfacePrivate::get(m_surface);
    priv->pending->colorDescription = *description->description();
    priv->pending->renderingIntent = *intent;
    priv->pending->colorDescriptionType = description->type();
    priv->pending->committed |= SurfaceState::Field::ColorDescription;
}

void ColorSurfaceV1::wp_color_management_surface_v1_unset_image_description(Resource *resource)
{
    if (!m_surface) {
        wl_resource_post_error(resource->handle, WP_COLOR_MANAGEMENT_SURFACE_V1_ERROR_INERT, "the associated surface was already destroyed");
        return;
    }
    const auto priv = SurfaceInterfacePrivate::get(m_surface);
    priv->pending->colorDescription = ColorDescription::sRGB;
    priv->pending->colorDescriptionType = ColorDescriptionType::Normal;
    priv->pending->committed |= SurfaceState::Field::ColorDescription;
}

void ColorParametricCreatorV1::FreeRecipe::operator()(Facet::Recipe *recipe) const
{
    Facet::facet_recipe_free(recipe);
}

ColorParametricCreatorV1::ColorParametricCreatorV1(wl_client *client, uint32_t id, uint32_t version)
    : QtWaylandServer::wp_image_description_creator_params_v1(client, id, version)
    , m_recipe(Facet::facet_recipe_new())
{
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_create(Resource *resource, uint32_t image_description)
{
    Facet::RecipeColors it;
    switch (Facet::facet_recipe_finish(m_recipe.get(), it)) {
    case Facet::RecipeOutcome::Incomplete:
        wl_resource_post_error(resource->handle, error::error_incomplete_set, "colorimetry or transfer function missing");
        return;
    case Facet::RecipeOutcome::Useless:
        ImageDescriptionV1::createFailed(resource->client(), image_description, resource->version(), WP_IMAGE_DESCRIPTION_V1_CAUSE_UNSUPPORTED, QStringLiteral("The provided image description failed to verify as usable"));
        break;
    case Facet::RecipeOutcome::Ready: {
        const QString program = ClientConnection::get(resource->client())->executablePath();
        // TODO remove gamescope from that list, once we have a Windows_PQ image description it can use
        const bool windows = program.endsWith("wine-preloader") || program.endsWith("wine64-preloader") || program.endsWith("gamescope");
        const auto colors = [](const Facet::Primaries &from) {
            return Colorimetry(from.red, from.green, from.blue, from.white);
        };
        const auto description = std::make_shared<ColorDescription>(colors(it.colors), it.curve, it.reference, it.min, it.hasAverage ? std::optional(it.average) : std::nullopt, it.max, colors(it.screen), Colorimetry::BT709);
        ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), description, windows ? ColorDescriptionType::Windows : ColorDescriptionType::Normal);
        break;
    }
    }
    wl_resource_destroy(resource->handle);
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_tf_named(Resource *resource, uint32_t tf)
{
    const auto it = std::ranges::find(s_transferFunctions, tf, &NamedTransferFunction::number);
    // Whether there is one already comes first, also for those that don't exist.
    if (!Facet::facet_recipe_curve(m_recipe.get(), it != std::end(s_transferFunctions) ? it->type : TransferFunction::gamma22)) {
        wl_resource_post_error(resource->handle, error::error_already_set, "transfer function is already set");
    } else if (it == std::end(s_transferFunctions)) {
        wl_resource_post_error(resource->handle, error::error_invalid_tf, "unsupported named transfer function");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_tf_power(Resource *resource, uint32_t eexp)
{
    wl_resource_post_error(resource->handle, error::error_invalid_tf, "power transfer functions are not supported");
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_primaries_named(Resource *resource, uint32_t primaries)
{
    const auto it = std::ranges::find(s_primaries, primaries, &NamedPrimaries::number);
    const Colorimetry &colors = it != std::end(s_primaries) ? it->colors : Colorimetry::BT709;
    if (!Facet::facet_recipe_colors(m_recipe.get(), {colors.red(), colors.green(), colors.blue(), colors.white()})) {
        wl_resource_post_error(resource->handle, error::error_already_set, "primaries are already set");
    } else if (it == std::end(s_primaries)) {
        wl_resource_post_error(resource->handle, error::error_invalid_primaries_named, "unsupported named primaries");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_primaries(Resource *resource, int32_t r_x, int32_t r_y, int32_t g_x, int32_t g_y, int32_t b_x, int32_t b_y, int32_t w_x, int32_t w_y)
{
    if (!Facet::facet_recipe_corners(m_recipe.get(), {r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y})) {
        wl_resource_post_error(resource->handle, error::error_already_set, "primaries are already set");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_luminances(Resource *resource, uint32_t min_lum, uint32_t max_lum, uint32_t reference_lum)
{
    const auto light = Facet::facet_recipe_light(m_recipe.get(), min_lum, max_lum, reference_lum);
    if (light == Facet::RecipeLight::None) {
        wl_resource_post_error(resource->handle, error::error_invalid_luminance, "max. luminance is lower than the min. luminance");
    } else if (light == Facet::RecipeLight::NoWhite) {
        wl_resource_post_error(resource->handle, error::error_invalid_luminance, "reference luminance is lower than the min. luminance");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_mastering_display_primaries(Resource *resource, int32_t r_x, int32_t r_y, int32_t g_x, int32_t g_y, int32_t b_x, int32_t b_y, int32_t w_x, int32_t w_y)
{
    if (!Facet::facet_recipe_screen_corners(m_recipe.get(), {r_x, r_y, g_x, g_y, b_x, b_y, w_x, w_y})) {
        wl_resource_post_error(resource->handle, error::error_already_set, "mastering display primaries are already set");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_mastering_luminance(Resource *resource, uint32_t min_lum, uint32_t max_lum)
{
    const auto light = Facet::facet_recipe_screen_light(m_recipe.get(), min_lum, max_lum);
    if (light == Facet::RecipeLight::AlreadySet) {
        wl_resource_post_error(resource->handle, error::error_already_set, "mastering luminance is already set");
    } else if (light == Facet::RecipeLight::None) {
        wl_resource_post_error(resource->handle, error::error_invalid_luminance, "min_lum can't be higher or equal to max_lum");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_max_cll(Resource *resource, uint32_t max_cll)
{
    if (!Facet::facet_recipe_brightest(m_recipe.get(), max_cll)) {
        wl_resource_post_error(resource->handle, error::error_already_set, "max_cll is already set");
    }
}

void ColorParametricCreatorV1::wp_image_description_creator_params_v1_set_max_fall(Resource *resource, uint32_t max_fall)
{
    if (!Facet::facet_recipe_average(m_recipe.get(), max_fall)) {
        wl_resource_post_error(resource->handle, error::error_already_set, "max_fall is already set");
    }
}

constexpr double s_primaryUnit = 1.0 / 1'000'000.0;
constexpr double s_minLuminanceUnit = 1.0 / 10'000.0;

uint64_t ImageDescriptionV1::s_idCounter = 1;

ImageDescriptionV1 *ImageDescriptionV1::createReady(wl_client *client, uint32_t id, uint32_t version, const std::shared_ptr<ColorDescription> &colorDescription, ColorDescriptionType type)
{
    auto description = new ImageDescriptionV1(client, id, version, colorDescription, type);
    s_idCounter++;
    if (version >= WP_IMAGE_DESCRIPTION_V1_READY2_SINCE_VERSION) {
        description->send_ready2(highPart(s_idCounter), lowPart(s_idCounter));
    } else {
        description->send_ready(lowPart(s_idCounter));
    }
    return description;
}

ImageDescriptionV1 *ImageDescriptionV1::createFailed(wl_client *client, uint32_t id, uint32_t version, wp_image_description_v1_cause error, const QString &message)
{
    auto description = new ImageDescriptionV1(client, id, version, std::nullopt, ColorDescriptionType::Normal);
    description->send_failed(error, message);
    return description;
}

ImageDescriptionV1::ImageDescriptionV1(wl_client *client, uint32_t id, uint32_t version, const std::optional<std::shared_ptr<ColorDescription>> &color, ColorDescriptionType type)
    : QtWaylandServer::wp_image_description_v1(client, id, version)
    , m_description(color)
    , m_type(type)
{
}

void ImageDescriptionV1::wp_image_description_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void ImageDescriptionV1::wp_image_description_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

static bool compareXY(double left, double right)
{
    return std::round(left / s_primaryUnit) == std::round(right / s_primaryUnit);
}

static bool compareXY(xy left, xy right)
{
    return compareXY(left.x, right.x) && compareXY(left.y, right.y);
}

static bool comparePrimaries(const Colorimetry &left, const Colorimetry &right)
{
    // this can't just use Colorimetry::operator==
    // as that has a different resolution from the Wayland protocol
    return compareXY(left.red().toxy(), right.red().toxy())
        && compareXY(left.green().toxy(), right.green().toxy())
        && compareXY(left.blue().toxy(), right.blue().toxy())
        && compareXY(left.white().toxy(), right.white().toxy());
}

void ImageDescriptionV1::wp_image_description_v1_get_information(Resource *qtResource, uint32_t information)
{
    if (!m_description.has_value()) {
        wl_resource_post_error(qtResource->handle, error_no_information, "Can't request information from a failed image description");
        return;
    }
    const auto &color = *m_description;
    auto resource = wl_resource_create(qtResource->client(), &wp_image_description_info_v1_interface, qtResource->version(), information);
    const auto round = [](float f) {
        return std::clamp(std::round(f / s_primaryUnit), 0.0, 1.0 / s_primaryUnit);
    };
    const auto send = [&](auto event, const Colorimetry &colors) {
        const xyY red = colors.red().toxyY(), green = colors.green().toxyY(), blue = colors.blue().toxyY(), white = colors.white().toxyY();
        event(resource, round(red.x), round(red.y), round(green.x), round(green.y), round(blue.x), round(blue.y), round(white.x), round(white.y));
    };
    send(wp_image_description_info_v1_send_primaries, color->containerColorimetry());
    const auto named = std::ranges::find_if(s_primaries, [&](const auto &it) {
        return comparePrimaries(color->containerColorimetry(), it.colors);
    });
    if (named != std::end(s_primaries)) {
        wp_image_description_info_v1_send_primaries_named(resource, named->number);
    }
    send(wp_image_description_info_v1_send_target_primaries, color->masteringColorimetry());
    if (auto maxfall = color->maxAverageLuminance()) {
        wp_image_description_info_v1_send_target_max_fall(resource, std::round(*maxfall));
    }
    if (auto maxcll = color->maxHdrLuminance()) {
        wp_image_description_info_v1_send_target_max_cll(resource, std::round(*maxcll));
    }
    wp_image_description_info_v1_send_luminances(resource, std::round(color->transferFunction().minLuminance / s_minLuminanceUnit), std::round(color->transferFunction().maxLuminance), std::round(color->referenceLuminance()));
    wp_image_description_info_v1_send_target_luminance(resource, std::round(color->minLuminance() / s_minLuminanceUnit), std::round(color->maxHdrLuminance().value_or(800)));
    for (const auto &[number, type, since] : s_transferFunctions) {
        if (type == color->transferFunction().type) {
            wp_image_description_info_v1_send_tf_named(resource, number);
        }
    }
    wp_image_description_info_v1_send_done(resource);
    wl_resource_destroy(resource);
}

const std::optional<std::shared_ptr<ColorDescription>> &ImageDescriptionV1::description() const
{
    return m_description;
}

ColorDescriptionType ImageDescriptionV1::type() const
{
    return m_type;
}

ImageDescriptionV1 *ImageDescriptionV1::get(wl_resource *resource)
{
    const auto container = Resource::fromResource(resource);
    return container ? static_cast<ImageDescriptionV1 *>(container->object()) : nullptr;
}

ColorManagementOutputV1::ColorManagementOutputV1(wl_client *client, uint32_t id, uint32_t version, OutputInterface *output)
    : QtWaylandServer::wp_color_management_output_v1(client, id, version)
    , m_output(output)
{
    if (!m_output || m_output->isRemoved()) {
        return;
    }

    connect(output->handle(), &LogicalOutput::blendingColorChanged, this, &ColorManagementOutputV1::colorDescriptionChanged);
}

void ColorManagementOutputV1::wp_color_management_output_v1_destroy_resource(Resource *resource)
{
    delete this;
}

void ColorManagementOutputV1::wp_color_management_output_v1_destroy(Resource *resource)
{
    wl_resource_destroy(resource->handle);
}

void ColorManagementOutputV1::wp_color_management_output_v1_get_image_description(Resource *resource, uint32_t image_description)
{
    if (!m_output || m_output->isRemoved()) {
        ImageDescriptionV1::createFailed(resource->client(), image_description, resource->version(), WP_IMAGE_DESCRIPTION_V1_CAUSE_NO_OUTPUT, QStringLiteral("wl_output has been removed"));
    } else {
        ImageDescriptionV1::createReady(resource->client(), image_description, resource->version(), m_output->handle()->blendingColor(), ColorDescriptionType::Normal);
    }
}

void ColorManagementOutputV1::colorDescriptionChanged()
{
    if (!m_output || m_output->isRemoved()) {
        return;
    }

    send_image_description_changed();
}

}

#include "moc_colormanagement_v1.cpp"
