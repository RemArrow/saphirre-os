pragma ComponentBehavior: Bound

import QtQuick
import org.kde.kirigami as Kirigami

Rectangle {
    id: root
    color: "@BASE@"
    property int stage

    Image {
        id: gem
        anchors.centerIn: parent
        source: "file:///usr/share/icons/hicolor/scalable/apps/saphirre.svg"
        readonly property int edge: Math.round(Math.min(root.height / 5, root.width / 4, 192))
        sourceSize: Qt.size(edge, edge)
    }

    Row {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: gem.bottom
        anchors.topMargin: gem.height / 3
        spacing: 10
        opacity: root.stage >= 5 ? 0 : 1
        Behavior on opacity { NumberAnimation { duration: Kirigami.Units.longDuration } }

        Repeater {
            model: 5
            Rectangle {
                required property int index
                width: 7
                height: 7
                rotation: 45
                color: index < root.stage ? "@FOCUS@" : "@LINE@"
                Behavior on color { ColorAnimation { duration: Kirigami.Units.shortDuration } }
            }
        }
    }
}
