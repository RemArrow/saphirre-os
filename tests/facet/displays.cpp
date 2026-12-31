// Lets KWin's original store of display settings and ours live through the same: displays come and go, the lid closes,
// people change settings, and somebody ruins the file. Both must want the same from each display, and write the same file.
// Everything around the store is made up here. See tests/facet/compare.sh.
//
// Mistakes of the original that ours doesn't have:
// - With a closed lid, the others should move to where the laptop's own display was. But that one counts as being in the way
//   although it's off, so nobody moves. These places are left out here, and the unit tests have them.
// - Known displays should get their places before those that are new. But all of them are made known just before that, so a
//   new one can end up on top of another. Here the original is repaired.
// - It reads past the end of a list if all modes are interlaced and none is preferred. Left out.
// - It divides by zero if a file has timings without a length. Ours takes the refresh rate as 0. Left out.
// - It takes timings from a file that no display can have, with a rate of 0 for example. Here the original is repaired.
// - Timings in a file that are too large or below 0 become others that look fine. Here the original is repaired.
// - It empties the old file and then writes the new one, without looking whether that works. On a full disk all settings are lost.
//   In ours the old file stays then, and checkOurs() has this.
// - It saves settings that the driver has only accepted in a test. Ours can wait until they have worked, see checkOurs().
// - It also divides by zero for an old file with only one step of brightness, and takes a brightness from a file that no display
//   can have. Here the original is repaired.
#include <QtCore>
#include <algorithm>
#include <csignal>
#include <deque>
#include <drm_mode.h>
#include <expected>
#include <libxcvt/libxcvt.h>
#include <ranges>
#include <span>
#include <sys/resource.h>

#include "compare.h"
#include "core/output.h"
#include "core/rect.h"
#include "core/regionbridge.h"
#include "effect/globals.h"
#include "facet/displays.h"
#include "facet/displaystore.h"
#include "facet/transform.h"
#include "timings.h"

static int warnings[2];
static void count(QtMsgType type, const QMessageLogContext &context, const QString &text)
{
    if (type != QtWarningMsg) {
        return;
    }
    if (QByteArrayView(context.category) == "original" || QByteArrayView(context.category) == "ours") {
        ++warnings[QByteArrayView(context.category) == "ours"];
    } else {
        fprintf(stderr, "%s\n", qPrintable(text));
    }
}

// Both sides give the same names, and each has a folder.
template<int side>
struct FakeUuid
{
    enum class StringFormat {
        WithoutBraces,
    };
    static inline uint64_t number = 0;
    static FakeUuid createUuid() { return {}; }
    QString toString(StringFormat) const { return QStringLiteral("00000000-0000-0000-0000-%1").arg(++number, 12, 16, QLatin1Char('0')); }
};
template<int side>
struct FakePaths
{
    enum Location {
        ConfigLocation,
    };
    static QString writableLocation(Location) { return QStringLiteral("/tmp/displays/%1").arg(side); }
    static QString locate(Location, const QString &name)
    {
        const QString path = writableLocation(ConfigLocation) + "/" + name;
        return QFile::exists(path) ? path : QString();
    }
};

