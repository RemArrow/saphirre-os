/*
    SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>
    SPDX-License-Identifier: LGPL-2.0-or-later
*/
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents

// The button next to a password
PlasmaComponents.Button {
    id: go
    Layout.preferredWidth: text ? -1 : Layout.preferredHeight
    icon.name: text ? "" : LayoutMirroring.enabled ? "go-previous" : "go-next"
    icon.color: down ? Kirigami.Theme.textColor : Rice.accentText
    background: Facet {
        color: go.down ? Rice.selected : Rice.accent
        borderColor: go.activeFocus ? Kirigami.Theme.focusColor : Rice.line
        borderWidth: go.activeFocus ? Math.max(2, Rice.border) : Rice.border
        size: Rice.sizeSmall
    }
    // A key that is held down doesn't try again and again.
    Keys.onEnterPressed: event => { if (!event.isAutoRepeat) clicked() }
    Keys.onReturnPressed: event => { if (!event.isAutoRepeat) clicked() }
}
