// SPDX-FileCopyrightText: 2009 Ivo Anjo <knuckles@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.Space

Kirigami.AbstractApplicationWindow {
    id: root

    title: Settings.title()
    width: Kirigami.Units.gridUnit * 30
    height: column.implicitHeight + buttons.implicitHeight + Kirigami.Units.gridUnit * 2
    minimumWidth: Kirigami.Units.gridUnit * 20
    minimumHeight: height
    visible: true

    function showValues(builtIn: bool): void {
        warn.checked = Settings.enabled(builtIn)
        least.value = Settings.number("minimumSpace", builtIn)
        percent.value = Settings.number("minimumSpacePercentage", builtIn)
    }

    Component.onCompleted: showValues(false)

    Shortcut {
        sequences: [StandardKey.Cancel]
        onActivated: root.close()
    }

    ColumnLayout {
        id: column
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            margins: Kirigami.Units.largeSpacing
        }
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            id: problem
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            text: "~/.config/freespacenotifierrc"
        }

        Kirigami.FormLayout {
            Layout.fillWidth: true

            QQC2.CheckBox {
                id: warn
                focus: true
                text: Settings.words("Enable low disk space warning")
            }

            QQC2.SpinBox {
                id: least
                Kirigami.FormData.label: Settings.words("Warn when free space is below:")
                enabled: warn.checked
                editable: true
                from: 1
                to: 100000
                stepSize: 100
                textFromValue: value => value + Settings.words(" MiB")
                valueFromText: text => parseInt(text.replace(/\D/g, "")) || value
                validator: null
            }

            QQC2.SpinBox {
                id: percent
                Kirigami.FormData.label: Settings.words("And when free space is under:")
                enabled: warn.checked
                editable: true
                from: 1
                to: 30
                textFromValue: value => value + Settings.words("%")
                valueFromText: text => parseInt(text.replace(/\D/g, "")) || value
                validator: null
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            opacity: 0.8
            text: Settings.words("The system will notify you if the free space drops below the specified MiB and the specified percentage of available space.")
        }
    }

    footer: QQC2.DialogButtonBox {
        id: buttons
        standardButtons: QQC2.DialogButtonBox.RestoreDefaults | QQC2.DialogButtonBox.Ok | QQC2.DialogButtonBox.Cancel
        onReset: root.showValues(true)
        onRejected: root.close()
        onAccepted: {
            if (Settings.save(warn.checked, least.value, percent.value)) {
                root.close()
            } else {
                problem.visible = true
            }
        }
    }
}
