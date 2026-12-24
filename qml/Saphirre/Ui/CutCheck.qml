import QtQuick
import QtQuick.Templates as T

T.CheckBox {
    id: option
    implicitWidth: Math.max(Theme.target, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(Theme.target, implicitContentHeight + 4 * Theme.space)
    leftPadding: indicator.width + 5 * Theme.space
    rightPadding: 2 * Theme.space
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    font.family: Theme.fontFamily
    font.pixelSize: Theme.sizeBody
    Accessible.name: text
    indicator: OptionMark {
        x: 2 * Theme.space
        y: (option.height - height) / 2
        checked: option.checked
        partial: option.checkState === Qt.PartiallyChecked
    }
    contentItem: OptionText { control: option }
    background: ControlFrame {
        control: option
        resting: "transparent"
        quiet: true
    }
}
