/*
    SPDX-FileCopyrightText: 2016 Marco Martin <mart@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

import QtQuick
import QtQuick.Layouts

import org.kde.kirigami as Kirigami

import org.kde.breeze.components
import Saphirre.Desktop
import "timer.js" as AutoTriggerTimer

ActionButton {
    id: button
    Layout.fillWidth: true
    Layout.fillHeight: true

    leftInset: 0
    rightInset: 0
    padding: Kirigami.Units.largeSpacing
    bottomPadding: padding
    horizontalPadding: Kirigami.Units.smallSpacing
    icon.width: Kirigami.Units.iconSizes.large
    icon.height: Kirigami.Units.iconSizes.large
    font.underline: false // See https://phabricator.kde.org/D9452
    opacity: 1

    background: Facet {
        color: button.down || button.activeFocus || button.hovered ? Rice.selected : Rice.raised
        borderColor: button.activeFocus ? Kirigami.Theme.focusColor : Rice.line
        borderWidth: button.activeFocus ? Math.max(2, Rice.border) : Rice.border
        size: Rice.sizeSmall
    }

    Keys.onPressed: (event) => {
        AutoTriggerTimer.cancelAutoTrigger();
        event.accepted = false;
    }
}
