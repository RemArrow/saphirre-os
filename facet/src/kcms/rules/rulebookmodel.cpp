/*
    SPDX-FileCopyrightText: 2020 Ismael Asensio <isma.af@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "rulebookmodel.h"

namespace KWin
{

RuleBookModel::RuleBookModel(QObject *parent)
    : QAbstractListModel(parent)
    , m_ruleBook(new RuleBookSettings(this))
{
}

RuleBookModel::~RuleBookModel()
{
}

QHash<int, QByteArray> RuleBookModel::roleNames() const
{
    auto roles = QAbstractListModel::roleNames();
    roles.insert(DescriptionRole, QByteArray("display"));
    roles.insert(EnabledRole, QByteArray("isEnabled"));
    return roles;
}

int RuleBookModel::rowCount(const QModelIndex &parent) const
{
    return m_ruleBook->ruleCount();
}

QVariant RuleBookModel::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid | CheckIndexOption::ParentIsInvalid)) {
        return QVariant();
    }

    if (index.row() < 0 || index.row() >= rowCount()) {
        return QVariant();
    }

    const RuleSettings *settings = m_ruleBook->ruleSettingsAt(index.row());

    switch (role) {
    case RuleBookModel::DescriptionRole:
        return settings->description();
    case RuleBookModel::EnabledRole:
        return settings->enabled();
    }

    return QVariant();
}

bool RuleBookModel::setData(const QModelIndex &index, const QVariant &value, int role)
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid | CheckIndexOption::ParentIsInvalid)) {
        return false;
    }

    RuleSettings *settings = m_ruleBook->ruleSettingsAt(index.row());

    switch (role) {
    case RuleBookModel::DescriptionRole:
        if (settings->description() == value.toString()) {
            return true;
        }
        settings->setDescription(value.toString());
        break;
    case RuleBookModel::EnabledRole:
        if (settings->enabled() == value.toBool()) {
            return true;
        }
        settings->setEnabled(value.toBool());
        break;
    default:
        return false;
    }

    Q_EMIT dataChanged(index, index, {role});

    return true;
}

bool RuleBookModel::insertRows(int row, int count, const QModelIndex &parent)
{
    if (row < 0 || row > rowCount() || parent.isValid()) {
        return false;
    }

    beginInsertRows(parent, row, row + count - 1);
    for (int i = 0; i < count; i++) {
        RuleSettings *settings = m_ruleBook->insertRuleSettingsAt(row + i);
        settings->setWmclassmatch(Rules::ExactMatch); // We want ExactMatch as default for new rules in the UI
    }
    endInsertRows();

    return true;
}

bool RuleBookModel::removeRows(int row, int count, const QModelIndex &parent)
{
    if (row < 0 || count < 1 || count > rowCount() - row || parent.isValid()) {
        return false;
    }

    beginRemoveRows(parent, row, row + count - 1);
    for (int i = 0; i < count; i++) {
        m_unknown.remove(m_ruleBook->ruleSettingsAt(row)->currentGroup());
        m_ruleBook->removeRuleSettingsAt(row);
    }
    endRemoveRows();

    return true;
}

bool RuleBookModel::moveRows(const QModelIndex &sourceParent, int sourceRow, int count,
                             const QModelIndex &destinationParent, int destinationChild)
{
    if (sourceParent != destinationParent || sourceParent != QModelIndex()) {
        return false;
    }

    const bool isMoveDown = destinationChild > sourceRow;
    // QAbstractItemModel::beginMoveRows(): when moving rows down in the same parent,
    // the rows will be placed before the destinationChild index.
    if (!beginMoveRows(sourceParent, sourceRow, sourceRow + count - 1,
                       destinationParent, isMoveDown ? destinationChild + 1 : destinationChild)) {
        return false;
    }

    for (int i = 0; i < count; i++) {
        m_ruleBook->moveRuleSettings(isMoveDown ? sourceRow : sourceRow + i, destinationChild);
    }

    endMoveRows();
    return true;
}

QString RuleBookModel::descriptionAt(int row) const
{
    Q_ASSERT(row >= 0 && row < rowCount());
    return m_ruleBook->ruleSettingsAt(row)->description();
}

RuleSettings *RuleBookModel::ruleSettingsAt(int row) const
{
    Q_ASSERT(row >= 0 && row < rowCount());
    return m_ruleBook->ruleSettingsAt(row);
}

void RuleBookModel::setDescriptionAt(int row, const QString &description)
{
    Q_ASSERT(row >= 0 && row < rowCount());
    if (description == m_ruleBook->ruleSettingsAt(row)->description()) {
        return;
    }

    m_ruleBook->ruleSettingsAt(row)->setDescription(description);

    Q_EMIT dataChanged(index(row), index(row), {});
}

void RuleBookModel::setRuleSettingsAt(int row, const RuleSettings &settings)
{
    Q_ASSERT(row >= 0 && row < rowCount());

    copySettingsTo(ruleSettingsAt(row), settings);
    const QString groupName = ruleSettingsAt(row)->currentGroup();
    const auto unknown = std::make_shared<KConfig>(QString(), KConfig::SimpleConfig);
    copyUnknownTo(unknown->group(groupName), settings);
    if (unknown->hasGroup(groupName)) {
        m_unknown[groupName] = unknown;
    }

    Q_EMIT dataChanged(index(row), index(row), {});
}

void RuleBookModel::load()
{
    beginResetModel();

    m_unknown.clear();
    m_ruleBook->load();

    endResetModel();
}

void RuleBookModel::save()
{
    for (const auto &[groupName, unknown] : m_unknown.asKeyValueRange()) {
        KConfigGroup group = m_ruleBook->sharedConfig()->group(groupName);
        unknown->group(groupName).copyTo(&group);
    }
    m_unknown.clear();
    m_ruleBook->save();
}

bool RuleBookModel::isSaveNeeded()
{
    return m_ruleBook->usrIsSaveNeeded() || !m_unknown.isEmpty();
}

void RuleBookModel::copySettingsTo(RuleSettings *dest, const RuleSettings &source)
{
    dest->setDefaults();
    const KConfigSkeletonItem::List itemList = source.items();
    for (const KConfigSkeletonItem *item : itemList) {
        dest->findItem(item->name())->setProperty(item->property());
    }
}

void RuleBookModel::copyUnknownTo(KConfigGroup to, const RuleSettings &settings) const
{
    const auto waiting = settings.sharedConfig() == m_ruleBook->sharedConfig() ? m_unknown.value(settings.currentGroup()) : nullptr;
    const KConfigGroup from = waiting ? waiting->group(settings.currentGroup()) : settings.sharedConfig()->group(settings.currentGroup());
    QMap<QString, QString> entries = from.entryMap();
    for (const KConfigSkeletonItem *item : settings.items()) {
        entries.remove(item->key());
    }
    for (const auto &[key, value] : entries.asKeyValueRange()) {
        to.writeEntry(key, value);
    }
    for (const QStringList groups = from.groupList(); const QString &inside : groups) {
        KConfigGroup group = to.group(inside);
        from.group(inside).copyTo(&group);
    }
}

} // namespace

#include "moc_rulebookmodel.cpp"
