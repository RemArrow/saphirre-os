pragma ComponentBehavior: Bound

import QtQuick
import Saphirre.Desktop

// A small drawing of the desktop a rice makes.
Item {
    id: mini
    // An entry of the engine's list, or something with the same colors, corner, size, panels and wallpaper.
    required property var rice
    readonly property var c: rice.colors
    readonly property real scale_: width / 640
    readonly property real cut: rice.size * scale_ * 1.4
    readonly property real thin: Math.max(1, (rice.border ?? 1) * scale_)

    clip: true
    Accessible.ignored: true

    Rectangle { anchors.fill: parent; color: mini.c.base }
    Image {
        anchors.fill: parent
        source: mini.rice.wallpaper ? "file://" + mini.rice.wallpaper.split("/").map(encodeURIComponent).join("/") : ""
        sourceSize: Qt.size(640, 0)
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
    }

    component Piece: Facet {
        corner: mini.rice.corner
        size: mini.cut
        borderWidth: mini.thin
        borderColor: mini.c.line
    }
    component Line: Rectangle {
        height: Math.max(2, 7 * mini.scale_)
        radius: height / 2
    }

    // A window
    Piece {
        x: parent.width * 0.27; y: parent.height * 0.2
        width: parent.width * 0.5; height: parent.height * 0.52
        color: mini.c.base
        Piece {
            width: parent.width; height: 34 * mini.scale_
            color: mini.c.raised
            cuts: Facet.TopLeft | Facet.TopRight
            Line { anchors.centerIn: parent; width: parent.width * 0.25; color: mini.c.text }
            Row {
                anchors { right: parent.right; rightMargin: 12 * mini.scale_; verticalCenter: parent.verticalCenter }
                spacing: 7 * mini.scale_
                Repeater { model: 3; Rectangle { width: 8 * mini.scale_; height: width; color: mini.c.muted } }
            }
        }
        Rectangle {
            x: mini.thin; y: 34 * mini.scale_
            width: parent.width * 0.27; height: parent.height - y - mini.cut
            color: mini.c.surface
            Column {
                x: 12 * mini.scale_; y: x
                spacing: 12 * mini.scale_
                Repeater { model: 4; Line { required property int index; width: (52 - index * 7) * mini.scale_; color: index ? mini.c.muted : mini.c.focus } }
            }
        }
        Column {
            x: parent.width * 0.33; y: 54 * mini.scale_
            spacing: 13 * mini.scale_
            Line { width: 130 * mini.scale_; color: mini.c.text }
            Line { width: 170 * mini.scale_; color: mini.c.muted }
            Line { width: 145 * mini.scale_; color: mini.c.muted }
            Piece {
                width: 84 * mini.scale_; height: 28 * mini.scale_
                size: mini.cut / 2; color: mini.c.accent; borderWidth: 0
                Line { anchors.centerIn: parent; width: parent.width * 0.5; color: mini.c.accentText }
            }
        }
    }

    Repeater {
        model: mini.rice.panels
        Piece {
            id: panel
            required property var modelData
            readonly property bool upright: modelData.edge === "left" || modelData.edge === "right"
            readonly property real thick: Math.max(6, modelData.size * mini.scale_ * 0.75)
            readonly property real gap: modelData.floating ? 8 * mini.scale_ : 0
            readonly property real along: (upright ? mini.height : mini.width) * (modelData.fit ? 0.46 : 1) - 2 * gap
            readonly property real start: modelData.align === "left" ? gap : modelData.align === "right" ? (upright ? mini.height : mini.width) - along - gap : ((upright ? mini.height : mini.width) - along) / 2

            width: upright ? thick : along
            height: upright ? along : thick
            x: upright ? (modelData.edge === "left" ? gap : mini.width - thick - gap) : start
            y: upright ? start : (modelData.edge === "top" ? gap : mini.height - thick - gap)
            color: mini.c.surface
            cuts: modelData.floating ? Facet.All : Facet.None

            Piece {
                size: mini.cut / 2; borderWidth: 0
                color: mini.c.accent
                x: panel.thick * 0.2; y: x
                width: panel.thick * 0.6; height: width
            }
            Grid {
                anchors.centerIn: parent
                flow: panel.upright ? Grid.TopToBottom : Grid.LeftToRight
                rows: panel.upright ? 4 : 1
                columns: panel.upright ? 1 : 4
                spacing: panel.thick * 0.35
                Repeater {
                    model: 4
                    Piece {
                        required property int index
                        width: panel.thick * 0.5; height: width
                        size: mini.cut / 3; borderWidth: 0
                        color: index === 1 ? mini.c.focus : mini.c.muted
                    }
                }
            }
        }
    }
}
