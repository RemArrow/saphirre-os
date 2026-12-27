// Pretended screens for one side of the comparison of requests.
#pragma once

namespace KWin
{

static std::string wordsOf(double number) { return QByteArray::number(number, 'g', 17).toStdString(); }
static std::string wordsOf(const QString &text) { return "'" + text.toStdString() + "'"; }
static std::string wordsOf(const QPoint &point) { return std::to_string(point.x()) + "," + std::to_string(point.y()); }
static std::string wordsOf(OutputTransform transform) { return std::to_string(int(transform.kind())); }
static std::string wordsOf(BrightnessDevice *device) { return device ? "a device" : "no device"; }
template<typename T>
    requires std::is_enum_v<T>
static std::string wordsOf(T value) { return std::to_string(uint32_t(value)); }
template<typename T>
static std::string wordsOf(const std::optional<T> &value) { return value ? wordsOf(*value) : "nothing"; }
static std::string wordsOf(const std::shared_ptr<IccProfile> &profile) { return profile ? "a profile" : "no profile"; }
static std::string wordsOf(const OutputModeline &mode)
{
    const auto size = mode.size();
    std::string text = std::to_string(size.width()) + "x" + std::to_string(size.height()) + "@" + std::to_string(mode.refreshRate()) + " " + std::to_string(mode.flags().toInt());
    if (const auto cvt = mode.cvt()) {
        for (const uint32_t number : {cvt->clock, uint32_t(cvt->hsyncStart), uint32_t(cvt->hsyncEnd), uint32_t(cvt->htotal), uint32_t(cvt->hskew), uint32_t(cvt->vsyncStart), uint32_t(cvt->vsyncEnd), uint32_t(cvt->vtotal), uint32_t(cvt->vscan), cvt->flags}) {
            text += " " + std::to_string(number);
        }
    }
    return text;
}
static std::string wordsOf(const QList<OutputModeline> &modes)
{
    std::string text = "[";
    for (const auto &mode : modes) {
        text += wordsOf(mode) + ", ";
    }
    return text + "]";
}

// Every screen has one, but nobody draws here.
class RenderLoopPrivate
{
};
RenderLoop::RenderLoop(BackendOutput *) { }
RenderLoop::~RenderLoop() { }
void RenderLoop::timerEvent(QTimerEvent *) { }

class TestScreen : public BackendOutput
{
public:
    // The registry offers its screens in an order that comes from where they are: the address, divided into 13 at first. So
    // they are in the same of these on both sides.
    static constexpr size_t room = 4096, places = 13;
    static inline std::array<bool, places> taken{};
    static char *place(size_t number)
    {
        alignas(16) static char all[room * places + 16 * 13];
        return all + (16 * 13 - reinterpret_cast<uintptr_t>(all) % (16 * 13)) + number * room;
    }
    static void *operator new(size_t size)
    {
        const size_t number = std::ranges::find(taken, false) - taken.begin();
        if (size > room || number == places) {
            abort();
        }
        taken[number] = true;
        return place(number);
    }
    static void operator delete(void *screen) { taken[(static_cast<char *>(screen) - place(0)) / room] = false; }

    explicit TestScreen(int number)
    {
        Information information;
        information.name = QStringLiteral("screen %1").arg(number);
        information.manufacturer = QStringLiteral("Somebody"), information.model = QStringLiteral("Something"), information.serialNumber = QStringLiteral("0"), information.eisaId = QStringLiteral("ABC");
        information.physicalSize = QSize(600, 340);
        information.capabilities = Capabilities::fromInt(0xffffffff);
        setInformation(information);
        State state;
        state.enabled = true;
        state.uuid = QStringLiteral("uuid %1").arg(number);
        state.modes = {mode(1920, 60000), mode(1280, 60000), mode(1920, 144000)};
        state.currentMode = state.modes.first();
        setState(state);
    }
    static std::shared_ptr<OutputMode> mode(int width, int refresh) { return std::make_shared<OutputMode>(OutputModeline(QSize(width, 1080), refresh)); }

