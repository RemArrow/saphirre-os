/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The settings page for window rules, as rust/ffi/src/rulepage.rs offers it. Both files must say the same.
*/
#pragma once

#include "facet/text.h"
#include "facet/words.h"

namespace KWin::Facet
{

// One line of the page.
struct RuleProperty
{
    const char *key; // as in the settings file
    const char *name;
    const char *section;
    const char *icon;
    const char *told; // what queryWindowInfo calls it, or null
    Words tip;
    uint32_t kind; // as in RuleItem::Type
    uint32_t policy; // as in RulePolicy::Type
    uint32_t flags; // as in RuleItem::Flags
    uint32_t list; // for facet_rulepage_choice, or 0
};

struct RuleState
{
    bool enabled;
    int policy;
    int64_t value; // 0 for what is no number
};

enum RuleWarning : uint32_t {
    RuleForAllWindows = 1,
    RuleForAMoment = 2, // programs can undo it
    RuleMakesFaint = 4,
};

// How a rule compares its texts with those of a window, as in Rules::StringMatch, and what else it looks at.
struct RuleCandidate
{
    bool fits;
    bool whole;
    int windowClass;
    int role;
    int title;
    int tag;
    uint32_t kinds;
    int parent; // whether it matters
    bool hasParent;
};

// What a new rule looks at.
struct FreshRule
{
    uint32_t kinds;
    bool whole; // the class with the name before it
    bool role;
    bool title;
};

extern "C" {
// These say if there is something with this number.
bool facet_rulepage_property(size_t number, bool x11, RuleProperty &to);
bool facet_rulepage_choice(uint32_t list, size_t number, Choice &to);
bool facet_rulepage_policy(uint32_t policy, size_t number, Choice &to);
// What the settings file means by a policy: Rules::Unused for one that this kind of property can't have.
int facet_rulepage_meant(uint32_t policy, int saved);
// The kinds of windows after somebody has picked some, of those that the page offers.
uint32_t facet_rulepage_kinds(uint32_t picked, uint32_t offered, uint32_t before);
// The bit of a WindowType
uint32_t facet_rulepage_kind(int kind);
// One or more RuleWarning, from all properties in their order
uint32_t facet_rulepage_warnings(const RuleState *states, size_t len);
// Which rule is meant when somebody wants to change what holds for a window, or -1.
ptrdiff_t facet_rulepage_best(const RuleCandidate *rules, size_t len, bool wholeProgram, bool hasParent);
FreshRule facet_rulepage_fresh(Utf16 name, Utf16 windowClass, Utf16 role, int kind, bool wholeProgram);
}

}
