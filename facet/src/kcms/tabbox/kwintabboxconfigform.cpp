/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2020 Cyril Rossi <cyril.rossi@enioka.com>
    SPDX-FileCopyrightText: 2023 Ismael Asensio <isma.af@gmail.com>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "kwintabboxconfigform.h"
#include "kwintabboxsettings.h"
#include "shortcutsettings.h"
#include "ui_main.h"

namespace KWin
{

using namespace TabBox;

KWinTabBoxConfigForm::KWinTabBoxConfigForm(TabboxType type, TabBoxSettings *config, ShortcutSettings *shortcutsConfig, QWidget *parent)
    : QWidget(parent)
    , m_config(config)
    , m_shortcuts(shortcutsConfig)
    , ui(new Ui::KWinTabBoxConfigForm)
{
    ui->setupUi(this);

    if (QApplication::screens().count() < 2) {
        ui->filterScreens->hide();
        ui->screenFilter->hide();
    }

    connect(this, &KWinTabBoxConfigForm::configChanged, this, &KWinTabBoxConfigForm::updateDefaultIndicators);

    connect(ui->effectPreviewButton, &QPushButton::clicked, this, &KWinTabBoxConfigForm::effectPreviewClicked);

    const TabBoxConfig standard;
    m_choices = {
        {"MultiScreenMode", standard.multiScreenMode, {ui->filterScreens, ui->currentScreen, ui->otherScreens}},
        {"DesktopMode", standard.desktopMode, {ui->filterDesktops, ui->currentDesktop, ui->otherDesktops}},
        {"ActivitiesMode", standard.activitiesMode, {ui->filterActivities, ui->currentActivity, ui->otherActivities}},
        {"MinimizedMode", standard.minimizedMode, {ui->filterMinimization, ui->visibleWindows, ui->hiddenWindows}},
        {"ApplicationsMode", standard.applicationsMode, {ui->oneAppWindow}},
        {"OrderMinimizedMode", standard.orderMinimizedMode, {ui->orderMinimized}},
        {"ShowDesktopMode", standard.showDesktopMode, {ui->showDesktop}},
        {"SwitchingMode", standard.switchingMode, {ui->switchingModeCombo}},
        {"ShowScreenMode", standard.showScreenMode, {ui->showScreenCombo}},
    };
    for (const Choice &choice : std::as_const(m_choices)) {
        const auto changed = [this, choice] {
            if (KConfigSkeletonItem *item = m_config->findItem(QLatin1StringView(choice.key)); !item->isImmutable()) {
                item->setProperty(shown(choice));
            }
            Q_EMIT configChanged();
        };
        for (QWidget *widget : choice.widgets) {
            if (const auto button = qobject_cast<QAbstractButton *>(widget)) {
                connect(button, &QAbstractButton::clicked, this, changed);
            } else {
                connect(static_cast<QComboBox *>(widget), &QComboBox::activated, this, changed);
            }
        }
    }
    connect(ui->effectCombo, &QComboBox::activated, this, &KWinTabBoxConfigForm::onEffectCombo);

    auto initShortcutWidget = [this](KKeySequenceWidget *primary, KKeySequenceWidget *alternate, const QString &name) {
        primary->setCheckActionCollections({m_shortcuts->actionCollection()});
        primary->setProperty("shortcutAction", name);
        connect(primary, &KKeySequenceWidget::keySequenceChanged, this, [this, name](const QKeySequence &seq) {
            if (m_shortcuts->primaryShortcut(name) != seq) {
                m_shortcuts->setShortcuts(name, {seq, m_shortcuts->alternateShortcut(name)});
                Q_EMIT configChanged();
            }
        });

        alternate->setCheckActionCollections({m_shortcuts->actionCollection()});
        alternate->setProperty("shortcutAction", name);
        connect(alternate, &KKeySequenceWidget::keySequenceChanged, this, [this, name](const QKeySequence &seq) {
            if (m_shortcuts->alternateShortcut(name) != seq) {
                m_shortcuts->setShortcuts(name, {m_shortcuts->primaryShortcut(name), seq});
                Q_EMIT configChanged();
            }
        });
    };

    const auto name = [type](const QString &which, const QString &direction) {
        return QStringLiteral("Walk Through Windows%1%2%3").arg(which, type == TabboxType::Alternative ? QStringLiteral(" Alternative") : QString(), direction);
    };
    const QString all, current = QStringLiteral(" of Current Application"), forward, reverse = QStringLiteral(" (Reverse)");
    initShortcutWidget(ui->scAll, ui->scAllAlternate, name(all, forward));
    initShortcutWidget(ui->scAllReverse, ui->scAllReverseAlternate, name(all, reverse));
    initShortcutWidget(ui->scCurrent, ui->scCurrentAlternate, name(current, forward));
    initShortcutWidget(ui->scCurrentReverse, ui->scCurrentReverseAlternate, name(current, reverse));

    updateUiFromConfig();
}

KWinTabBoxConfigForm::~KWinTabBoxConfigForm()
{
    delete ui;
}

TabBoxSettings *KWinTabBoxConfigForm::config() const
{
    return m_config;
}

// A list is the number of its entry. A box is 0 or 1, and one with two buttons that belong to it says 1 or 2 for these.
int KWinTabBoxConfigForm::shown(const Choice &choice)
{
    if (const auto list = qobject_cast<QComboBox *>(choice.widgets.first())) {
        return list->currentIndex();
    }
    const auto isChecked = [&choice](int widget) {
        return static_cast<QAbstractButton *>(choice.widgets[widget])->isChecked();
    };
    return !isChecked(0) ? 0 : choice.widgets.size() == 1 || isChecked(1) ? 1 : 2;
}

void KWinTabBoxConfigForm::display(const Choice &choice, int number)
{
    if (const auto list = qobject_cast<QComboBox *>(choice.widgets.first())) {
        list->setCurrentIndex(number);
        return;
    }
    const bool alone = choice.widgets.size() == 1;
    for (int i = 0; i < choice.widgets.size(); ++i) {
        static_cast<QAbstractButton *>(choice.widgets[i])->setChecked(alone ? number == 1 : i == 0 ? number != 0 : number == i);
    }
}

void KWinTabBoxConfigForm::setLayoutName(const QString &layoutName)
{
    const int index = ui->effectCombo->findData(layoutName);
    if (index >= 0) {
        ui->effectCombo->setCurrentIndex(index);
    }
}

void KWinTabBoxConfigForm::setEffectComboModel(QStandardItemModel *model)
{
    // We don't want to lose the config layout when resetting the combo model
    const QString layout = m_config->layoutName();
    ui->effectCombo->setModel(model);
    setLayoutName(layout);
}

QVariant KWinTabBoxConfigForm::effectComboCurrentData(int role) const
{
    return ui->effectCombo->currentData(role);
}

void KWinTabBoxConfigForm::onEffectCombo()
{
    if (!ui->kcfg_ShowTabBox->isChecked()) {
        return;
    }

    m_config->setLayoutName(ui->effectCombo->currentData().toString());
    Q_EMIT configChanged();
}

void KWinTabBoxConfigForm::updateUiFromConfig()
{
    for (const Choice &choice : std::as_const(m_choices)) {
        display(choice, m_config->findItem(QLatin1StringView(choice.key))->property().toInt());
    }
    setLayoutName(m_config->layoutName());

    for (const auto &widget : {ui->scAll, ui->scAllReverse, ui->scCurrent, ui->scCurrentReverse}) {
        const QString actionName = widget->property("shortcutAction").toString();
        widget->setKeySequence(m_shortcuts->primaryShortcut(actionName));
    }
    for (const auto &widget : {ui->scAllAlternate, ui->scAllReverseAlternate, ui->scCurrentAlternate, ui->scCurrentReverseAlternate}) {
        const QString actionName = widget->property("shortcutAction").toString();
        widget->setKeySequence(m_shortcuts->alternateShortcut(actionName));
    }

    updateDefaultIndicators();
}

void KWinTabBoxConfigForm::setDefaultIndicatorVisible(bool show)
{
    m_showDefaultIndicator = show;
    updateDefaultIndicators();
}

void KWinTabBoxConfigForm::updateDefaultIndicators()
{
    for (const Choice &choice : std::as_const(m_choices)) {
        applyDefaultIndicator(choice.widgets, m_config->findItem(QLatin1StringView(choice.key))->property().toInt() == choice.standard);
    }
    applyDefaultIndicator({ui->effectCombo}, m_config->layoutName() == m_config->defaultLayoutNameValue());

    for (const auto &widget : {ui->scAll, ui->scAllAlternate, ui->scAllReverse, ui->scAllReverseAlternate, ui->scCurrent, ui->scCurrentAlternate, ui->scCurrentReverse, ui->scCurrentReverseAlternate}) {
        const QString actionName = widget->property("shortcutAction").toString();
        applyDefaultIndicator({widget}, m_shortcuts->isDefault(actionName));
    }
}

void KWinTabBoxConfigForm::applyDefaultIndicator(QList<QWidget *> widgets, bool isDefault)
{
    for (auto widget : widgets) {
        widget->setProperty("_kde_highlight_neutral", m_showDefaultIndicator && !isDefault);
        widget->update();
    }
}

} // namespace

#include "moc_kwintabboxconfigform.cpp"
