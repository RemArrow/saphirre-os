// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: page

    required property var what
    readonly property bool fits: true
    readonly property bool isEmpty: false

    function reply(): var { return {} }

    Image {
        id: picture

        Layout.fillWidth: true
        Layout.preferredHeight: Kirigami.Units.gridUnit * 12
        // Nothing comes from the network, or somebody there would know about the question.
        source: page.what.is_here ? page.what.address : ""
        sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        visible: status === Image.Ready || status === Image.Loading
    }

    QQC2.Label {
        Layout.fillWidth: true
        text: page.what.address
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WrapAnywhere
        elide: Text.ElideRight
        maximumLineCount: 6
        visible: !picture.visible
    }
}
