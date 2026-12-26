/*
    SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>
    SPDX-License-Identifier: LGPL-2.0-or-later
*/
import QtQuick.Layouts
import org.kde.breeze.components
import org.kde.kirigami as Kirigami

// Sleep, switch user, and the like, on the lock screen and the login screen
ActionButton {
    id: action
    Layout.fillWidth: true
    Layout.fillHeight: true
    opacity: 1
    leftInset: 0
    rightInset: 0
    padding: Kirigami.Units.largeSpacing
    bottomPadding: padding
    horizontalPadding: Kirigami.Units.smallSpacing
    spacing: Kirigami.Units.smallSpacing
    icon.width: Kirigami.Units.iconSizes.medium
    icon.height: Kirigami.Units.iconSizes.medium
    background: Facet {
        color: action.down || action.hovered || action.activeFocus ? Rice.selected : Rice.raised
        borderColor: action.activeFocus ? Kirigami.Theme.focusColor : Rice.line
        borderWidth: action.activeFocus ? Math.max(2, Rice.border) : Rice.border
        size: Rice.sizeSmall
    }
}
