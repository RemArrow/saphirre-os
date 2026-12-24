// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PC3
import org.kde.plasma.private.kicker as Kicker
import Saphirre.Desktop

// One app in the grid.
Item {
    id: tile

    required property var model
    required property int index
    property var source
    property bool pinned: false
    signal started
    signal menuWanted

    Accessible.role: Accessible.Button
    Accessible.name: name.text
    Accessible.description: model.description ?? ""
    Accessible.onPressAction: started()

    Facet {
        anchors { fill: parent; margins: 3 }
        size: Rice.size
        readonly property bool chosen: tile.GridView.isCurrentItem && tile.GridView.view.activeFocus
        color: mouse.pressed || chosen ? Rice.selected : mouse.containsMouse ? Rice.raised : Qt.alpha(Rice.raised, 0)
        borderWidth: chosen ? Math.max(1, Rice.border) : 0
        borderColor: Rice.focusColor
        Behavior on color { ColorAnimation { duration: Rice.fast } }
    }
    Kirigami.Icon {
        id: icon
        anchors { horizontalCenter: parent.horizontalCenter; top: parent.top; topMargin: Math.round(parent.height * 0.16) }
        width: Kirigami.Units.iconSizes.large
        height: width
        source: tile.model.decoration ?? ""
        animated: false
    }
    PC3.Label {
        id: name
        anchors { left: parent.left; right: parent.right; top: icon.bottom; margins: Kirigami.Units.smallSpacing + 3 }
        text: tile.model.display ?? ""
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
        lineHeight: 0.95
    }
    // A small gem marks apps that were just installed.
    Rectangle {
        anchors { left: icon.right; bottom: icon.top; margins: -4 }
        visible: tile.model.isNewlyInstalled ?? false
        width: 7; height: 7; rotation: 45
        color: Rice.focusColor
    }

    Kicker.DragHelper { id: drag; dragIconSize: Kirigami.Units.iconSizes.large }
    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        property point from
        onPressed: event => from = Qt.point(event.x, event.y)
        onClicked: event => event.button === Qt.RightButton ? tile.menuWanted() : tile.started()
        onPressAndHold: event => {
            if (event.source !== Qt.MouseEventNotSynthesized) {
                tile.menuWanted();
            }
        }
        onPositionChanged: event => {
            if ((pressedButtons & Qt.LeftButton) && tile.model.url && drag.isDrag(from.x, from.y, event.x, event.y)) {
                drag.startDrag(tile, tile.model.url, tile.model.decoration);
            }
        }
    }
    PC3.ToolTip {
        text: tile.model.description ?? ""
        visible: mouse.containsMouse && (name.truncated || text !== "") && text !== name.text
        delay: Kirigami.Units.toolTipDelay
    }
}
