import QtQuick
import QtQuick.Shapes

Item {
    id: panel
    default property alias content: body.data
    property color color: Theme.surface
    property color lineColor: activeFocus ? Theme.focus : Theme.line
    property real lineWidth: 1
    property real chamfer: Theme.chamfer
    implicitWidth: body.childrenRect.width
    implicitHeight: body.childrenRect.height
    Accessible.role: Accessible.Pane
    Accessible.name: qsTr("Panel")

    Shape {
        id: edge
        anchors.fill: parent
        anchors.margins: panel.lineWidth / 2
        readonly property real cut: Math.max(0, Math.min(panel.chamfer, width / 2, height / 2))
        ShapePath {
            strokeWidth: panel.lineWidth
            strokeColor: panel.lineColor
            fillColor: panel.color
            joinStyle: ShapePath.MiterJoin
            startX: 0; startY: 0
            PathLine { x: edge.width - edge.cut; y: 0 }
            PathLine { x: edge.width; y: edge.cut }
            PathLine { x: edge.width; y: edge.height }
            PathLine { x: edge.cut; y: edge.height }
            PathLine { x: 0; y: edge.height - edge.cut }
            PathLine { x: 0; y: 0 }
        }
    }
    Item {
        id: body
        anchors.fill: parent
    }
}
