/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Texts for people and things to choose, as rust/ffi/src/words.rs offers them. Both files must say the same. Everything
    that they point to stays where it is.
*/
#pragma once

#include <KLocalizedString>

#include <cstdint>

namespace KWin::Facet
{

// In English, for the catalogue in TRANSLATION_DOMAIN.
struct Words
{
    const char *context; // or null
    const char *text; // or null
    bool rich; // has KDE's tags

    KLocalizedString localized() const
    {
        return rich ? kxi18ndc(TRANSLATION_DOMAIN, context, text) : context ? ki18ndc(TRANSLATION_DOMAIN, context, text) : ki18nd(TRANSLATION_DOMAIN, text);
    }
};

struct Choice
{
    int value;
    uint32_t how; // as in OptionsModel::OptionType
    Words name;
    const char *icon; // or null
    const char *tip; // or null
};

}
