/*
    SPDX-FileCopyrightText: 2020 Ismael Asensio <isma.af@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "ruleitem.h"

namespace KWin
{

static_assert(RuleItem::OptionList == 10 && RulePolicy::ForceRule == 4 && RuleItem::SuggestionOnly == 16, "rust/pages/src/rules.rs has the same numbers");

RuleItem::RuleItem(const Facet::RuleProperty &property)
    : m_key(QLatin1StringView(property.key))
    , m_type(Type(property.kind))
    , m_name(ki18nd(TRANSLATION_DOMAIN, property.name).toString())
    , m_section(ki18nd(TRANSLATION_DOMAIN, property.section).toString())
    , m_icon(QIcon::fromTheme(property.icon))
    , m_description(property.tip.text ? property.tip.localized().toString() : QString(""))
    , m_toldKey(QLatin1StringView(property.told))
    , m_flags(NoFlags)
    , m_enabled(false)
    , m_policy(std::make_unique<RulePolicy>(RulePolicy::Type(property.policy)))
{
    reset();
    // Nothing is there before the settings are.
    m_flags = QFlags<Flags>::fromInt(property.flags);
    if (property.list) {
        QList<OptionsModel::Data> choices = OptionsModel::choices(Facet::facet_rulepage_choice, property.list);
        // Placements are numbered without a sign, as PlacementPolicy is, and whoever reads the value gets that type.
        if (qstrcmp(property.key, "placement") == 0) {
            for (OptionsModel::Data &choice : choices) {
                choice.value = choice.value.toUInt();
            }
        }
        setOptionsData(choices);
    }
}

void RuleItem::reset()
{
    m_enabled = hasFlag(AlwaysEnabled) || hasFlag(StartEnabled);
    m_value = typedValue(QVariant());
    m_suggestedValue = QVariant();
    m_policy->resetValue();
    if (m_options) {
        m_options->resetValue();
    }
}

QString RuleItem::key() const
{
    return m_key;
}

QString RuleItem::name() const
{
    return m_name;
}

QString RuleItem::section() const
{
    return m_section;
}

QString RuleItem::iconName() const
{
    return m_icon.name();
}

QIcon RuleItem::icon() const
{
    return m_icon;
}

QString RuleItem::description() const
{
    return m_description;
}

QString RuleItem::toldKey() const
{
    return m_toldKey;
}

bool RuleItem::isEnabled() const
{
    return m_enabled;
}

void RuleItem::setEnabled(bool enabled)
{
    m_enabled = (enabled && !hasFlag(SuggestionOnly)) || hasFlag(AlwaysEnabled);
}

bool RuleItem::hasFlag(RuleItem::Flags flag) const
{
    return m_flags.testFlag(flag);
}

RuleItem::Type RuleItem::type() const
{
    return m_type;
}

QVariant RuleItem::value() const
{
    if (m_options && m_type == Option && m_options->selectedIndex() >= 0) {
        return m_options->value();
    }
    return m_value;
}

void RuleItem::setValue(QVariant value)
{
    m_value = typedValue(value, m_value.toUInt());
    selectOption();
}

void RuleItem::load(bool enabled, const QVariant &value)
{
    setEnabled(enabled);
    m_value = m_type == NetTypes ? QVariant(value.toUInt()) : typedValue(value);
    selectOption();
}

// A value that isn't offered leaves the list without a choice, and stays in the settings until somebody makes one. A property
// that isn't in the rule offers the first one.
void RuleItem::selectOption()
{
    if (m_options && m_type == Option) {
        const int index = m_options->indexOf(m_value);
        m_options->select(index < 0 && !m_enabled ? 0 : index);
    }
}

QVariant RuleItem::suggestedValue() const
{
    return m_suggestedValue;
}

void RuleItem::setSuggestedValue(QVariant value)
{
    m_suggestedValue = value.isNull() ? QVariant() : typedValue(value);
}

QVariant RuleItem::options() const
{
    if (!m_options) {
        return QVariant();
    }
    return QVariant::fromValue(m_options.get());
}

void RuleItem::setOptionsData(const QList<OptionsModel::Data> &data)
{
    if (m_type != Option && m_type != OptionList && m_type != NetTypes) {
        return;
    }
    if (!m_options) {
        m_options = std::make_unique<OptionsModel>(QList<OptionsModel::Data>{}, m_type == NetTypes);
    }
    m_options->updateModelData(data);
    selectOption();
}

int RuleItem::policy() const
{
    return m_policy->value();
}

void RuleItem::setPolicy(int policy)
{
    m_policy->setValue(policy);
}

RulePolicy::Type RuleItem::policyType() const
{
    return m_policy->type();
}

QVariant RuleItem::policyModel() const
{
    return QVariant::fromValue(m_policy.get());
}

QString RuleItem::policyKey() const
{
    return m_policy->policyKey(m_key);
}

QVariant RuleItem::typedValue(const QVariant &value, uint windowTypes) const
{
    switch (type()) {
    case Undefined:
    case Option:
        if (value.typeId() == QMetaType::QStringList) {
            // The setting is defined as a `StringList`, but we need a `QString`
            // to check for a single option. Main case: Virtual Desktops on X11
            return value.toString();
        }
        return value;
    case Boolean:
        return value.toBool();
    case Integer:
    case Percentage:
        return value.toInt();
    case NetTypes:
        return Facet::facet_rulepage_kinds(value.toUInt(), m_options ? m_options->allOptionsMask() : 0, windowTypes);
    case Point: {
        const QPoint point = value.toPoint();
        return (point == invalidPoint) ? QPoint(0, 0) : point;
    }
    case Size:
        return value.toSize();
    case String:
        if (value.typeId() == QMetaType::QStringList && !value.toStringList().isEmpty()) {
            return value.toStringList().at(0).trimmed();
        }
        return value.toString().trimmed();
    case Shortcut:
        return value.toString();
    case OptionList:
        return value.toStringList();
    }
    return value;
}

} // namespace

#include "moc_ruleitem.cpp"
