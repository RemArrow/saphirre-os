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
    readonly property bool fits: true
    readonly property bool isEmpty: false

    function reply(): var { return {icon: what.picture ? "" : Talk.icon("user", 128)} }

    spacing: Kirigami.Units.smallSpacing

    Kirigami.ShadowedImage {
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Kirigami.Units.iconSizes.enormous
        implicitHeight: Kirigami.Units.iconSizes.enormous
        radius: width / 2
        color: "transparent"
        source: page.what.picture
        sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        fillMode: Image.PreserveAspectCrop
        visible: page.what.picture.length > 0
    }

    Kirigami.Icon {
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Kirigami.Units.iconSizes.enormous
        implicitHeight: Kirigami.Units.iconSizes.enormous
        source: "user"
        visible: page.what.picture.length === 0
    }

    Kirigami.Heading {
        Layout.fillWidth: true
        level: 2
        text: page.what.name
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        visible: text.length > 0
    }

    QQC2.Label {
        Layout.fillWidth: true
        text: page.what.login
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        color: Kirigami.Theme.disabledTextColor
    }
}
