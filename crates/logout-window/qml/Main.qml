// SPDX-FileCopyrightText: 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2007 Urs Wolfer <uwolfer@kde.org>
// SPDX-FileCopyrightText: 2016 Martin Graesslin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: MIT AND GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
import Saphirre.Logout

QtObject {
    id: root

    readonly property var screens: Application.screens
    property list<Window> windows

    /// What the themes' signals mean
    readonly property var wishes: ({
        logoutRequested: "logout",
        haltRequested: "logoutAndShutdown",
        haltUpdateRequested: "logoutAndShutdown",
        rebootRequested: "logoutAndReboot",
        rebootRequested2: "logoutAndReboot",
        rebootUpdateRequested: "logoutAndReboot",
        lockScreenRequested: "lock",
        cancelRequested: ""
    })

    function finish(wish: string): void {
        if (wish) {
            Talk.want(wish);
        }
        Qt.quit();
    }

    function listen(theme: Item): void {
        for (const name in wishes) {
            theme[name]?.connect(() => finish(wishes[name]));
        }
        // With the numbers of an old library
        theme.suspendRequested?.connect(how => finish(how === 4 ? "hibernate" : "suspend"));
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
    }

    readonly property Component page: Component {
        Window {
            id: window

            required property string place

            color: "transparent"
            flags: Qt.FramelessWindowHint
            visible: true

            LayerShell.Window.layer: LayerShell.Window.LayerOverlay
            LayerShell.Window.exclusionZone: -1
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

            Component.onCompleted: {
                Talk.blur(window);
                requestActivate();
            }

            Loader {
                property int attempt: 0

                anchors.fill: parent
                focus: true
                source: Talk.script(attempt)
                onLoaded: root.listen(item)
                onStatusChanged: {
                    if (status === Loader.Error) {
                        if (Talk.script(attempt + 1).toString()) {
                            attempt++;
                        } else {
                            Qt.quit();
                        }
                    }
                }
            }
        }
    }

    // Somebody who can't press a key here can't get out either.
    readonly property Timer patience: Timer {
        interval: 3000
        running: true
        onTriggered: {
            console.warn("nobody gave us the keyboard");
            Qt.quit();
        }
    }

    readonly property Connections state: Connections {
        target: Application

        function onStateChanged(): void {
            if (Application.state === Qt.ApplicationActive) {
                root.patience.stop();
            } else if (Application.state === Qt.ApplicationInactive) {
                Qt.quit();
            }
        }
    }

    onScreensChanged: cover()
    Component.onCompleted: cover()
}
