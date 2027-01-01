// SPDX-FileCopyrightText: 2025 Oliver Beard <olib141@outlook.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
import Saphirre.Login

// All screens show the same. The card is only on the one where somebody is.
QtObject {
    id: root

    readonly property var facts: JSON.parse(Talk.facts)
    readonly property var screens: Application.screens
    property list<Window> windows

    /// The window with the card
    property Window active: null
    property int user: facts.first
    property bool isTyping: !facts.isList
    property string typed: facts.typed
    property string password
    property bool showsPassword: false
    property int session: 0
    property string message
    /// Waiting for an answer
    property bool isBusy: false
    property bool isDone: false
    property bool isChoosing: false

    readonly property string name: isTyping ? typed : facts.users[user]?.name ?? ""
    readonly property bool needsPassword: isTyping || (facts.users[user]?.needsPassword ?? true)

    signal shaken()

    function find(file: string): int { return facts.sessions.findIndex(s => s.name === file); }

    /// Everybody has the session of their last time. The settings only decide for those who are new.
    onNameChanged: session = Math.max(0, [facts.lastSessions[name], facts.session].map(s => find(s ?? "")).find(i => i >= 0) ?? 0)
    onUserChanged: forget()
    onIsTypingChanged: forget()

    /// Neither belongs to somebody else.
    function forget(): void {
        password = "";
        message = "";
    }

    function wake(window: Window): void {
        if (active !== window) {
            active = window;
            window.requestActivate();
        }
        rest.restart();
    }

    function sleep(): void {
        active = null;
        password = "";
        showsPassword = false;
    }

    function enter(): void {
        const chosen = facts.sessions[session];
        if (isBusy || isDone || !name || !chosen) {
            return;
        }
        fade.stop();
        message = "";
        showsPassword = false;
        isBusy = true;
        Talk.enter(name, password, chosen.name, chosen.isX11);
    }

    readonly property Connections answers: Connections {
        target: Talk

        function onRefused(): void {
            root.isBusy = false;
            root.password = "";
            root.message = i18nd("plasma_login", "Login Failed");
            root.shaken();
            fade.restart();
        }

        // Before the answer, it's what to do next, like touching a key. After it, it's the reason, and that stays.
        function onSays(text: string): void {
            if (fade.running) {
                fade.stop();
                root.message = text;
            } else {
                root.message = root.message && root.message !== text ? `${root.message}\n${text}` : text;
            }
            root.active = root.active ?? root.windows[0];
        }

        function onWelcome(): void {
            root.isBusy = false;
            root.isDone = true;
            root.password = "";
        }
    }

    readonly property Timer fade: Timer {
        interval: 4000
        onTriggered: root.message = ""
    }

    // Then there is only the wallpaper with the clock.
    readonly property Timer rest: Timer {
        interval: 60000
        running: root.active && !root.password && !root.isBusy && !root.isChoosing
        onTriggered: root.sleep()
    }

    // Nobody looks at the clock any more. Escape and the mouse only turn the screens on again and don't come here, so it goes on.
    readonly property Timer dark: Timer {
        interval: 5 * 60000
        running: !root.active && !root.isDone
        repeat: true
        onTriggered: Talk.darken()
    }

    /// One window for each screen. Those that are there stay.
    function cover(): void {
        const names = screens.filter(s => s.width > 0).map(s => s.name);
        windows.filter(w => !names.includes(w.place)).forEach(w => w.destroy());
        windows = windows.filter(w => names.includes(w.place));
        for (const screen of screens) {
            if (screen.width > 0 && !windows.some(w => w.place === screen.name)) {
                windows.push(page.createObject(null, { place: screen.name, screen: screen, width: screen.width, height: screen.height }));
            }
        }
        if (!windows.includes(active)) {
            active = windows[0] ?? null;
        }
    }

    readonly property Component page: Component {
        Window {
            id: window

            required property string place

            color: "black"
            flags: Qt.FramelessWindowHint
            visible: true

            LayerShell.Window.scope: "plasma-login-greeter"
            LayerShell.Window.layer: LayerShell.Window.LayerTop
            LayerShell.Window.exclusionZone: -1
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

            Page {
                anchors.fill: parent
                login: root
                focus: true
            }
        }
    }

    onScreensChanged: cover()
    Component.onCompleted: {
        cover();
        Talk.begin();
    }
}
