/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The settings of all displays that were ever connected, as rust/ffi/src/displaystore.rs offers them. Both files must say
    the same.
*/
#pragma once

#include "core/output.h"

#include <cstddef>
#include <cstdint>
#include <optional>

namespace KWin::Facet
{

// Rust's enum of the same name: a number that says whether there is a value, and the value.
template<typename T>
struct Maybe
{
    int known = 0;
    T value = {};

    Maybe() = default;
    template<typename U>
    Maybe(const U &from)
        : known(1)
        , value(static_cast<T>(from))
    {
    }
    template<typename U>
    Maybe(const std::optional<U> &from)
        : known(from.has_value())
        , value(from ? static_cast<T>(*from) : T())
    {
    }
    template<typename U = T>
    std::optional<U> as() const
    {
        return known ? std::optional<U>(static_cast<U>(value)) : std::nullopt;
    }
};

// A list, or nothing at all
template<typename T>
struct Many
{
    const T *data = nullptr;
    size_t len = 0;
    bool known = false;
};

struct Modeline
{
    int width;
    int height;
    uint32_t refresh;
    uint32_t flags;
    bool exact;
    CvtModeline timings;
};

struct Offered
{
    Modeline mode;
    bool removed;
};

struct CurvePoint
{
    double light;
    double brightness;
};

struct DisplayValues
{
    Maybe<Modeline> mode;
    Maybe<double> scale;
    Maybe<uint32_t> transform;
    Maybe<uint32_t> manualTransform;
    Maybe<uint32_t> overscan;
    Maybe<uint32_t> rgbRange;
    Maybe<uint32_t> adaptiveSync;
    Maybe<bool> highDynamicRange;
    Maybe<uint32_t> referenceLuminance;
    Maybe<bool> wideGamut;
    Maybe<uint32_t> autoRotation;
    Maybe<uint32_t> colorSource;
    Maybe<uint32_t> hdrColorSource;
    Maybe<double> maxPeakBrightness;
    Maybe<double> maxAverageBrightness;
    Maybe<double> minBrightness;
    Maybe<double> gamutWideness;
    Maybe<double> brightness;
    Maybe<bool> softwareBrightness;
    Maybe<uint32_t> colorPower;
    Maybe<bool> detectedDdc;
    Maybe<bool> allowDdc;
    Maybe<uint32_t> maxBits;
    Maybe<uint32_t> extendedRange;
    Maybe<double> sharpness;
    Maybe<bool> automaticBrightness;
    Maybe<uint32_t> backlightSaving;
};

struct ConnectedDisplay
{
    Many<char16_t> edid;
    Many<char16_t> hash;
    Many<char16_t> path;
    Many<char16_t> connector;
    Many<Offered> modes;
    double scale;
    double averageBrightness;
    int size[2];
    int native[2]; // 0 if nobody knows it
    uint32_t panel;
    bool relevant;
    bool internal;
    bool canBeOff;
    bool dimsByItself;
    bool brokenDdc;
};

struct DisplayState
{
    DisplayValues values;
    Many<char16_t> uuid;
    Many<char16_t> profile;
    Many<char16_t> hdrProfile;
    Many<char16_t> source;
    Many<Modeline> customModes;
    Many<CurvePoint> curve;
    int position[2];
    int priority;
    bool enabled;
};

struct WantedDisplay
{
    DisplayState state;
    Modeline mode;
    size_t display;
    bool isNew; // settings that nobody has made up are missing
};

struct DisplayHint
{
    Maybe<bool> enabled;
    Maybe<Modeline> mode;
    Maybe<uint32_t> transform;
    Maybe<uint32_t> overscan;
    Maybe<uint32_t> rgbRange;
    Maybe<uint32_t> adaptiveSync;
};

enum class DisplayAnswer {
    NoDisplays,
    Known,
    LidClosed,
    New,
};

struct DisplayStore;

extern "C" {
DisplayStore *facet_displays_new();
void facet_displays_free(DisplayStore *store);
void facet_displays_clear(DisplayStore *store);
bool facet_displays_load(DisplayStore *store, const char *data, size_t len, void (*timings)(int width, int height, uint32_t refresh, bool reduced, CvtModeline &timings), void (*complain)(const char *text, size_t len));
void facet_displays_save(const DisplayStore *store, void *context, void (*write)(void *context, const char *data, size_t len));
// What gets remembered from now on may not work. It isn't saved until somebody knows. Settle says whether there is something to
// save then. What didn't work is forgotten.
void facet_displays_try_out(DisplayStore *store);
bool facet_displays_settle(DisplayStore *store, bool hasWorked);
// Writes 36 letters.
using NewUuid = void (*)(char16_t *);
// New means that somebody has to call facet_displays_invent. After that, facet_displays_wanted has all answers.
DisplayAnswer facet_displays_query(DisplayStore *store, const ConnectedDisplay *displays, size_t len, bool lidClosed, NewUuid newUuid);
// Says for each display whether it will be on when the computer starts. Knows nothing about displays that were never together.
bool facet_displays_expected(const DisplayStore *store, const ConnectedDisplay *displays, size_t len, bool *enabled);
void facet_displays_invent(DisplayStore *store, const ConnectedDisplay *displays, size_t len, const DisplayHint *hints, bool lidClosed, bool hasLid);
// What wanted points to stays until the next question.
bool facet_displays_wanted(const DisplayStore *store, size_t number, WantedDisplay &wanted);
bool facet_displays_remember(DisplayStore *store, const ConnectedDisplay *displays, const DisplayState *now, size_t len, bool lidClosed, NewUuid newUuid);
uint32_t facet_timings_refresh(const CvtModeline &timings);
double facet_curve_sample(const CurvePoint *points, size_t len, double light);
// Whether changing the brightness through the cable doesn't work although the monitor claims it.
bool facet_display_has_broken_brightness(const char *manufacturer, size_t len, const char *name, size_t nameLen);
// The points from first to last have to go. Returns whether the new one comes to their place.
bool facet_curve_adjust(const CurvePoint *points, size_t len, CurvePoint added, size_t &first, size_t &last);
}

}
