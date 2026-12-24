pragma ComponentBehavior: Bound

import QtQuick
import Saphirre.Desktop

// A label and a row of buttons, one of which is on.
Column {
    id: choice
    required property string label
    // [[value, name], …]
    required property var options
    property var value
    signal picked(value: var)
    spacing: 6

    Text { text: choice.label; color: Rice.muted; font: Application.font }
    Flow {
        width: parent.width
        spacing: 6
        Accessible.role: Accessible.Grouping
        Accessible.name: choice.label
        Repeater {
            model: choice.options
            GemButton {
                required property var modelData
                text: modelData[1]
                checked: choice.value === modelData[0]
                Accessible.role: Accessible.RadioButton
                Accessible.checked: checked
                onClicked: choice.picked(modelData[0])
            }
        }
    }
}