namespace KWin
{
class BrightnessDevice;
struct IccProfile;
#include "displays-curve.inc"

struct FakeEdid
{
    QByteArray name;
    QString sum;
    std::optional<QSize> native;
    QByteArray identifier() const { return name; }
    QString hash() const { return sum; }
    std::optional<QSize> likelyNativeResolution() const { return native; }
};

class BackendOutput
{
public:
#include "displays-enums.inc"
#define SETTING(type, name) \
    type name() const { return m_##name; } \
    type m_##name = {};
    SETTING(FakeEdid, edid)
    SETTING(QString, name)
    SETTING(QByteArray, mstPath)
    SETTING(bool, isInternal)
    SETTING(bool, isNonDesktop)
    SETTING(bool, isPlaceholder)
    SETTING(bool, isDdcCiKnownBroken)
    SETTING(Capabilities, capabilities)
    SETTING(QSize, physicalSize)
    SETTING(OutputTransform, panelOrientation)
    SETTING(BrightnessDevice *, brightnessDevice)
    SETTING(std::optional<double>, advertisedMaxAverageBrightness)
    SETTING(QList<std::shared_ptr<OutputMode>>, modes)
    SETTING(std::shared_ptr<OutputMode>, currentMode)
    SETTING(DpmsMode, dpmsMode)
    SETTING(OutputModeline, desiredMode)
    SETTING(QList<OutputModeline>, customModes)
    SETTING(bool, isEnabled)
    SETTING(QPoint, position)
    SETTING(double, scale)
    SETTING(double, scaleSetting)
    SETTING(OutputTransform, transform)
    SETTING(OutputTransform, manualTransform)
    SETTING(uint32_t, overscan)
    SETTING(RgbRange, rgbRange)
    SETTING(VrrPolicy, vrrPolicy)
    SETTING(bool, highDynamicRange)
    SETTING(uint32_t, referenceLuminance)
    SETTING(bool, wideColorGamut)
    SETTING(AutoRotationPolicy, autoRotationPolicy)
    SETTING(QString, iccProfilePath)
    SETTING(QString, hdrIccProfilePath)
    SETTING(ColorProfileSource, colorProfileSource)
    SETTING(ColorProfileSource, hdrColorProfileSource)
    SETTING(std::optional<double>, maxPeakBrightnessOverride)
    SETTING(std::optional<double>, maxAverageBrightnessOverride)
    SETTING(std::optional<double>, minBrightnessOverride)
    SETTING(double, sdrGamutWideness)
    SETTING(double, brightnessSetting)
    SETTING(bool, allowSdrSoftwareBrightness)
    SETTING(ColorPowerTradeoff, colorPowerTradeoff)
    SETTING(QString, uuid)
    SETTING(QString, replicationSource)
    SETTING(bool, detectedDdcCi)
    SETTING(bool, allowDdcCi)
    SETTING(uint32_t, maxBitsPerColor)
    SETTING(EdrPolicy, edrPolicy)
    SETTING(double, sharpnessSetting)
    SETTING(uint32_t, priority)
    SETTING(bool, automaticBrightness)
    SETTING(AutoBrightnessCurve, autoBrightnessCurve)
    SETTING(uint32_t, abmLevel)
    QSize modeSize() const { return m_currentMode->size(); }
};

#include "displays-changes.inc"

std::shared_ptr<OutputChangeSet> OutputConfiguration::changeSet(BackendOutput *output)
{
    auto &changes = m_properties[output];
    return changes ? changes : changes = std::make_shared<OutputChangeSet>();
}
std::shared_ptr<OutputChangeSet> OutputConfiguration::constChangeSet(BackendOutput *output) const { return m_properties.value(output); }

// Some of them don't exist.
struct IccProfile
{
    static std::expected<std::shared_ptr<IccProfile>, QString> load(const QString &path)
    {
        static QHash<QString, std::shared_ptr<IccProfile>> all;
        if (path.isEmpty() || path.contains("gone")) {
            return std::unexpected(QString());
        }
        auto &profile = all[path];
        return profile ? profile : profile = std::make_shared<IccProfile>();
    }
};

struct InputDevice
{
    bool lid;
    bool isLidSwitch() const { return lid; }
};
struct Input
{
    QList<InputDevice *> list;
    QList<InputDevice *> devices() const { return list; }
};
static Input theInput;
static Input *input() { return &theInput; }

static std::optional<OutputConfiguration> theKScreen;
namespace KScreenIntegration
{
static std::optional<OutputConfiguration> readOutputConfig(const QList<BackendOutput *> &, bool) { return theKScreen; }
}
}

namespace Original
{
using namespace KWin;
using QUuid = FakeUuid<0>;
using QStandardPaths = FakePaths<0>;
Q_STATIC_LOGGING_CATEGORY(KWIN_OUTPUT_CONFIG, "original")
Q_STATIC_LOGGING_CATEGORY(KWIN_CORE, "original")
// These two classes are ours everywhere else.
namespace Before
{
#include "displays-old-curve.inc"
struct CvtModeline : KWin::CvtModeline
{
    uint32_t refreshRate() const;
};
#include "displays-old-refresh.inc"
}
static QJsonArray curveToFile(const AutoBrightnessCurve &curve)
{
    QJsonArray all;
    for (const auto &[light, brightness] : curve.points()) {
        all.append(QJsonArray{light, brightness});
    }
    return all;
}
// Without a brightness that no display can have, and without a single step of an old file
static std::optional<AutoBrightnessCurve> curveFromFile(QJsonArray points)
{
    if (points.size() == 1 && !points[0].isArray()) {
        return std::nullopt;
    }
    for (QJsonValueRef point : points) {
        if (QJsonArray pair = point.toArray(); pair.size() == 2 && pair[1].isDouble()) {
            pair[1] = std::clamp(pair[1].toDouble(), 0.0, 1.0);
            point = pair;
        }
    }
    return Before::AutoBrightnessCurve::fromArray(points).transform([](const Before::AutoBrightnessCurve &curve) {
        std::map<double, double> all;
        for (const QJsonValue &point : curve.toArray()) {
            all.emplace(point[0].toDouble(), point[1].toDouble());
        }
        return AutoBrightnessCurve(std::move(all));
    });
}
static bool fits(const QJsonObject &cvt)
{
    return std::ranges::all_of(std::to_array({"hdisplay", "hsyncStart", "hsyncEnd", "htotal", "hskew", "vdisplay", "vsyncStart", "vsyncEnd", "vtotal", "vscan"}), [&cvt](const char *name) {
        const int number = cvt[name].toInt();
        return number >= 0 && number <= UINT16_MAX;
    });
}
static std::optional<OutputModeline> possible(const std::optional<OutputModeline> &mode) { return mode && mode->cvt() && !isReal(*mode->cvt()) ? std::nullopt : mode; }
#include "displays-old.inc"
}

namespace KWin
{
using QUuid = FakeUuid<1>;
using QStandardPaths = FakePaths<1>;
Q_STATIC_LOGGING_CATEGORY(KWIN_OUTPUT_CONFIG, "ours")
#include "displays-new.inc"

static bool operator==(const AutoBrightnessCurve &a, const AutoBrightnessCurve &b) { return a.points() == b.points(); }
}

using namespace KWin;

static const char *const configName = "kwinoutputconfig.json";
static int checks = 0;

static bool check(const QString &what, bool good)
{
    ++checks;
    if (!good && ++differences < 15) {
        printf("differ: %s\n", qPrintable(what));
    }
    return good;
}

template<typename T>
static T one(std::initializer_list<T> of) { return of.begin()[roll(of.size())]; }

template<typename T>
static T upTo(T last) { return T(roll(int(last) + 1)); }

static QByteArray readFile(int side)
{
    QFile file(QStringLiteral("/tmp/displays/%1/%2").arg(side).arg(configName));
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray("no file");
}

static void writeFiles(const QByteArray &data)
{
    for (int side : {0, 1}) {
        QFile file(QStringLiteral("/tmp/displays/%1/%2").arg(side).arg(configName));
        if (file.open(QIODevice::WriteOnly)) {
            file.write(data);
        }
    }
}

static QSize someSize() { return one<QSize>({{640, 480}, {1280, 720}, {1280, 800}, {1920, 1080}, {1920, 1200}, {2560, 1440}, {2880, 1800}, {3440, 1440}, {3840, 1080}, {3840, 2160}, {7680, 2160}, {1080, 1920}, {720, 1600}}); }

static double someNumber()
{
    switch (roll(6)) {
    case 0: return roll(5);
    case 1: return roll(20) * 0.25;
    case 2: return roll(0.0, 1.0);
    case 3: return roll(0.0, 1000.0);
    case 4: return one({-1.0, 1e-7, 1e21, 49.999, 50.0, 1e300, 123456789012.5, 0.1 + 0.2, -0.0, 5.0, 5.0001});
    default: return roll(3000);
    }
}

static OutputModeline someMode(OutputModeline::Flags flags = {})
{
    flags.setFlag(OutputModeline::Flag::Preferred, roll(6) == 0);
    flags.setFlag(OutputModeline::Flag::Generated, roll(8) == 0);
    flags.setFlag(OutputModeline::Flag::ReducedBlanking, roll(8) == 0);
    const uint32_t refresh = one<uint32_t>({24000, 30000, 49999, 50000, 59940, 60000, 120000, 165000});
    if (roll(2)) {
        return OutputModeline(someSize(), refresh, flags);
    }
    CvtModeline timings = CvtModeline::generate(someSize(), refresh, roll(2));
    if (roll(6) == 0) {
        timings.flags |= one({DRM_MODE_FLAG_INTERLACE, DRM_MODE_FLAG_DBLSCAN, DRM_MODE_FLAG_PHSYNC});
    }
    timings.vscan = roll(5) ? 0 : roll(4);
    return OutputModeline(timings, flags);
}

static QString someUuid() { return QStringLiteral("00000000-0000-0000-0000-%1").arg(1 + roll(12), 12, 16, QLatin1Char('0')); }

static QString somePath() { return one<QString>({QString(), QString(), "/a/profile.icc", "/gone.icc", QString::fromUtf8("/ü\"\\\n\t\x01/😀.icc"), "/b"}); }

static AutoBrightnessCurve someCurve()
{
    AutoBrightnessCurve curve;
    for (int i = roll(6); i > 0; --i) {
        curve.adjust(one({roll(0.0, 1.0), roll(5) * 0.25}), one({roll(0.0, 2000.0), roll(5) * 100.0}));
    }
    return curve;
}

// Few names, so that many displays look alike.
static BackendOutput someDisplay(int number)
{
    BackendOutput output;
    output.m_edid.name = one<QByteArray>({"", "GSM 1", "GSM 1", "GSM 2", "DEL 3 \"x\"", "LEN 4"});
    output.m_edid.sum = one<QString>({"", "aaaa", "aaaa", "bbbb", "cccc"});
    output.m_mstPath = one<QByteArray>({"", "", "mst:1-2", "mst:1-3"});
    output.m_name = one<QString>({"DP-%1", "HDMI-A-%1", "eDP-%1", "VGA-%1"}).arg(number);
    output.m_isInternal = roll(4) == 0;
    output.m_isNonDesktop = roll(15) == 0;
    output.m_isPlaceholder = roll(25) == 0;
    output.m_isDdcCiKnownBroken = roll(4) == 0;
    output.m_capabilities.setFlag(BackendOutput::Capability::Disable, roll(5));
    output.m_physicalSize = roll(20) ? QSize(40 + roll(1800), 40 + roll(1100)) : QSize(roll(5), roll(5));
    output.m_panelOrientation = upTo(OutputTransform::FlipX270);
    output.m_brightnessDevice = reinterpret_cast<BrightnessDevice *>(roll(2) * 8);
    if (roll(3) == 0) {
        output.m_edid.native = someSize();
    }
    if (roll(3) == 0) {
        output.m_advertisedMaxAverageBrightness = roll(50.0, 1000.0);
    }
    bool isUsable = false;
    while (!isUsable) {
        output.m_modes.clear();
        for (int i = roll(12); i >= 0; --i) {
            const auto mode = std::make_shared<OutputMode>(someMode());
            const bool isInterlaced = mode->modeline().cvt() && mode->modeline().cvt()->flags & DRM_MODE_FLAG_INTERLACE;
            if (roll(15) == 0) {
                mode->setRemoved();
            } else if (!(mode->flags() & OutputModeline::Flag::Generated)) {
                isUsable |= !isInterlaced || mode->flags() & OutputModeline::Flag::Preferred;
            }
            output.m_modes.append(mode);
        }
    }
    output.m_currentMode = output.m_modes[roll(output.m_modes.size())];
    output.m_scale = one({1.0, 1.25, 1.5, 2.0});
    output.m_scaleSetting = output.m_scale;
    return output;
}

// What the user does in the settings, or a program
static void change(BackendOutput &output)
{
    output.m_isEnabled = roll(4);
    output.m_position = {roll(5000) - 1000, roll(3000) - 1000};
    output.m_priority = roll(50) ? roll(5) : one<uint32_t>({INT_MAX, UINT_MAX});
    output.m_scale = one({1.0, 1.25, 1.5, 2.0});
    output.m_scaleSetting = roll(10) ? one({1.0, 1.05, 1.5, 3.0}) : roll(0.5, 5.0);
    output.m_customModes.clear();
    for (int i = roll(3); i > 0; --i) {
        output.m_customModes.append(someMode(OutputModeline::Flag::Custom));
    }
    output.m_desiredMode = roll(4) == 0 ? OutputModeline() : output.m_customModes.size() && roll(2) ? output.m_customModes.back() : roll(6) ? output.m_modes[roll(output.m_modes.size())]->modeline() : someMode();
    output.m_transform = upTo(OutputTransform::FlipX270);
    output.m_manualTransform = upTo(OutputTransform::FlipX270);
    output.m_overscan = roll(101);
    output.m_rgbRange = upTo(BackendOutput::RgbRange::Limited);
    output.m_vrrPolicy = upTo(VrrPolicy::Automatic);
    output.m_highDynamicRange = roll(2);
    output.m_referenceLuminance = roll(1000);
    output.m_wideColorGamut = roll(2);
    output.m_autoRotationPolicy = upTo(BackendOutput::AutoRotationPolicy::Always);
    output.m_dpmsMode = roll(3) ? BackendOutput::DpmsMode::On : upTo(BackendOutput::DpmsMode::Off);
    output.m_iccProfilePath = somePath();
    output.m_hdrIccProfilePath = somePath();
    output.m_colorProfileSource = upTo(BackendOutput::ColorProfileSource::EDID);
    output.m_hdrColorProfileSource = upTo(BackendOutput::ColorProfileSource::EDID);
    for (auto *value : {&output.m_maxPeakBrightnessOverride, &output.m_maxAverageBrightnessOverride, &output.m_minBrightnessOverride}) {
        *value = roll(2) ? std::optional(someNumber()) : std::nullopt;
    }
    output.m_sdrGamutWideness = roll(0.0, 1.0);
    output.m_brightnessSetting = roll(0.0, 1.0);
    output.m_allowSdrSoftwareBrightness = roll(2);
    output.m_colorPowerTradeoff = upTo(BackendOutput::ColorPowerTradeoff::PreferAccuracy);
    output.m_uuid = roll(4) ? someUuid() : QString();
    output.m_replicationSource = roll(4) ? QString() : someUuid();
    output.m_detectedDdcCi = roll(2);
    output.m_allowDdcCi = roll(2);
    output.m_maxBitsPerColor = roll(18);
    output.m_edrPolicy = upTo(BackendOutput::EdrPolicy::Always);
    output.m_sharpnessSetting = roll(0.0, 1.0);
    output.m_automaticBrightness = roll(2);
    output.m_autoBrightnessCurve = someCurve();
    output.m_abmLevel = roll(5);
}

static QJsonValue someValue(int depth)
{
    switch (roll(depth > 2 ? 6 : 9)) {
    case 0: return QJsonValue();
    case 1: return bool(roll(2));
    case 2: return one({0, 1, 2, 5, 6, 16, 17, 100, 101, -1, INT_MAX, INT_MIN, 60000, 1000001, -1000001});
    case 3: return one<qint64>({1LL << 31, 1LL << 32, (1LL << 53) + 1, -(1LL << 40), INT64_MAX, 65536 + 1920, 65536 + 1080, 1080 - 65536});
    case 4: return someNumber();
    case 5: return one<QString>({"", "outputs", "Rotated90", "Flipped", "Full", "Always", "always", "ICC", "EDID", "sRGB", "PreferAccuracy", "InTabletMode", "x", "a\u0000b", "/a/profile.icc"});
    case 6: {
        QJsonArray list;
        for (int i = roll(5); i > 0; --i) {
            list.append(someValue(depth + 1));
        }
        return list;
    }
    case 7: return QJsonArray{someNumber(), someNumber()};
    default: return QJsonObject{{"x", someValue(depth + 1)}, {"width", someValue(depth + 1)}, {"height", someValue(depth + 1)}};
    }
}

// Timings without a length would make the original crash.
static bool isDeadly(const QString &key, const QJsonValue &value) { return (key == "htotal" || key == "vtotal") && uint16_t(value.toInt()) == 0; }

static QJsonValue ruined(const QJsonValue &value, int rarity)
{
    if (value.isObject()) {
        QJsonObject object = value.toObject();
        for (const QString &key : object.keys()) {
            if (roll(rarity) == 0 && key != "data") {
                const QJsonValue other = someValue(0);
                if (roll(3) == 0 && key != "htotal" && key != "vtotal") {
                    object.remove(key);
                } else if (!isDeadly(key, other)) {
                    object[key] = other;
                }
            } else {
                object[key] = ruined(object[key], rarity);
            }
        }
        return object;
    }
    if (value.isArray()) {
        QJsonArray list;
        for (const QJsonValue &one : value.toArray()) {
            if (roll(rarity * 4)) {
                list.append(ruined(one, rarity));
            }
            if (roll(rarity * 4) == 0) {
                list.append(ruined(one, rarity));
            }
        }
        return list;
    }
    return value;
}

// A file of an older version has modes without timings, sometimes without flags.
static QJsonObject oldMode(const OutputModeline &mode)
{
    QJsonObject old{{"width", mode.size().width()}, {"height", mode.size().height()}, {"refreshRate", int(mode.refreshRate())}};
    if (roll(2)) {
        old["flags"] = int(mode.flags());
    }
    return old;
}

static QByteArray ruinedFile(const std::deque<BackendOutput> &displays)
{
    QByteArray data = readFile(0);
    if (roll(3) == 0) {
        // Some letters are wrong, but no number becomes 0.
        for (int i = roll(3); i >= 0 && !data.isEmpty(); --i) {
            const int place = roll(data.size());
            switch (roll(3)) {
            case 0: data.truncate(place); break;
            case 1: data[place] = one({' ', '"', '{', '}', '[', ']', ',', ':', '\\', 'n', '\n', '\x80', '\xc3'}); break;
            case 2: data.insert(place, one<QByteArray>({" ", "\"", "\\u00e4", "\\ud83d", "\\x", "null", "true", "[]", "\xef\xbb\xbf", "1", "e5", ".5", "-"})); break;
            }
        }
        const QByteArray text = data.simplified().replace(' ', "");
        return text.contains("total\":0") || text.contains("total\":.") || text.contains("total\":-") || QRegularExpression("total\":\\d*(\\D|\\d{4})").match(QString::fromLatin1(text)).hasMatch() ? QByteArray("[") : data;
    }
    QJsonArray all = QJsonDocument::fromJson(data).array();
    for (qsizetype i = 0; i < all.size(); ++i) {
        QJsonObject part = all[i].toObject();
        QJsonArray list = part["data"].toArray();
        for (qsizetype j = 0; j < list.size() && part["name"] == "outputs"; ++j) {
            QJsonObject display = list[j].toObject();
            const auto &some = displays[roll(displays.size())];
            if (roll(3) == 0) {
                const bool isCustom = roll(3) == 0;
                display["mode"] = oldMode(isCustom && some.m_customModes.size() ? some.m_customModes.back() : some.m_modes[roll(some.m_modes.size())]->modeline());
                if (isCustom && some.m_customModes.size()) {
                    display["customModes"] = QJsonArray{oldMode(some.m_customModes.back())};
                }
            }
            if (roll(5) == 0) {
                display["uuid"] = someUuid();
            }
            if (roll(5) == 0) {
                display.remove("colorProfileSource");
            }
            if (roll(8) == 0) {
                display["autoBrightnessCurve"] = QJsonArray{0, 10, 200.5, 1000};
            }
            list[j] = display;
        }
        part["data"] = list;
        all[i] = part;
    }
    all = ruined(all, one({5, 30, 200, 100000})).toArray();
    return QJsonDocument(all).toJson(roll(2) ? QJsonDocument::Indented : QJsonDocument::Compact);
}

static void compare(const QString &when, bool isMoved, const OutputConfiguration &before, const OutputConfiguration &after, std::deque<BackendOutput> &displays)
{
    int number = 0;
    for (BackendOutput &display : displays) {
        const auto old = before.constChangeSet(&display), now = after.constChangeSet(&display);
        const QString where = QStringLiteral("%1, display %2: ").arg(when).arg(number++);
        if (!check(where + "asked for", bool(old) == bool(now)) || !old) {
            continue;
        }
        if (isMoved) {
            now->pos = old->pos;
        }
#define FIELD(name) check(where + #name, old->name == now->name);
#include "displays-fields.inc"
    }
}

static void live(int round)
{
    for (int side : {0, 1}) {
        QDir().mkpath(FakePaths<0>::writableLocation({}));
        QDir().mkpath(FakePaths<1>::writableLocation({}));
        QFile::remove(QStringLiteral("/tmp/displays/%1/%2").arg(side).arg(configName));
    }
    FakeUuid<0>::number = FakeUuid<1>::number = 0;
    std::deque<BackendOutput> displays;
    for (int i = 0; i < 6; ++i) {
        displays.push_back(someDisplay(i % 4));
        change(displays.back());
    }
    auto before = std::make_unique<Original::OutputConfigurationStore>();
    auto after = std::make_unique<KWin::OutputConfigurationStore>();
    static InputDevice lid{true}, mouse{false};
    for (int step = 0; step < 25; ++step) {
        const QString when = QStringLiteral("life %1, step %2").arg(round).arg(step);
        if (roll(5) == 0) {
            // A new start, sometimes with another file. The old ones write theirs first.
            before.reset();
            after.reset();
            check(when + ", the last file", readFile(0) == readFile(1));
            if (roll(3)) {
                writeFiles(ruinedFile(displays));
            }
            warnings[0] = warnings[1] = 0;
            before = std::make_unique<Original::OutputConfigurationStore>();
            after = std::make_unique<KWin::OutputConfigurationStore>();
            check(when + QStringLiteral(", warnings: %1 and %2").arg(warnings[0]).arg(warnings[1]), warnings[0] == warnings[1]);
            // Asking changes something in there, so look at it before that.
            if (roll(2)) {
                before.reset();
                after.reset();
                if (!check(when + ", what was read", readFile(0) == readFile(1)) && differences < 5) {
                    printf("%s\n%s\n", readFile(0).constData(), readFile(1).constData());
                }
                before = std::make_unique<Original::OutputConfigurationStore>();
                after = std::make_unique<KWin::OutputConfigurationStore>();
            }
        } else if (roll(100) == 0) {
            before->clear();
            after->clear();
        }
        QList<BackendOutput *> connected;
        for (BackendOutput &display : displays) {
            if (roll(5) < 2) {
                connected.insert(roll(connected.size() + 1), &display);
            }
        }
        const bool isLidClosed = roll(3) == 0, isTablet = roll(2);
        theInput.list = roll(2) ? QList<InputDevice *>{&mouse, &lid} : QList<InputDevice *>{&mouse};
        theKScreen.reset();
        if (roll(3) == 0) {
            theKScreen.emplace();
            for (BackendOutput *output : connected) {
                if (roll(4)) {
                    BackendOutput wanted = *output;
                    change(wanted);
                    const auto mode = roll(2) ? std::optional(roll(2) ? someMode() : output->m_modes[roll(output->m_modes.size())]->modeline()) : std::nullopt;
                    *theKScreen->changeSet(output) = {.currentMode = mode, .enabled = wanted.m_isEnabled, .transform = wanted.m_transform, .overscan = wanted.m_overscan, .rgbRange = wanted.m_rgbRange, .vrrPolicy = wanted.m_vrrPolicy};
                }
            }
        }
        const auto orientation = upTo(AccelerometerOrientation::FaceDown);
        const auto old = before->queryConfig(connected, isLidClosed, orientation, isTablet);
        const auto now = after->queryConfig(connected, isLidClosed, orientation, isTablet);
        if (check(when + ", an answer", old.has_value() == now.has_value()) && old) {
            check(when + ", the kind of answer", int(old->second) == int(now->second));
            compare(when, isLidClosed && now->second == KWin::OutputConfigurationStore::ConfigType::Generated, old->first, now->first, displays);
        }
        check(when + ", rotates", before->isAutoRotateActive(connected, isTablet) == after->isAutoRotateActive(connected, isTablet));
        check(when + ", changes the brightness", before->isAutoBrightnessActive(connected) == after->isAutoBrightnessActive(connected));
        for (BackendOutput *output : connected) {
            if (roll(3) == 0) {
                change(*output);
            } else if (const auto wanted = old ? old->first.constChangeSet(output) : nullptr) {
                output->m_isEnabled = wanted->enabled.value_or(true);
                output->m_position = wanted->pos.value_or(QPoint());
                output->m_priority = wanted->priority.value_or(0);
                output->m_desiredMode = wanted->desiredMode.value_or(OutputModeline());
                output->m_scaleSetting = wanted->scaleSetting.value_or(1);
            }
        }
        if (roll(2)) {
            before->storeConfig(connected, isLidClosed);
            after->storeConfig(connected, isLidClosed);
            check(when + ", the file", readFile(0) == readFile(1));
        }
    }
}

static void checkOurs()
{
    std::deque<BackendOutput> displays;
    QList<BackendOutput *> connected;
    for (int i = 0; i < 20; ++i) {
        displays.push_back(someDisplay(i));
        displays.back().m_edid.name = "NAME " + QByteArray::number(i);
        connected.append(&displays.back());
    }
    writeFiles("[]");
    KWin::OutputConfigurationStore store;
    const auto save = [&](rlim_t most = RLIM_INFINITY) {
        std::ranges::for_each(displays, change);
        rlimit limit;
        getrlimit(RLIMIT_FSIZE, &limit);
        const rlimit small{std::min(most, limit.rlim_cur), limit.rlim_max};
        setrlimit(RLIMIT_FSIZE, &small);
        store.storeConfig(connected, false);
        setrlimit(RLIMIT_FSIZE, &limit);
        return readFile(1);
    };
    QByteArray last = save();
    check("a file that doesn't get written at once", last.size() > 20000);
    signal(SIGXFSZ, SIG_IGN); // then it's an error, as on a full disk
    for (const rlim_t most : {0, 100, 20000}) {
        warnings[1] = 0;
        check("the old file stays when there is no room for the new one", save(most) == last);
        check("and somebody hears of it", warnings[1] == 1);
    }
    const QByteArray now = save();
    check("the next one is saved", now != last && QJsonDocument::fromJson(now).array().size() == 2);
    check("nothing else is left there", QDir(FakePaths<1>::writableLocation({})).entryList(QDir::Files | QDir::Hidden).size() == 1);

    last = now;
    for (const bool hasWorked : {false, true}) {
        store.tryOut();
        check("settings that may not work aren't saved", save() == last);
        store.settle(hasWorked);
        check("until they have", (readFile(1) == last) == !hasWorked);
    }
    last = readFile(1);
    store.settle(true);
    check("nothing to save without a test", readFile(1) == last && save() != last);
}

int main(int count, char **arguments)
{
    qInstallMessageHandler(::count);
    const int rounds = count > 1 ? atoi(arguments[1]) : 4000;
    for (int round = 0; round < rounds; ++round) {
        live(round);
    }
    for (int round = 0; round < 200000; ++round) {
        const QSize size = someSize(), target = someSize();
        const double sourceScale = 1 + roll(9) * 0.25;
        const double mirrored = Original::mirrorScale(size, sourceScale, target);
        const Facet::Mirroring both[]{{u"a", 1, nullptr, 0, sourceScale, size.width(), size.height(), true}, {u"b", 1, u"a", 1, 3.0, target.width(), target.height(), true}};
        Facet::Mirrored answers[2];
        Facet::facet_display_mirrors(both, 2, answers);
        check("mirrored scale", mirrored == answers[1].scale && answers[0].scale == sourceScale);
        check("mirrored offset", Original::calculateRenderOffset(size, sourceScale, target, mirrored) == QPoint(answers[1].x, answers[1].y));

        const auto number = [] {
            return uint16_t(roll(2) ? roll(65536) : roll(10));
        };
        Original::Before::CvtModeline timings;
        static_cast<CvtModeline &>(timings) = {uint32_t(roll(2) ? roll(1000000) : dice()), number(), number(), number(), std::max<uint16_t>(number(), 1), number(), number(), number(), number(), std::max<uint16_t>(number(), 1), number(), uint32_t(roll(64))};
        check("refresh rate", timings.refreshRate() == static_cast<CvtModeline &>(timings).refreshRate());
    }
    for (int round = 0; round < 20000; ++round) {
        Original::Before::AutoBrightnessCurve before;
        AutoBrightnessCurve after;
        for (int i = roll(12); i > 0; --i) {
            const double brightness = one({roll(0.0, 1.0), roll(5) * 0.25}), light = one({roll(0.0, 2000.0), roll(5) * 100.0});
            before.adjust(brightness, light);
            after.adjust(brightness, light);
            check("curve", before.toArray() == Original::curveToFile(after));
        }
    }
    checkOurs();
    printf("%d checks, %d differ\n", checks, differences);

    // A usual computer: one display of its own, and two others at work and at home.
    std::deque<BackendOutput> displays;
    while (displays.size() < 3) {
        BackendOutput display = someDisplay(displays.size());
        display.m_edid.name = "NAME " + QByteArray::number(displays.size());
        display.m_isNonDesktop = display.m_isPlaceholder = false;
        change(display);
        display.m_isEnabled = true;
        displays.push_back(display);
    }
    QList<BackendOutput *> connected;
    std::ranges::transform(displays, std::back_inserter(connected), [](auto &display) {
        return &display;
    });
    const auto cost = [&](auto &store) {
        const double query = nanoseconds([&] {
            keep(store.queryConfig(connected, false, AccelerometerOrientation::Undefined, false));
        });
        return std::pair(query, nanoseconds([&] {
            store.storeConfig(connected, false);
        }));
    };
    writeFiles("[]");
    Original::OutputConfigurationStore before;
    KWin::OutputConfigurationStore after;
    before.storeConfig(connected, false);
    after.storeConfig(connected, false);
    const auto old = cost(before), now = cost(after);
    printTimesHeader();
    printTimes("what three displays should do", old.first, now.first);
    printTimes("save it", old.second, now.second);
    printTimes("read it", nanoseconds([] {
        Original::OutputConfigurationStore store;
        store.clear();
    }), nanoseconds([] {
        KWin::OutputConfigurationStore store;
        store.clear();
    }));
    return differences != 0;
}
