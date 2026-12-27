// SPDX-FileCopyrightText: 2014 Marco Martin <mart@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later

import QtQuick
import org.kde.layershell as LayerShell
import org.kde.plasma.core as PlasmaCore
import Saphirre.Runner

PlasmaCore.Window {
    id: window

    readonly property bool floating: Talk.floating
    readonly property int distance: floating ? Math.floor(Screen.height / 3) : 0
    property bool waitsForSelection: false

    function open(screen: string): void {
        Talk.place(window, screen);
        if (!visible) {
            visible = true;
            requestActivate();
        }
    }

    /// The compositor only says what is selected once we have the keyboard.
    function searchSelection(): void {
        waitsForSelection = !active;
        if (active) {
            search.singleRunner = "";
            search.query = Talk.selection();
        }
    }

    // Only screen readers use it.
    title: i18n("KRunner")
    width: Math.min(Math.floor(search.implicitWidth) + leftPadding + rightPadding, Screen.width)
    height: Math.min(Math.floor(search.implicitHeight) + topPadding + bottomPadding, Screen.height - distance)
    borders: Qt.LeftEdge | Qt.RightEdge | Qt.BottomEdge | (floating ? Qt.TopEdge : 0)
    mainItem: RunCommand {
        id: search
        runnerWindow: window
    }

    LayerShell.Window.scope: "krunner"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop
    LayerShell.Window.margins.top: distance
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityOnDemand
    LayerShell.Window.wantsToBeOnActiveScreen: !floating

    onFloatingChanged: Talk.slide(window, !floating)
    onActiveChanged: {
        if (active && waitsForSelection) {
            searchSelection();
        } else if (!active && !Talk.pinned) {
            visible = false;
        }
    }
    onVisibleChanged: {
        if (!visible) {
            waitsForSelection = false;
        }
    }
    Component.onCompleted: {
        Talk.slide(window, !floating);
        Talk.begin();
    }

    Connections {
        target: Talk

        function onOpen(screen: string): void {
            window.open(screen);
        }

        function onClose(): void {
            window.visible = false;
        }

        function onToggle(screen: string): void {
            if (window.visible) {
                window.visible = false;
            } else {
                window.open(screen);
            }
        }

        function onSearch(runner: string, term: string): void {
            search.singleRunner = runner;
            search.query = term;
        }

        function onSearchSelection(): void {
            window.searchSelection();
        }
    }
}
