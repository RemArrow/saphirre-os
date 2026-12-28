/*
    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "buttonsmodel.h"
#include "facet/decorationpage.h"

namespace KDecoration3
{

namespace Preview
{

ButtonsModel::ButtonsModel(const QList<DecorationButtonType> &buttons, QObject *parent)
    : QAbstractListModel(parent)
    , m_buttons(buttons)
{
}

// All that there are
ButtonsModel::ButtonsModel(QObject *parent)
    : QAbstractListModel(parent)
{
    KWin::Facet::Choice button;
    for (int number = 0; KWin::Facet::facet_decorationpage_button(number, &button); ++number) {
        m_buttons.append(DecorationButtonType(button.value));
    }
}

ButtonsModel::~ButtonsModel() = default;

int ButtonsModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid()) {
        return 0;
    }
    return m_buttons.count();
}

static QString buttonToName(DecorationButtonType type)
{
    KWin::Facet::Choice button;
    for (int number = 0; KWin::Facet::facet_decorationpage_button(number, &button); ++number) {
        if (button.value == int(type)) {
            return button.name.localized().toString();
        }
    }
    return QString();
}

QVariant ButtonsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= m_buttons.count() || index.column() != 0) {
        return QVariant();
    }
    switch (role) {
    case Qt::DisplayRole:
        return buttonToName(m_buttons.at(index.row()));
    case Qt::UserRole:
        return QVariant::fromValue(int(m_buttons.at(index.row())));
    }
    return QVariant();
}

QHash<int, QByteArray> ButtonsModel::roleNames() const
{
    QHash<int, QByteArray> roles;
    roles.insert(Qt::DisplayRole, QByteArrayLiteral("display"));
    roles.insert(Qt::UserRole, QByteArrayLiteral("button"));
    return roles;
}

void ButtonsModel::remove(int row)
{
    if (row < 0 || row >= m_buttons.count()) {
        return;
    }
    beginRemoveRows(QModelIndex(), row, row);
    m_buttons.removeAt(row);
    endRemoveRows();
}

void ButtonsModel::down(int index)
{
    move(index, index + 1);
}

void ButtonsModel::up(int index)
{
    move(index, index - 1);
}

void ButtonsModel::add(DecorationButtonType type)
{
    add(m_buttons.count(), int(type));
}

void ButtonsModel::add(int index, int type)
{
    if (index < 0 || index > m_buttons.count()) {
        return;
    }
    beginInsertRows(QModelIndex(), index, index);
    m_buttons.insert(index, KDecoration3::DecorationButtonType(type));
    endInsertRows();
}

void ButtonsModel::move(int sourceIndex, int targetIndex)
{
    targetIndex = std::max(0, targetIndex);
    if (sourceIndex == targetIndex || sourceIndex < 0 || sourceIndex >= m_buttons.count() || targetIndex >= m_buttons.count()) {
        return;
    }
    // Qt wants to know before which row it goes, and on the way down the row itself still counts.
    beginMoveRows(QModelIndex(), sourceIndex, sourceIndex, QModelIndex(), targetIndex > sourceIndex ? targetIndex + 1 : targetIndex);
    m_buttons.move(sourceIndex, targetIndex);
    endMoveRows();
}

void ButtonsModel::clear()
{
    beginResetModel();
    m_buttons.clear();
    endResetModel();
}

void ButtonsModel::replace(const QList<DecorationButtonType> &buttons)
{
    if (buttons.isEmpty()) {
        return;
    }

    beginResetModel();
    m_buttons = buttons;
    endResetModel();
}

}
}

#include "moc_buttonsmodel.cpp"
