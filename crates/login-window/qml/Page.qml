// SPDX-FileCopyrightText: 2014 Aleix Pol Gonzalez <aleixpol@blue-systems.com>
// SPDX-FileCopyrightText: 2016 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2025 Oliver Beard <olib141@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Window
import org.kde.breeze.components
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.private.keyboardindicator as KeyboardIndicator
import org.kde.plasma.workspace.keyboardlayout as Keyboards
import org.kde.plasma.workspace.loginlockscreen as LoginLockScreen
import Saphirre.Desktop
import Saphirre.Login

// One screen of the login. It looks like the lock screen, and has the same parts.
FocusScope {
    id: page

    /// What all screens share
    required property var login
    readonly property bool isActive: login.active === Window.window && !login.isDone
    /// Somebody has typed the first letter of their name.
    property bool hasBegun: false
    /// The key that woke the card, as long as it is down. It does nothing else: no space in a field, no login, no other user.
    property int wakingKey: 0

    function isStillWaking(event): bool {
        if (!event.isAutoRepeat) {
            wakingKey = 0;
        }
        return event.isAutoRepeat && event.key === wakingKey;
    }

    Kirigami.Theme.inherit: false
    Kirigami.Theme.colorSet: Kirigami.Theme.Window
    LayoutMirroring.enabled: Application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    // Whoever starts to type doesn't have to wake it up first.
    Keys.onPressed: event => {
        const isLetter = event.text.length === 1 && event.text > " " && event.text !== "\x7f";
        if (isActive || login.isDone) {
            return;
        }
        login.wake(Window.window);
        wakingKey = isLetter ? 0 : event.key;
        if (isLetter && login.isTyping && !login.typed) {
            login.typed = event.text;
            hasBegun = true;
        } else if (isLetter && login.needsPassword) {
            login.password += event.text;
        }
        event.accepted = true;
    }
    Keys.onEscapePressed: {
        Keyboards.KWinVirtualKeyboard.active = false;
        login.sleep();
    }

    KeyboardIndicator.KeyState {
        id: capsLock
        key: Qt.Key_CapsLock
    }

    Item {
        id: paper
        anchors.fill: parent
        Component.onCompleted: Talk.paper(paper)
    }

    MouseArea {
        id: mouse

        /// Where the mouse was when the card went away. Then one comes without anybody touching it.
        property var last: null

        anchors.fill: parent
        hoverEnabled: true
        cursorShape: page.isActive ? Qt.ArrowCursor : Qt.BlankCursor
        onPressed: page.login.wake(page.Window.window)
        onPositionChanged: event => {
            last = last ?? Qt.point(event.x, event.y);
            if (Math.abs(event.x - last.x) + Math.abs(event.y - last.y) > 5) {
                page.login.wake(page.Window.window);
            }
        }
        Connections {
            target: page
            function onIsActiveChanged(): void { mouse.last = null; }
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Rice.base
        opacity: page.isActive ? 0.6 : 0
        Behavior on opacity { NumberAnimation { duration: Rice.slow } }
    }

    Facet {
        anchors.centerIn: parent
        width: clock.implicitWidth + Kirigami.Units.gridUnit * 4
        height: clock.implicitHeight + Kirigami.Units.gridUnit * 2
        scale: Math.min(1, parent.width * 0.9 / width, parent.height * 0.9 / height)
        visible: page.login.facts.hasClock && !page.isActive && !page.login.isDone
        color: Rice.surface
        borderColor: Rice.line
        borderWidth: Rice.border
        size: Rice.size

        Clock {
            id: clock
            anchors.centerIn: parent
        }
    }

    RejectPasswordAnimation {
        id: shake
        target: card
    }

    Connections {
        target: page.login

        function onShaken(): void {
            if (page.isActive) {
                shake.start();
                password.forceActiveFocus();
            }
        }
    }

    SignInCard {
        id: card

        function begin(): void {
            const next = nameField.visible && (!nameField.text || hasBegun) ? nameField : password.visible ? password : go;
            next.forceActiveFocus();
        }

        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
        }
        // The keyboard on the screen needs the lower half.
        height: Keyboards.KWinVirtualKeyboard.visible ? parent.height * 0.55 : bar.y - Kirigami.Units.largeSpacing
        opacity: page.isActive ? 1 : 0
        visible: opacity > 0
        enabled: page.isActive && !page.login.isBusy
        focus: true
        showsClock: page.login.facts.hasClock
        showsUsers: !page.login.isTyping
        onVisibleChanged: if (visible) begin()
        onEnabledChanged: if (enabled) begin()
        onUserSelected: begin()
        Behavior on opacity { NumberAnimation { duration: Rice.fast } }

        notificationMessage: [capsLock.locked ? i18nd("plasma_login", "Caps Lock is on") : "", page.login.message].filter(t => t).join(" • ")

        userListModel: ListModel {
            Component.onCompleted: {
                page.login.facts.users.forEach(u => append(u));
                card.userList.currentIndex = Qt.binding(() => page.login.user);
            }
        }
        Connections {
            target: card.userList
            // With the mouse, or with a finger
            function onCurrentIndexChanged(): void {
                const now = card.userList.currentIndex;
                if (page.isActive && now >= 0 && now !== page.login.user) {
                    page.login.user = now;
                    card.userList.currentIndex = Qt.binding(() => page.login.user);
                }
            }
        }

        PlasmaComponents.TextField {
            id: nameField
            Layout.fillWidth: true
            Layout.minimumHeight: Kirigami.Units.gridUnit * 2.5
            visible: page.login.isTyping
            placeholderText: i18nd("plasma_login", "Username")
            text: page.login.typed
            inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
            onTextEdited: page.login.typed = text
            Keys.onPressed: event => event.accepted = page.isStillWaking(event)
            onAccepted: {
                page.hasBegun = false;
                card.begin();
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: Kirigami.Units.smallSpacing
            Layout.bottomMargin: Kirigami.Units.smallSpacing
            // Room for the ring around what has the focus
            spacing: Kirigami.Units.largeSpacing + Kirigami.Units.smallSpacing

            PlasmaExtras.PasswordField {
                id: password
                Layout.fillWidth: true
                Layout.minimumHeight: Kirigami.Units.gridUnit * 2.5
                font.pointSize: Kirigami.Theme.defaultFont.pointSize + 1
                visible: page.login.needsPassword
                placeholderText: i18nd("plasma_login", "Password")
                text: page.login.password
                showPassword: page.login.showsPassword
                onTextEdited: page.login.password = text
                onShowPasswordChanged: page.login.showsPassword = showPassword
                onAccepted: page.login.enter()
                Keys.onPressed: event => {
                    if (page.isStillWaking(event)) {
                        event.accepted = true;
                        return;
                    }
                    const step = event.key === Qt.Key_Left ? -1 : event.key === Qt.Key_Right ? 1 : 0;
                    if (step && !text && !page.login.isTyping) {
                        const next = page.login.user + (page.LayoutMirroring.enabled ? -step : step);
                        page.login.user = Math.max(0, Math.min(page.login.facts.users.length - 1, next));
                        event.accepted = true;
                    }
                }
            }

            GoButton {
                id: go
                Accessible.name: i18nd("plasma_login", "Log In")
                Layout.fillWidth: !password.visible
                Layout.preferredHeight: Math.max(password.implicitHeight, Kirigami.Units.gridUnit * 2.5)
                text: password.visible ? "" : i18nd("plasma_login", "Log In")
                onClicked: page.login.enter()
            }
        }

        PlasmaComponents.ComboBox {
            id: sessions
            Layout.fillWidth: true
            visible: count > 1
            flat: true
            model: page.login.facts.sessions.map(s => s.title)
            currentIndex: page.login.session
            displayText: i18nd("plasma_login", "Desktop Session: %1", currentText)
            onActivated: index => {
                page.login.session = index;
                currentIndex = Qt.binding(() => page.login.session);
            }
            Binding {
                target: page.login
                property: "isChoosing"
                value: true
                when: sessions.popup.visible
            }
        }

        actionItems: [
            ActionTile {
                icon.name: "system-suspend"
                text: i18ndc("plasma_login", "Suspend to RAM", "Sleep")
                visible: page.login.facts.can.Suspend
                onClicked: Talk.want("Suspend")
            },
            ActionTile {
                icon.name: "system-suspend-hibernate"
                text: i18ndc("plasma_login", "Suspend to disk", "Hibernate")
                visible: page.login.facts.can.Hibernate
                onClicked: Talk.want("Hibernate")
            },
            ActionTile {
                icon.name: "system-reboot"
                text: i18nd("plasma_login", "Restart")
                visible: page.login.facts.can.Reboot
                onClicked: Talk.want("Reboot")
            },
            ActionTile {
                icon.name: "system-shutdown"
                text: i18nd("plasma_login", "Shut Down")
                visible: page.login.facts.can.PowerOff
                onClicked: Talk.want("PowerOff")
            },
            ActionTile {
                icon.name: page.login.isTyping ? "system-users" : "system-user-prompt"
                text: page.login.isTyping ? i18nd("plasma_login", "List Users") : i18ndc("plasma_login", "For switching to a username and password prompt", "Other…")
                visible: page.login.facts.isList
                onClicked: {
                    page.login.isTyping = !page.login.isTyping;
                    card.begin();
                }
            }
        ]
    }

    LoginLockScreen.Footer {
        id: bar
        opacity: card.opacity
        visible: opacity > 0
        // Otherwise the keys of the keyboard on the screen go nowhere.
        onOskActivated: card.begin()
    }
}
