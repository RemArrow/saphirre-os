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
    // The last one that people could see
    property string name: ""
    readonly property bool fits: name.length > 0 && picture.status === Image.Ready && !isBusy
    readonly property bool isEmpty: false
    readonly property bool isBusy: timer.running || isWaiting
    property bool isWaiting: false

    function reply(): var { return {picture: name} }

    spacing: Kirigami.Units.smallSpacing

    Timer {
        id: timer

        interval: delay.value * 1000
        onTriggered: {
            page.isWaiting = true
            Talk.take(area.currentIndex, pointer.checked, borders.checked, page.what.folder)
        }
    }

    Connections {
        target: Talk
        function onTaken(name: string) {
            page.isWaiting = false
            page.name = name
        }
    }

    component Title: Kirigami.Heading {
        Layout.columnSpan: 2
        level: 4
        textFormat: Text.PlainText
    }

    GridLayout {
        Layout.alignment: Qt.AlignHCenter
        columns: 2
        columnSpacing: Kirigami.Units.largeSpacing

        Title { text: page.what.mode }

        QQC2.Label {
            text: page.what.area
            textFormat: Text.PlainText
        }
        QQC2.ComboBox {
            id: area

            Layout.fillWidth: true
            model: page.what.areas
            Accessible.name: page.what.area
        }

        QQC2.Label {
            text: page.what.delay
            textFormat: Text.PlainText
        }
        QQC2.SpinBox {
            id: delay

            Layout.fillWidth: true
            to: page.what.delays.length - 1
            textFromValue: value => page.what.delays[value]
            valueFromText: text => page.what.delays.indexOf(text)
            Accessible.name: page.what.delay
        }

        Title { text: page.what.content }

        QQC2.CheckBox {
            id: pointer

            Layout.columnSpan: 2
            text: page.what.pointer
            checked: true
        }
        QQC2.CheckBox {
            id: borders

            Layout.columnSpan: 2
            text: page.what.borders
            checked: true
            enabled: area.currentIndex === 2
        }
    }

    QQC2.Button {
        Layout.alignment: Qt.AlignHCenter
        text: page.what.take
        icon.name: "camera-photo-symbolic"
        enabled: !page.isBusy
        onClicked: timer.start()
    }

    Image {
        id: picture

        Layout.fillWidth: true
        Layout.preferredHeight: Kirigami.Units.gridUnit * 12
        source: page.name ? "file://" + page.what.folder + "/" + page.name : ""
        sourceSize: Qt.size(width * Screen.devicePixelRatio, height * Screen.devicePixelRatio)
        fillMode: Image.PreserveAspectFit
        asynchronous: true
    }
}