    std::expected<void, OutputError> testPresentation(const std::shared_ptr<OutputFrame> &) override { return {}; }
    std::expected<void, OutputError> present(const QList<OutputLayer *> &, const std::shared_ptr<OutputFrame> &) override { return {}; }

    // What the graphics card's side does with a configuration, as far as anybody hears of it.
    void take(const OutputChangeSet &set)
    {
        State next = m_state;
        const auto put = [](auto &place, const auto &value) {
            if (value) {
                place = *value;
            }
        };
        put(next.enabled, set.enabled), put(next.position, set.pos), put(next.scaleSetting, set.scaleSetting), put(next.transform, set.transform), put(next.manualTransform, set.manualTransform);
        put(next.overscan, set.overscan), put(next.rgbRange, set.rgbRange), put(next.vrrPolicy, set.vrrPolicy), put(next.highDynamicRange, set.highDynamicRange), put(next.referenceLuminance, set.referenceLuminance);
        put(next.wideColorGamut, set.wideColorGamut), put(next.autoRotatePolicy, set.autoRotationPolicy), put(next.iccProfilePath, set.iccProfilePath), put(next.hdrIccProfilePath, set.hdrIccProfilePath);
        put(next.maxPeakBrightnessOverride, set.maxPeakBrightnessOverride), put(next.maxAverageBrightnessOverride, set.maxAverageBrightnessOverride), put(next.minBrightnessOverride, set.minBrightnessOverride);
        put(next.sdrGamutWideness, set.sdrGamutWideness), put(next.colorProfileSource, set.colorProfileSource), put(next.hdrColorProfileSource, set.hdrColorProfileSource);
        put(next.brightnessSetting, set.brightness), put(next.colorPowerTradeoff, set.colorPowerTradeoff), put(next.dimming, set.dimming), put(next.replicationSource, set.replicationSource);
        put(next.allowDdcCi, set.allowDdcCi), put(next.maxBitsPerColor, set.maxBitsPerColor), put(next.edrPolicy, set.edrPolicy), put(next.sharpnessSetting, set.sharpness), put(next.priority, set.priority);
        put(next.automaticBrightness, set.automaticBrightness), put(next.abmLevel, set.abmLevel);
        if (set.customModes) {
            next.modes = next.modes.mid(0, 3);
            for (const auto &custom : *set.customModes) {
                next.modes.append(std::make_shared<OutputMode>(custom));
            }
        }
        if (set.currentMode) {
            next.currentMode = set.currentMode->match(next.modes);
        }
        if (!next.modes.contains(next.currentMode)) {
            next.currentMode = next.modes.first();
        }
        setState(next);
    }

