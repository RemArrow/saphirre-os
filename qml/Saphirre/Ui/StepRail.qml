pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T

Column {
    id: rail
    property list<string> steps
    property int current: 0
    signal stepRequested(int index)
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Installation steps")
    width: 204
    spacing: 2 * Theme.space
    Repeater {
        model: rail.steps
        T.Button {
            id: step
            required property int index
            required property string modelData
            readonly property bool active: index === rail.current
            readonly property bool done: index < rail.current
            text: modelData
            width: rail.width
            height: Theme.target
            hoverEnabled: true
            focusPolicy: Qt.StrongFocus
            Accessible.name: qsTr("Step %1, %2").arg(index + 1).arg(text)
            Accessible.description: active ? qsTr("Current") : done ? qsTr("Complete") : qsTr("Upcoming")
            onClicked: rail.stepRequested(index)
            leftPadding: 52
            rightPadding: 8
            font.family: Theme.fontFamily
            font.pixelSize: Theme.sizeBody
            font.weight: active ? Font.DemiBold : Font.Normal
            background: ControlFrame {
                control: step
                resting: "transparent"
                quiet: true
                selected: step.active
            }
            contentItem: OptionText {
                control: step
                color: step.enabled && step.active ? Theme.text : Theme.muted
            }
            Rectangle {
                visible: step.index + 1 < rail.steps.length
                x: 23; y: 36; width: 2; height: rail.spacing + 16
                color: step.enabled && step.done ? Theme.accent : Theme.line
            }
            CutPanel {
                x: 10; y: 8; width: 28; height: 28
                chamfer: 6
                color: step.enabled && step.active ? Theme.accent : Theme.base
                lineColor: step.enabled && (step.done || step.active) ? Theme.accent : Theme.line
                Text {
                    anchors.centerIn: parent
                    text: step.done ? "✓" : step.index + 1
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.sizeSmall
                    font.bold: true
                    color: !step.enabled ? Theme.muted : step.done ? Theme.focus
                         : step.active ? Theme.accentText : Theme.muted
                }
            }
        }
    }
}
