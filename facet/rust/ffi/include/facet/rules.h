/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    What people want for certain windows, as rust/ffi/src/rules.rs offers it. Both files must say the same.
    How strongly a rule wants something, and what it can decide, have the numbers from the class Rules.
*/
#pragma once

#include "facet/text.h"

#include <cstdint>

namespace KWin::Facet
{

// What a rule asks of one of a window's texts, and how, as in Rules::StringMatch.
struct RulePattern
{
    Utf16 text;
    uint32_t how;
};

// Which windows a rule is for.
struct RuleAsks
{
    bool enabled;
    bool withName; // The name comes before the class.
    int parent; // 1 if the window has to belong to another one, -1 if it mustn't, or 0
    uint32_t kinds; // as in WindowTypes
    RulePattern windowClass;
    RulePattern role;
    RulePattern machine;
    RulePattern title;
    RulePattern tag;
};

struct RuleWindow
{
    int kind; // as in WindowType
    bool local; // whether the machine is this computer
    bool hasParent;
    Utf16 name;
    Utf16 windowClass;
    Utf16 role;
    Utf16 machine;
    Utf16 title;
    Utf16 tag;
};

struct RuleMatch
{
    bool fits;
    bool byTitle; // Another title can change the answer.
};

// What a rule says about how much one sees of a window while people use it, or while they don't.
struct RuleOpacity
{
    int strength;
    int other; // for the other one of the two
    int percent;
};

extern "C" {
// finds says whether a regular expression, the first text, is found in the second one.
RuleMatch facet_rule_fits(const RuleAsks &rule, const RuleWindow &window, bool (*finds)(Utf16 expression, Utf16 text));
// Which of the rules for a window decides something, from how strongly each of them wants it, or -1.
ptrdiff_t facet_rules_decisive(const int *strengths, size_t len, bool isNew);
double facet_rules_opacity(const RuleOpacity *rules, size_t len, double own);
// Makes sense of the strengths from the settings file, one for each Rules::Subject.
void facet_rule_tidy(int *strengths, bool noColours, bool noSize);
// Forgets what was only for once, and also what was only for as long as the window is there. Says if there was any.
bool facet_rule_spend(int *strengths, size_t len, bool gone);
}

}