    // Something changes by itself.
    void change(int what, int a, int b, int c)
    {
        State next = m_state;
        Information information = m_information;
        switch (what) {
        case 0: next.position = QPoint(a, b); break;
        case 1: next.enabled = a & 1; break;
        case 2: next.currentMode = next.modes[uint32_t(a) % next.modes.size()]; break;
        case 3: next.modes = {mode(800 + a % 7, 60000), next.modes.last()}, next.currentMode = next.modes[b & 1]; break;
        // There is no picture for a moment.
        case 4: next.modes = {mode(800 + a % 7, 60000)}, next.currentMode.reset(); break;
        case 5: next.uuid = a & 1 ? QStringLiteral("uuid %1").arg(b) : next.uuid; break;
        case 6: next.brightnessSetting = a * 1e-5, next.dimming = b * 1e-5, next.sharpnessSetting = c * 1e-5; break;
        case 7: next.scaleSetting = 1 + a * 1e-13, next.sdrGamutWideness = b / 10000.; break;
        case 8: next.automaticMaxBitsPerColorLimit = a & 1 ? std::optional<uint32_t>(b) : std::nullopt, next.maxBitsPerColor = c; break;
        case 9: next.transform = OutputTransform(OutputTransform::Kind(a & 7)), next.overscan = b, next.priority = c; break;
        case 10: information.capabilities = Capabilities::fromInt(a & 0xfffff); break;
        case 11: next.maxPeakBrightnessOverride = a & 1 ? std::optional<double>(b) : std::nullopt, next.minBrightnessOverride = a & 2 ? std::optional<double>(c / 100.) : std::nullopt; break;
        case 12: next.abmLevel = a, next.edrPolicy = EdrPolicy(b & 1), next.automaticBrightness = c & 1; break;
        case 13: next.position = QPoint(a, b), next.enabled = c & 1, next.highDynamicRange = c & 2, next.wideColorGamut = c & 4, next.allowDdcCi = c & 8, next.replicationSource = QString::number(c & 3); break;
        }
        setInformation(information);
        setState(next);
    }
};

struct TestScreens : OutputBackend
{
    bool initialize() override { return true; }
    QList<CompositingType> supportedCompositors() const override { return {}; }
    QList<BackendOutput *> outputs() const override
    {
        QList<BackendOutput *> all;
        for (const auto &screen : screens) {
            all.append(screen.get());
        }
        return all;
    }
    ~TestScreens() override = default;
    std::vector<std::unique_ptr<TestScreen>> screens;
    int numbers = 0;
    int answer = 0; // to the next configuration
};

static std::string wordsOf(const OutputChangeSet &set)
{
    std::string text;
#define SAY(what) \
    if (set.what) { \
        text += "  " #what " " + wordsOf(*set.what) + "\n"; \
    }
    SAY(currentMode) SAY(desiredMode) SAY(customModes) SAY(enabled) SAY(pos) SAY(scale) SAY(scaleSetting) SAY(transform) SAY(manualTransform) SAY(overscan) SAY(rgbRange) SAY(vrrPolicy)
    SAY(highDynamicRange) SAY(referenceLuminance) SAY(wideColorGamut) SAY(autoRotationPolicy) SAY(iccProfilePath) SAY(iccProfile) SAY(hdrIccProfilePath) SAY(hdrIccProfile)
    SAY(maxPeakBrightnessOverride) SAY(maxAverageBrightnessOverride) SAY(minBrightnessOverride) SAY(sdrGamutWideness) SAY(colorProfileSource) SAY(hdrColorProfileSource) SAY(brightness)
    SAY(currentHardwareBrightness) SAY(allowSdrSoftwareBrightness) SAY(colorPowerTradeoff) SAY(dimming) SAY(brightnessDevice) SAY(uuid) SAY(replicationSource) SAY(detectedDdcCi) SAY(allowDdcCi)
    SAY(maxBitsPerColor) SAY(edrPolicy) SAY(sharpness) SAY(dpmsMode) SAY(priority) SAY(deviceOffset) SAY(automaticBrightness) SAY(brightnessReason) SAY(abmLevel)
#undef SAY
    return text;
}

static TestScreens *screens() { return static_cast<TestScreens *>(kwinApp()->outputBackend()); }

std::expected<void, OutputError> Workspace::applyOutputConfiguration(OutputConfiguration &config)
{
    current->told += "somebody configures the screens" + std::string(config.source == OutputConfiguration::Source::User ? " by hand\n" : "\n");
    for (const auto &screen : screens()->screens) {
        if (const auto set = config.constChangeSet(screen.get())) {
            current->told += screen->name().toStdString() + "\n" + wordsOf(*set);
        }
    }
    switch (std::exchange(screens()->answer, 0)) {
    case 1: return std::unexpected(OutputError{OutputErrorCode::NotActive, QString()});
    case 2: return std::unexpected(OutputError{OutputErrorCode::NotEnoughCrtcs, QString()});
    case 3: return std::unexpected(OutputError{OutputErrorCode::Other, QStringLiteral("too many colors")});
    }
    for (const auto &screen : screens()->screens) {
        if (const auto set = config.constChangeSet(screen.get())) {
            screen->take(*set);
        }
    }
    return {};
}
Workspace *workspace()
{
    static Workspace it;
    return &it;
}

std::expected<std::unique_ptr<IccProfile>, QString> IccProfile::load(const QString &path)
{
    if (path.contains(QLatin1String("bad"))) {
        return std::unexpected(QStringLiteral("no profile in ") + path);
    }
    return nullptr;
}

}
#include "moc_renderloop.cpp"
