/*
    SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>

    SPDX-License-Identifier: LGPL-2.0-or-later
*/

import QtQuick

import QtQuick.Layouts
import Saphirre.Desktop

import org.kde.plasma.components as PlasmaComponents3
import org.kde.plasma.extras as PlasmaExtras
import org.kde.kirigami as Kirigami
import org.kde.kscreenlocker as ScreenLocker
import org.kde.plasma.workspace.dbus as DBus

import org.kde.breeze.components

SignInCard {
    id: sessionManager
    showsClock: config.alwaysShowClock

    property alias passwordInputVisible: passwordLayout.visible
    readonly property alias mainPasswordBox: passwordBox
    property bool lockScreenUiVisible: false
    property alias showPassword: passwordBox.showPassword

    //the y position that should be ensured visible when the on screen keyboard is visible
    property int visibleBoundary: mapFromItem(loginButton, 0, 0).y
    onHeightChanged: visibleBoundary = mapFromItem(loginButton, 0, 0).y + loginButton.height + Kirigami.Units.smallSpacing
    /*
     * Login has been requested with the following username and password
     * If username field is visible, it will be taken from that, otherwise from the "name" property of the currentIndex
     */
    // KDE only notices that there is no reader if fprintd says so within a moment. It takes longer to start, and then
    // people without a reader, or without a finger that it knows, were told to use it.
    property bool knowsFinger: false
    function askForFinger() {
        const ask = (path, iface, member, args, then) => DBus.SystemBus.asyncCall({
            service: "net.reactivated.Fprint", path, iface: `net.reactivated.Fprint.${iface}`, member, arguments: args, signature: args.length ? "(s)" : "",
        }, reply => then(reply.value), () => {});
        ask("/net/reactivated/Fprint/Manager", "Manager", "GetDefaultDevice", [], reader =>
            ask(String(reader), "Device", "ListEnrolledFingers", [new DBus.string("")], fingers => knowsFinger = fingers.length > 0));
    }
    Component.onCompleted: askForFinger()

    signal passwordResult(string password)
    signal wakeRequested()

    /// The Space or Enter that woke up the hidden screen, as long as it repeats
    property int wakingKey: 0

    onUserSelected: {
        const nextControl = (passwordBox.visible ? passwordBox : loginButton);
        // Don't startLogin() here, because the signal is connected to the
        // Escape key as well, for which it wouldn't make sense to trigger
        // login. Using TabFocusReason, so that the loginButton gets the
        // visual highlight.
        nextControl.forceActiveFocus(Qt.TabFocusReason);
    }

    function startLogin() {
        const password = passwordBox.text

        // This is partly because it looks nicer, but more importantly it
        // works round a Qt bug that can trigger if the app is closed with a
        // TextField focused.
        //
        // See https://bugreports.qt.io/browse/QTBUG-55460
        loginButton.forceActiveFocus();
        passwordBox.showPassword = false;
        passwordResult(password);
    }

    /// Not in the pause after a wrong password: that has its answer, and nobody may skip the pause by typing.
    readonly property bool canTakeBack: PasswordSync.isChecking && !authenticator.inPasswordDelay

    /// Somebody changes the password while PAM still thinks about it, so it must not open the screen any more.
    function takeBack() {
        PasswordSync.isChecking = false;
        authenticator.cancel();
        authenticator.startAuthenticating();
    }

    /// Is it the first letter of a new password, while PAM still thinks about the last one? After Enter the button has the keyboard,
    /// or a field on another screen, with the old letters in it.
    function startsOver(event): bool {
        const isLetter = event.text.length === 1 && event.text > " " && event.text !== "\x7f" && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier));
        if (!isLetter || !canTakeBack) {
            return false;
        }
        takeBack();
        passwordBox.forceActiveFocus();
        PasswordSync.password = event.text;
        return true;
    }

    RowLayout {
        id: passwordLayout
        // Leave room for the Plasma line edit’s outer focus ring.
        spacing: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing
        Layout.leftMargin: LayoutMirroring.enabled ? 0 : Kirigami.Units.largeSpacing
        Layout.rightMargin: LayoutMirroring.enabled ? Kirigami.Units.largeSpacing : 0
        Layout.topMargin: Kirigami.Units.smallSpacing
        Layout.bottomMargin: Kirigami.Units.smallSpacing
        Layout.fillWidth: true

        PlasmaExtras.PasswordField {
            id: passwordBox
            font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
            Layout.fillWidth: true
            Layout.minimumHeight: Kirigami.Units.gridUnit * 2.5
            text: PasswordSync.password

            placeholderText: i18ndc("plasma_shell_org.kde.plasma.desktop", "@info:placeholder in text field", "Password")
            focus: true

            // In Qt this is implicitly active based on focus rather than visibility
            // in any other application having a focussed invisible object would be weird
            // but here we are using to wake out of screensaver mode
            // We need to explicitly disable cursor flashing to avoid unnecessary renders
            cursorVisible: visible

            // The field keeps the letters to itself. Without a mouse over this screen, nobody else would show the card.
            onTextEdited: {
                // An input method can send a space without a key. Like the key, it only wakes a hidden screen.
                if (text === " " && !sessionManager.lockScreenUiVisible) {
                    passwordBox.text = "";
                    passwordBox.text = Qt.binding(() => PasswordSync.password);
                }
                sessionManager.wakeRequested();
                if (sessionManager.canTakeBack) {
                    sessionManager.takeBack();
                }
            }

            onAccepted: {
                // Enter alone only wakes it up. Letters can be there from another screen.
                if (sessionManager.lockScreenUiVisible || text) {
                    sessionManager.startLogin();
                }
            }

            //if empty and left or right is pressed change selection in user switch
            //this cannot be in keys.onLeftPressed as then it doesn't reach the password box
            Keys.onPressed: event => {
                // A space that wakes up the hidden lock screen shouldn't become the first character of the password, and an Enter
                // that does so shouldn't try an empty one. Nor may they when somebody holds them a moment too long.
                if (!event.isAutoRepeat) {
                    const wakes = event.key === Qt.Key_Space && (!text || PasswordSync.isChecking)
                        || (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) && !text;
                    sessionManager.wakingKey = wakes && !sessionManager.lockScreenUiVisible ? event.key : 0;
                }
                if (event.key === sessionManager.wakingKey) {
                    sessionManager.wakeRequested();
                    event.accepted = true
                    return
                }
                if (sessionManager.startsOver(event)) {
                    sessionManager.wakeRequested();
                    event.accepted = true
                }
                if (event.key === Qt.Key_Left && !text) {
                    sessionManager.userList.decrementCurrentIndex();
                    event.accepted = true
                }
                if (event.key === Qt.Key_Right && !text) {
                    sessionManager.userList.incrementCurrentIndex();
                    event.accepted = true
                }
            }

            Connections {
                target: root
                function onClearPassword() {
                    passwordBox.forceActiveFocus()
                    passwordBox.text = "";
                    passwordBox.text = Qt.binding(() => PasswordSync.password);
                }
                function onNotificationRepeated() {
                    sessionManager.playHighlightAnimation();
                }
            }
        }
        Binding {
            target: PasswordSync
            property: "password"
            value: passwordBox.text
        }

        GoButton {
            id: loginButton
            Accessible.name: i18ndc("plasma_shell_org.kde.plasma.desktop", "@action:button accessible only", "Unlock")
            Layout.preferredHeight: passwordBox.height
            // Enter on a button of a hidden screen only wakes it up, too.
            onClicked: sessionManager.lockScreenUiVisible ? sessionManager.startLogin() : sessionManager.wakeRequested()
        }
    }

    component FailableLabel : PlasmaComponents3.Label {
        id: _failableLabel
        required property int kind
        required property string label

        visible: (authenticator.authenticatorTypes & kind) && (kind !== ScreenLocker.Authenticator.Fingerprint || sessionManager.knowsFinger)
        text: label
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        Layout.fillWidth: true

        RejectPasswordAnimation {
            id: _rejectAnimation
            target: _failableLabel
            onFinished: _timer.restart()
        }

        Connections {
            target: authenticator
            function onNoninteractiveError(kind, authenticator) {
                if (kind & _failableLabel.kind) {
                    _failableLabel.text = Qt.binding(() => authenticator.errorMessage)
                    _rejectAnimation.start()
                }
            }
        }
        Timer {
            id: _timer
            interval: Kirigami.Units.humanMoment
            onTriggered: {
                _failableLabel.text = Qt.binding(() => _failableLabel.label)
            }
        }
    }

    FailableLabel {
        kind: ScreenLocker.Authenticator.Fingerprint
        label: i18ndc("plasma_shell_org.kde.plasma.desktop", "@info:usagetip", "(or scan your fingerprint on the reader)")
    }
    FailableLabel {
        kind: ScreenLocker.Authenticator.Smartcard
        label: i18ndc("plasma_shell_org.kde.plasma.desktop", "@info:usagetip", "(or scan your smartcard)")
    }
}
