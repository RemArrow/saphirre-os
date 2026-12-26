// SPDX-FileCopyrightText: 2010 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
import Saphirre.Splash

QtObject {
    id: root

    readonly property var screens: Application.screens
    property list<Window> windows

    /// One window for each screen. Those that are there stay, so that their pictures don't begin again.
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
            flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
            visible: true

            LayerShell.Window.scope: "splash"
            LayerShell.Window.layer: LayerShell.Window.LayerOverlay
            LayerShell.Window.exclusionZone: -1
            LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityExclusive

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.BlankCursor
                acceptedButtons: Stage.test ? Qt.AllButtons : Qt.NoButton
                onPressed: Qt.quit()
            }

            Loader {
                property int attempt: 0

                anchors.fill: parent
                source: Stage.script(attempt)
                onLoaded: {
                    if ("stage" in item) {
                        item.stage = Qt.binding(() => Stage.now);
                    }
                }
                onStatusChanged: {
                    if (status !== Loader.Error) {
                        return;
                    }
                    if (Stage.test || !Stage.script(attempt + 1).toString()) {
                        Qt.exit(1);
                    } else {
                        attempt++;
                    }
                }
            }
        }
    }

    readonly property Timer steps: Timer {
        interval: 2000
        repeat: true
        running: Stage.test
        onTriggered: Stage.next()
    }

    /// Whatever happens, people have to see their desktop.
    readonly property Timer end: Timer {
        interval: 30000
        running: true
        onTriggered: Qt.quit()
    }

    readonly property Connections stage: Connections {
        target: Stage

        function onNowChanged(): void {
            if (Stage.now === 6) {
                Qt.quit();
            }
        }
    }

    onScreensChanged: cover()
    Component.onCompleted: {
        cover();
        Stage.begin();
    }
}
