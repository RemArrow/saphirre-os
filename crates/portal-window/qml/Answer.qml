// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Controls as QQC2

// Yes or no. A key only presses a button that somebody has gone to, and means yes only if the window had the keyboard before.
QQC2.Button {
    id: button

    required property bool means
    required property string word
    property bool isSettled: true

    signal said()

    text: word.replace(/&/g, "&&")
    onClicked: said()
    Keys.onPressed: event => {
        const isEnter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
        const isEarly = means && (!isSettled || event.isAutoRepeat)
        event.accepted = isEnter || (isEarly && event.key === Qt.Key_Space)
        if (isEnter && !isEarly) {
            said()
        }
    }
}
