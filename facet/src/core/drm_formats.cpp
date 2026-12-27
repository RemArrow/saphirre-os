/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include "drm_formats.h"
#include "facet/render.h"

#include <span>

namespace KWin
{

ModifierList::ModifierList()
{
}

ModifierList::ModifierList(QList<uint64_t> &&move)
    : QList<uint64_t>(std::move(move))
{
}

ModifierList::ModifierList(const QList<uint64_t> &copy)
    : QList<uint64_t>(copy)
{
}

ModifierList::ModifierList(const std::initializer_list<uint64_t> &list)
    : QList<uint64_t>(list)
{
}

void ModifierList::insert(uint64_t modifier)
{
    if (!contains(modifier)) {
        push_back(modifier);
    }
}

void ModifierList::erase(uint64_t modifier)
{
    removeOne(modifier);
}

void ModifierList::insert(const ModifierList &other)
{
    for (const uint64_t &mod : other) {
        insert(mod);
    }
}

void ModifierList::intersect(const ModifierList &other)
{
    erase_if(*this, [&other](const uint64_t &mod) {
        return !other.contains(mod);
    });
}

ModifierList ModifierList::intersected(const ModifierList &other) const
{
    ModifierList ret;
    std::ranges::copy_if(*this, std::back_inserter(ret), [&other](uint64_t modifier) {
        return other.contains(modifier);
    });
    return ret;
}

FormatModifierMap::FormatModifierMap()
{
}

FormatModifierMap::FormatModifierMap(QHash<uint32_t, ModifierList> &&move)
    : QHash<uint32_t, ModifierList>(std::move(move))
{
}

FormatModifierMap::FormatModifierMap(const QHash<uint32_t, ModifierList> &copy)
    : QHash<uint32_t, ModifierList>(copy)
{
}

FormatModifierMap::FormatModifierMap(const std::initializer_list<std::pair<uint32_t, ModifierList>> &list)
    : QHash<uint32_t, ModifierList>(list)
{
}

bool FormatModifierMap::containsFormat(uint32_t format, uint64_t modifier) const
{
    const auto it = find(format);
    return it != end() && it->contains(modifier);
}

void FormatModifierMap::merge(const FormatModifierMap &other)
{
    for (auto it = other.begin(); it != other.end(); it++) {
        (*this)[it.key()].insert(it.value());
    }
}

FormatModifierMap FormatModifierMap::merged(const FormatModifierMap &other) const
{
    auto ret = *this;
    ret.merge(other);
    return ret;
}

FormatModifierMap FormatModifierMap::intersected(const FormatModifierMap &other) const
{
    FormatModifierMap ret;
    for (auto it = begin(); it != end(); it++) {
        const uint32_t format = it.key();
        const auto modifiers = it.value().intersected(other[format]);
        if (!modifiers.isEmpty()) {
            ret[format] = modifiers;
        }
    }
    return ret;
}

const std::unordered_map<uint32_t, FormatInfo> FormatInfo::s_knownFormats = [] {
    size_t len;
    const FormatInfo *all = Facet::facet_known_formats(len);
    std::vector<std::pair<uint32_t, FormatInfo>> pairs;
    for (const FormatInfo &info : std::span(all, len)) {
        pairs.emplace_back(info.drmFormat, info);
    }
    return std::unordered_map<uint32_t, FormatInfo>(pairs.begin(), pairs.end());
}();

std::optional<FormatInfo> FormatInfo::get(uint32_t drmFormat)
{
    const auto it = s_knownFormats.find(drmFormat);
    return it == s_knownFormats.end() ? std::nullopt : std::optional(it->second);
}

QString FormatInfo::drmFormatName(uint32_t format)
{
    char name[40];
    return QString::fromUtf8(name, Facet::facet_format_name(format, name));
}

}
