// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.Portal

ColumnLayout {
    id: page

    required property var what
    readonly property bool fits: !what.can_rename || name.text.trim().length > 0
    readonly property bool isEmpty: false
    readonly property string icon: picker.item?.name ?? ""

    function reply(): var { return {name: name.text, icon: icon && Talk.icon(icon, 512)} }

    spacing: Kirigami.Units.largeSpacing

    Item {
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Kirigami.Units.iconSizes.enormous
        implicitHeight: Kirigami.Units.iconSizes.enormous

        Image {
            anchors.fill: parent
            source: page.what.picture
            sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
            fillMode: Image.PreserveAspectFit
            visible: !page.icon
        }

        Kirigami.Icon {
            anchors.fill: parent
            source: page.icon
            visible: page.icon.length > 0
        }
    }

    Kirigami.Heading {
        Layout.fillWidth: true
        level: 3
        text: name.text
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        elide: Text.ElideRight
        maximumLineCount: 3
        visible: !change.checked
    }

    RowLayout {
        visible: change.checked

        QQC2.Label {
            text: page.what.label
            textFormat: Text.PlainText
            visible: page.what.can_rename
        }

        QQC2.TextField {
            id: name

            Layout.fillWidth: true
            maximumLength: 0x7fffffff
            text: page.what.name
            Accessible.name: page.what.label
            visible: page.what.can_rename
        }

        Loader {
            id: picker

            Layout.alignment: Qt.AlignHCenter
            active: page.what.can_change_icon
            source: "PickIcon.qml"
            visible: active
            onLoaded: item.label = page.what.change
        }
    }

    // Not as a link: whoever asks would know that somebody has clicked on it.
    QQC2.Label {
        Layout.fillWidth: true
        text: page.what.address
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WrapAnywhere
        elide: Text.ElideRight
        maximumLineCount: 4
        color: Kirigami.Theme.disabledTextColor
        visible: text.length > 0
    }

    QQC2.Button {
        id: change

        Layout.alignment: Qt.AlignHCenter
        icon.name: "document-edit"
        text: page.what.change
        checkable: true
        visible: page.what.can_rename || page.what.can_change_icon
        onToggled: if (checked && page.what.can_rename) {
            name.forceActiveFocus()
            name.selectAll()
        }
    }
}
