// SPDX-FileCopyrightText: 2014 Martin Klapetek <mklapetek@kde.org>
// SPDX-FileCopyrightText: 2016 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2017 Daniel Vrátil <dvratil@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-2.0-or-later AND GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Window
import org.kde.config as KConfig
import org.kde.kcmutils as KCMUtils
import org.kde.kirigami as Kirigami
import org.kde.ksvg as KSvg
import org.kde.layershell as LayerShell
import org.kde.plasma.components as PlasmaComponents
import Saphirre.Screens

Window {
    id: window

    readonly property list<var> choices: [
        { wish: "external", icon: "osd-shutd-laptop", label: i18nd("kscreen_common", "Only use external screen") },
        { wish: "builtIn", icon: "osd-shutd-screen", label: i18nd("kscreen_common", "Only use built-in screen") },
        { wish: "mirror", icon: "osd-duplicate", label: i18nd("kscreen_common", "Mirror screens") },
        { wish: "left", icon: "osd-sbs-left", label: i18nd("kscreen_common", "Extend to left of built-in screen") },
        { wish: "right", icon: "osd-sbs-sright", label: i18nd("kscreen_common", "Extend to right of built-in screen") },
        { wish: "", icon: "dialog-cancel", label: i18nd("kscreen_common", "Leave unchanged") }
    ]
    readonly property string settings: "kcm_kscreen"
    /// How many screens there are. With one, there isn't much to choose.
    property int count: 0
    property int current: -1

    function isPossible(index: int): bool {
        return index === choices.length ? configure.visible : count > 1 || !choices[index]?.wish;
    }

    /// The next one that is possible. Holding a key ends at the last one.
    function move(step: int, wraps: bool): void {
        // The button for the settings is in a row of its own.
        if (current >= choices.length) {
            return;
        }
        for (let i = current + step; wraps || (i >= 0 && i < choices.length); i += step) {
            i = (i + choices.length) % choices.length;
            if (isPossible(i)) {
                current = i;
                return;
            }
        }
    }

    function choose(wish: string): void {
        visible = false;
        limit.stop();
        Talk.choose(wish);
    }

    function openSettings(): void {
        KCMUtils.KCMLauncher.openSystemSettings(settings);
        choose("");
    }

    color: "transparent"
    flags: Qt.FramelessWindowHint
    width: panel.implicitWidth
    height: panel.implicitHeight
    title: i18nd("kscreen_common", "Switch Display")

    LayerShell.Window.scope: "on-screen-display"
    LayerShell.Window.layer: LayerShell.Window.LayerOverlay
    LayerShell.Window.anchors: LayerShell.Window.AnchorNone
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityOnDemand

    Component.onCompleted: Talk.begin()
    onClosing: Qt.quit()

    Connections {
        target: Talk

        function onFound(count: int, place: string): void {
            const isNew = window.count !== count;
            window.count = count;
            if (!window.visible && limit.running === false && !window.wasShown) {
                window.wasShown = true;
                window.screen = Application.screens.find(s => s.name === place) ?? Application.screens[0];
                window.visible = true;
                window.requestActivate();
                limit.start();
            }
            if (isNew) {
                window.current = window.choices.findIndex((_, i) => window.isPossible(i));
            }
        }

        function onAgain(): void {
            limit.restart();
            window.move(1, true);
        }

        function onOver(): void {
            Qt.quit();
        }
    }

    property bool wasShown: false

    Timer {
        id: limit
        interval: 60000
        onTriggered: Qt.quit()
    }

    component Choice: PlasmaComponents.Button {
        required property int index
        readonly property bool isCurrent: index === window.current

        display: PlasmaComponents.Button.IconOnly
        enabled: window.isPossible(index)
        checked: isCurrent
        onIsCurrentChanged: {
            if (isCurrent) {
                forceActiveFocus();
            }
        }
        onHoveredChanged: {
            if (hovered) {
                window.current = index;
            }
        }
        onActiveFocusChanged: {
            if (activeFocus) {
                window.current = index;
            }
        }
        // Clicking doesn't change what is chosen.
        onToggled: checked = Qt.binding(() => isCurrent)
    }

    Control {
        id: panel

        anchors.fill: parent
        focus: true
        leftPadding: shadow.margins.left + frame.margins.left
        rightPadding: shadow.margins.right + frame.margins.right
        topPadding: shadow.margins.top + frame.margins.top
        bottomPadding: shadow.margins.bottom + frame.margins.bottom

        Keys.onPressed: event => {
            const last = window.choices.length;
            switch (event.key) {
            case Qt.Key_Return:
            case Qt.Key_Enter:
                if (window.current === last) {
                    window.openSettings();
                } else if (window.current >= 0) {
                    window.choose(window.choices[window.current].wish);
                }
                break;
            case Qt.Key_Left:
                window.move(-1, !event.isAutoRepeat);
                break;
            case Qt.Key_Right:
                window.move(1, !event.isAutoRepeat);
                break;
            case Qt.Key_Up:
                if (window.current === last) {
                    window.current = last - 1;
                }
                break;
            case Qt.Key_Down:
                if (window.isPossible(last)) {
                    window.current = last;
                }
                break;
            case Qt.Key_Escape:
                window.choose("");
                break;
            default:
                return;
            }
            event.accepted = true;
        }

        contentItem: ColumnLayout {
            RowLayout {
                Repeater {
                    model: window.choices
                    delegate: Choice {
                        id: choice
                        required property var modelData

                        text: modelData.label
                        icon.name: modelData.icon
                        icon.height: Kirigami.Units.gridUnit * 8
                        icon.width: Kirigami.Units.gridUnit * 8
                        onClicked: window.choose(choice.modelData.wish)
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Math.floor(Kirigami.Units.smallSpacing / 2)
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Heading {
                    Layout.fillWidth: true
                    // In the middle of the panel
                    Layout.leftMargin: configure.visible ? configure.width + parent.spacing : 0
                    text: window.current === window.choices.length ? configure.text : window.choices[window.current]?.label ?? ""
                    horizontalAlignment: Text.AlignHCenter
                    maximumLineCount: 2
                    wrapMode: Text.WordWrap
                }

                Choice {
                    id: configure
                    index: window.choices.length
                    text: i18ndc("kscreen_osd", "@info:tooltip", "Configure displays in more detail")
                    icon.name: "configure"
                    visible: KConfig.KAuthorized.authorizeControlModule(window.settings)
                    onClicked: window.openSettings()
                }
            }
        }

        background: KSvg.FrameSvgItem {
            id: shadow
            imagePath: "dialogs/background"
            prefix: "shadow"

            KSvg.FrameSvgItem {
                id: frame
                anchors.fill: parent
                anchors.leftMargin: shadow.margins.left
                anchors.rightMargin: shadow.margins.right
                anchors.topMargin: shadow.margins.top
                anchors.bottomMargin: shadow.margins.bottom
                imagePath: "solid/dialogs/background"
            }
        }
    }
}
