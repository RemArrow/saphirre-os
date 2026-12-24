// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PC3
import Saphirre.Desktop

// One search result. The first one is bigger: it is what Enter starts.
Item {
    id: hit

    required property var model
    required property int index
    property var source
    property bool current: false
    property bool pinned: false
    readonly property bool best: index === 0
    signal started
    signal menuWanted
    signal pointed

    implicitHeight: row.implicitHeight + Kirigami.Units.largeSpacing * (best ? 2 : 1)
    Accessible.role: Accessible.ListItem
    Accessible.name: `${title.text}, ${kind.text}`
    Accessible.onPressAction: started()

    Facet {
        anchors { fill: parent; bottomMargin: hit.best ? Kirigami.Units.smallSpacing : 1 }
        size: hit.best ? Rice.size : Rice.sizeSmall
        color: hit.current ? Rice.selected : hit.best ? Rice.raised : Qt.alpha(Rice.raised, 0)
        borderWidth: hit.current ? Math.max(1, Rice.border) : 0
        borderColor: Rice.focusColor
    }
    RowLayout {
        id: row
        anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Kirigami.Units.largeSpacing }
        spacing: Kirigami.Units.largeSpacing
        Kirigami.Icon {
            implicitWidth: hit.best ? Kirigami.Units.iconSizes.large : Kirigami.Units.iconSizes.smallMedium
            implicitHeight: implicitWidth
            source: hit.model.decoration ?? ""
            animated: false
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            PC3.Label {
                id: title
                Layout.fillWidth: true
                text: hit.model.display ?? ""
                textFormat: hit.model.isMultilineText ? Text.StyledText : Text.PlainText
                elide: Text.ElideRight
                font.pointSize: Kirigami.Theme.defaultFont.pointSize * (hit.best ? 1.25 : 1)
            }
            PC3.Label {
                Layout.fillWidth: true
                visible: hit.best && text !== "" && text !== title.text
                text: hit.model.description ?? ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
                color: Rice.muted
            }
        }
        PC3.Label {
            id: kind
            text: hit.model.group ?? ""
            textFormat: Text.PlainText
            color: Rice.muted
            font: Kirigami.Theme.smallFont
        }
    }
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPositionChanged: hit.pointed()
        onClicked: event => event.button === Qt.RightButton ? hit.menuWanted() : hit.started()
    }
}
