import QtQuick
import QtQuick.Templates as T

T.Button {
    id: button
    property string kind: "plain"
    implicitWidth: Math.max(Theme.target, implicitContentWidth + 2 * padding)
    implicitHeight: Math.max(Theme.target, implicitContentHeight + 4 * Theme.space)
    padding: 5 * Theme.space
    verticalPadding: 2 * Theme.space
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    font.family: Theme.fontFamily
    font.pixelSize: Theme.sizeBody
    font.weight: Font.DemiBold
    Accessible.name: text
    contentItem: Text {
        text: button.text
        textFormat: Text.PlainText
        font: button.font
        color: frame.ink
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    background: ControlFrame {
        id: frame
        control: button
        primary: button.kind === "primary"
        destructive: button.kind === "danger"
        selected: button.checked
    }
}
