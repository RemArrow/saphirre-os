/*
    Based on Breeze's UserList.
    SPDX-FileCopyrightText: 2014 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.0-or-later
*/
pragma ComponentBehavior: Bound

import QtQuick
import org.kde.breeze.components
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents

// Everybody who can be chosen, with their pictures and names. The chosen one is in the middle.
ListView {
    id: list

    readonly property string selectedUser: currentItem?.model.name ?? ""
    readonly property bool isChoice: count > 1
    /// Three fit into the card. It must not depend on the width: while that is 0, the list would choose nobody.
    readonly property int place: Kirigami.Units.gridUnit * 7
    readonly property real face: Kirigami.Units.gridUnit * (isChoice ? 5.5 : 7)
    signal userSelected()

    orientation: ListView.Horizontal
    // Without any height, it would choose nobody.
    implicitHeight: Math.max(face, contentItem.childrenRect.height)
    highlightRangeMode: ListView.StrictlyEnforceRange
    preferredHighlightBegin: (width - place) / 2
    preferredHighlightEnd: preferredHighlightBegin + place
    highlightMoveDuration: Rice.slow
    interactive: isChoice
    activeFocusOnTab: isChoice

    Keys.onReturnPressed: userSelected()
    Keys.onEnterPressed: userSelected()
    Keys.onEscapePressed: userSelected()

    delegate: Item {
        id: person

        required property int index
        required property var model
        readonly property bool isChosen: ListView.isCurrentItem
        // On the lock screen, a session can also belong to a text console, or to nobody.
        readonly property bool isSession: (model.vtNumber ?? -1) >= 0
        readonly property string where: !isSession || !model.session ? ""
            : model.isTty ? i18ndc("plasma_lookandfeel_org.kde.lookandfeel", "User logged in on console number", "TTY %1", model.vtNumber)
            : model.displayNumber ? i18ndc("plasma_lookandfeel_org.kde.lookandfeel", "User logged in on console (X display number)", "on TTY %1 (Display %2)", model.vtNumber, model.displayNumber)
            : ""

        width: list.place
        implicitHeight: name.y + name.height

        Accessible.role: Accessible.ListItem
        Accessible.name: name.text
        Accessible.selected: isChosen

        UserDelegate {
            id: picture
            width: parent.width
            height: faceSize
            faceSize: list.face
            avatarPath: person.model.icon || ""
            iconSource: person.model.iconName || "user-identity"
            isCurrent: person.isChosen
            onClicked: {
                list.currentIndex = person.index;
                list.userSelected();
            }
        }

        PlasmaComponents.Label {
            id: name
            anchors.top: picture.bottom
            anchors.topMargin: Kirigami.Units.largeSpacing
            anchors.horizontalCenter: picture.horizontalCenter
            width: list.isChoice ? parent.width : list.width
            leftPadding: Kirigami.Units.smallSpacing
            rightPadding: leftPadding
            text: [
                person.isSession && !person.model.session
                    ? i18ndc("plasma_lookandfeel_org.kde.lookandfeel", "Nobody logged in on that session", "Unused")
                    : person.model.realName || person.model.name,
                person.where
            ].filter(t => t).join("\n")
            textFormat: Text.PlainText
            font.pointSize: Kirigami.Theme.defaultFont.pointSize + (list.isChoice ? person.isChosen ? 1 : 0 : 6)
            font.bold: list.isChoice && person.isChosen
            color: person.isChosen ? Kirigami.Theme.textColor : Rice.muted
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: person.where ? 3 : 2
            elide: Text.ElideRight
        }
    }
}
