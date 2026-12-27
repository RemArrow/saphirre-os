// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

Rectangle {
    id: root
    property bool locked: false
    SystemPalette { id: palette }
    color: palette.window
    Column {
        visible: root.locked
        anchors.centerIn: parent
        width: Math.min(root.width, 360)
        spacing: 12
        Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            text: kscreenlocker_userName
            color: palette.windowText
        }
        Text {
            id: message
            width: parent.width
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            color: palette.windowText
        }
        Rectangle {
            width: parent.width
            height: field.implicitHeight + 24
            color: palette.base
            border.color: palette.highlight
            TextInput {
                id: field
                anchors.fill: parent
                anchors.margins: 12
                color: palette.text
                clip: true
                focus: true
                echoMode: TextInput.Password
                onAccepted: {
                    // Somebody without a password.
                    if (authenticator.unlocked) Qt.quit()
                    authenticator.startAuthenticating()
                    authenticator.respond(text)
                    clear()
                }
                Keys.onEscapePressed: clear()
            }
        }
    }
    Connections {
        target: authenticator
        function onFailed(kind) {
            if (kind !== 0) return
            field.clear()
            message.text = authenticator.errorMessage || i18nd("kscreenlocker_greet", "Unlocking failed")
            authenticator.startAuthenticating()
        }
        function onPromptChanged() { if (authenticator.prompt) message.text = authenticator.prompt }
        function onPromptForSecretChanged() { if (!message.text) message.text = authenticator.promptForSecret }
        function onInfoMessageChanged() { message.text = authenticator.infoMessage }
        function onErrorMessageChanged() { message.text = authenticator.errorMessage }
        function onSucceeded() { if (authenticator.hadPrompt) Qt.quit() }
    }
}
