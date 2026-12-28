// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

// Lets somebody draw an area, on all screens at once. The compositor goes on telling the window where it began about the
// pointer, also when that is on another screen.
Item {
    id: picker

    // What to do, and how: before and while somebody draws
    required property var help
    required property string title
    property bool isOpen: false
    property bool isReached: false
    property bool isDrawing: false
    property point from: Qt.point(0, 0)
    property point to: Qt.point(0, 0)
    readonly property rect area: Qt.rect(Math.round(Math.min(from.x, to.x)), Math.round(Math.min(from.y, to.y)), Math.round(Math.abs(to.x - from.x)), Math.round(Math.abs(to.y - from.y)))
    readonly property bool hasArea: area.width > 0 && area.height > 0

    signal picked(area: rect)
    signal aborted()

    function clear() {
        isDrawing = false
        from = to = Qt.point(0, 0)
    }

    function leave() {
        if (isOpen) {
            isOpen = isReached = false
            clear()
            aborted()
        }
    }

    // None of this belongs into the recording, so it's gone before the answer.
    function finish() {
        const chosen = area
        isOpen = isReached = false
        picked(chosen)
    }

    // Somebody goes to another window. At first, it can take a while until the compositor comes to these.
    Timer {
        interval: picker.isReached ? 500 : 5000
        running: picker.isOpen && Application.state !== Qt.ApplicationActive
        onTriggered: picker.leave()
    }

    Instantiator {
        model: picker.isOpen ? Application.screens : []

        Window {
            id: window

            required property var modelData
            readonly property rect area: Qt.rect(picker.area.x - modelData.virtualX, picker.area.y - modelData.virtualY, picker.area.width, picker.area.height)

            function place(mouse: var): point { return Qt.point(modelData.virtualX + mouse.x, modelData.virtualY + mouse.y) }

            title: picker.title
            screen: modelData
            // Without a place, it would go to the screen with the pointer.
            x: modelData.virtualX
            y: modelData.virtualY
            width: modelData.width
            height: modelData.height
            transientParent: null
            flags: Qt.Window | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint | Qt.ExpandedClientAreaHint
            color: "transparent"
            visibility: Window.FullScreen
            onActiveChanged: if (active) picker.isReached = true

            MouseArea {
                anchors.fill: parent
                // An area can also begin on the words in the middle, which would keep the pointer for themselves.
                z: 1
                focus: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.CrossCursor
                onPressed: mouse => {
                    picker.clear()
                    if (mouse.button === Qt.LeftButton) {
                        picker.from = picker.to = window.place(mouse)
                        picker.isDrawing = true
                    }
                }
                onPositionChanged: mouse => { if (picker.isDrawing) picker.to = window.place(mouse) }
                onReleased: mouse => {
                    if (mouse.button === Qt.LeftButton && picker.isDrawing) {
                        picker.to = window.place(mouse)
                        picker.isDrawing = false
                        if (picker.hasArea) {
                            picker.finish()
                        }
                    }
                }
                // Another window has come to the front meanwhile.
                onCanceled: picker.clear()
                Keys.onEscapePressed: picker.leave()
            }

            // Dark around the area
            Repeater {
                model: picker.hasArea ? [
                    Qt.rect(0, 0, window.width, window.area.y),
                    Qt.rect(0, window.area.y, window.area.x, window.area.height),
                    Qt.rect(window.area.x + window.area.width, window.area.y, window.width - window.area.x - window.area.width, window.area.height),
                    Qt.rect(0, window.area.y + window.area.height, window.width, window.height - window.area.y - window.area.height),
                ] : [Qt.rect(0, 0, window.width, window.height)]

                Rectangle {
                    required property rect modelData

                    x: modelData.x
                    y: modelData.y
                    width: Math.max(modelData.width, 0)
                    height: Math.max(modelData.height, 0)
                    color: "black"
                    opacity: 0.5
                }
            }

            Rectangle {
                x: window.area.x - border.width
                y: window.area.y - border.width
                width: window.area.width + 2 * border.width
                height: window.area.height + 2 * border.width
                color: "transparent"
                border.color: Kirigami.Theme.highlightColor
                border.width: 1
                visible: picker.hasArea

                QQC2.Label {
                    anchors.centerIn: parent
                    padding: Kirigami.Units.smallSpacing
                    text: picker.area.width + " × " + picker.area.height
                    textFormat: Text.PlainText
                    visible: implicitWidth < parent.width && implicitHeight < parent.height
                    background: Rectangle {
                        radius: Kirigami.Units.cornerRadius
                        color: Kirigami.Theme.backgroundColor
                    }
                }
            }

            QQC2.Pane {
                anchors {
                    horizontalCenter: parent.horizontalCenter
                    verticalCenter: picker.isDrawing ? undefined : parent.verticalCenter
                    bottom: picker.isDrawing ? parent.bottom : undefined
                }

                contentItem: GridLayout {
                    columns: 2
                    columnSpacing: Kirigami.Units.largeSpacing

                    Repeater {
                        model: [].concat(...picker.help[picker.isDrawing ? 1 : 0])

                        QQC2.Label {
                            required property string modelData
                            required property int index

                            Layout.alignment: index % 2 ? Qt.AlignLeft : Qt.AlignRight
                            text: modelData
                            textFormat: Text.PlainText
                        }
                    }
                }
            }
        }
    }
}
