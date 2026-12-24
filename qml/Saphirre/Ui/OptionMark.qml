import QtQuick

Item {
    id: mark
    required property bool checked
    property bool radio: false
    property bool partial: false
    implicitWidth: 22
    implicitHeight: 22
    readonly property color borderColor: !enabled ? Theme.line : checked || partial ? Theme.accent : Theme.muted
    readonly property color fill: checked || partial ? (enabled ? Theme.accent : Theme.raised) : Theme.base
    CutPanel {
        anchors.fill: parent
        visible: !mark.radio
        color: mark.fill
        lineColor: mark.borderColor
        chamfer: Theme.chamferSmall
        implicitWidth: 22
        implicitHeight: 22
        Accessible.ignored: true
        Item {
            anchors.centerIn: parent
            visible: mark.checked || mark.partial
            rotation: mark.partial ? 0 : -45
            width: 12; height: mark.partial ? 2 : 7
            Rectangle {
                visible: !mark.partial
                width: 2; height: parent.height
                color: enabled ? Theme.accentText : Theme.muted
            }
            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width; height: 2
                color: enabled ? Theme.accentText : Theme.muted
            }
        }
    }
    Rectangle {
        visible: mark.radio
        anchors.fill: parent
        radius: width / 2
        color: Theme.base
        border.color: mark.borderColor
        border.width: 2
        Rectangle {
            visible: mark.checked
            anchors.centerIn: parent
            width: 12; height: width; radius: 6
            color: enabled ? Theme.accent : Theme.muted
        }
    }
}
