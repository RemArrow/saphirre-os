/*
    SPDX-FileCopyrightText: 2020 Ismael Asensio <isma.af@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include "rulebooksettings.h"
#include "rulesettings.h"

#include <KConfigGroup>
#include <QAbstractListModel>

#include <memory>

namespace KWin
{

class RuleBookModel : public QAbstractListModel
{
    Q_OBJECT

public:
    enum {
        DescriptionRole = Qt::DisplayRole,
        EnabledRole = Qt::UserRole,
    };

    explicit RuleBookModel(QObject *parent = nullptr);
    ~RuleBookModel();

    QHash<int, QByteArray> roleNames() const override;
    int rowCount(const QModelIndex &parent = QModelIndex()) const override;
    QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override;
    bool setData(const QModelIndex &index, const QVariant &value, int role) override;

    bool insertRows(int row, int count, const QModelIndex &parent = QModelIndex()) override;
    bool removeRows(int row, int count, const QModelIndex &parent = QModelIndex()) override;
    bool moveRows(const QModelIndex &sourceParent, int sourceRow, int count,
                  const QModelIndex &destinationParent, int destinationChild) override;

    QString descriptionAt(int row) const;
    void setDescriptionAt(int row, const QString &description);

    RuleSettings *ruleSettingsAt(int row) const;
    void setRuleSettingsAt(int row, const RuleSettings &settings);

    void load();
    void save();
    bool isSaveNeeded();

    // Helper function to copy RuleSettings properties
    static void copySettingsTo(RuleSettings *dest, const RuleSettings &source);
    // What a rule has in the file that isn't known here, for example from a newer version: entries, and groups inside of its own
    void copyUnknownTo(KConfigGroup to, const RuleSettings &settings) const;

private:
    RuleBookSettings *m_ruleBook;
    // For the groups of rules that are copies of others. They get them when the rest is saved, too.
    QHash<QString, std::shared_ptr<KConfig>> m_unknown;
};

} // namespace
