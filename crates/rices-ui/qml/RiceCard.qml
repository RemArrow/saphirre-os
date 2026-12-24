import QtQuick
import QtQuick.Layouts
import Saphirre.Desktop

FocusScope {
    id: card
    required property var modelData
    readonly property bool broken: !!modelData.error
    signal chosen
    signal action(name: string)

    implicitHeight: picture.height + details.implicitHeight + 28
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: modelData.name + (modelData.current ? ", " + qsTr("in use") : "")
    Accessible.description: modelData.error ?? modelData.description
    Accessible.onPressAction: chosen()
    Keys.onReturnPressed: chosen()
    Keys.onEnterPressed: chosen()
    Keys.onSpacePressed: chosen()

    Facet {
        id: plate
        anchors.fill: parent
        color: mouse.containsMouse ? Rice.raised : Rice.surface
        borderWidth: card.modelData.current || card.activeFocus ? Math.max(2, Rice.border) : Math.max(1, Rice.border)
        borderColor: card.activeFocus ? Rice.focusColor : card.modelData.current ? Rice.accent : Rice.line
        Behavior on color { ColorAnimation { duration: Rice.fast } }
    }
    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: card.broken ? Qt.ArrowCursor : Qt.PointingHandCursor
        onClicked: card.chosen()
    }

    Loader {
        id: picture
        x: 10; y: 10
        width: parent.width - 20
        height: Math.round(width * 9 / 16)
        active: !card.broken
        sourceComponent: Miniature { rice: card.modelData }
    }
    Text {
        anchors.fill: picture
        anchors.margins: 8
        visible: card.broken
        text: card.modelData.error ?? ""
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        elide: Text.ElideRight
        verticalAlignment: Text.AlignVCenter
        font: Application.font
        color: Rice.danger
    }

    ColumnLayout {
        id: details
        anchors { left: parent.left; right: parent.right; top: picture.bottom; margins: 12; topMargin: 10 }
        spacing: 2
        RowLayout {
            Layout.fillWidth: true
            Text {
                Layout.fillWidth: true
                text: card.modelData.name
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.family: Application.font.family
                font.pointSize: Application.font.pointSize * 1.15
                font.weight: Font.DemiBold
                color: Rice.text
            }
            Facet {
                visible: card.modelData.current ?? false
                size: Rice.sizeSmall
                color: Rice.accent
                implicitWidth: tag.implicitWidth + 16
                implicitHeight: tag.implicitHeight + 6
                Text { id: tag; anchors.centerIn: parent; text: qsTr("In use"); color: Rice.accentText; font.family: Application.font.family; font.pointSize: Application.font.pointSize * 0.85 }
            }
        }
        Text {
            Layout.fillWidth: true
            text: card.broken ? qsTr("Can't be used yet") : card.modelData.description || (card.modelData.author ? qsTr("By %1").arg(card.modelData.author) : qsTr("Made by you"))
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            font: Application.font
            color: Rice.muted
        }
        Flow {
            Layout.fillWidth: true
            Layout.topMargin: 6
            visible: card.modelData.own
            spacing: 6
            component Small: GemButton { padding: 5; leftPadding: 10; rightPadding: 10 }
            Small { text: qsTr("Edit"); visible: !!card.modelData.file; onClicked: card.action("edit") }
            Small { text: qsTr("Share"); visible: !card.broken; onClicked: card.action("export") }
            Small { text: qsTr("Delete"); danger: true; visible: !card.modelData.current; onClicked: card.action("remove") }
        }
    }
}
