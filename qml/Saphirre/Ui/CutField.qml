import QtQuick
import QtQuick.Templates as T

T.TextField {
    id: field
    property string label
    property string error
    readonly property int header: label ? caption.implicitHeight + 2 * Theme.space : 0
    readonly property int footer: error ? hint.implicitHeight + Theme.space : 0
    implicitWidth: 240
    implicitHeight: header + Math.max(Theme.target, contentHeight + 4 * Theme.space) + footer
    leftPadding: 3 * Theme.space
    rightPadding: leftPadding
    topPadding: header + 2 * Theme.space
    bottomPadding: footer + 2 * Theme.space
    verticalAlignment: TextInput.AlignVCenter
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    color: enabled ? Theme.text : Theme.muted
    selectionColor: Theme.accent
    selectedTextColor: Theme.accentText
    placeholderTextColor: Theme.muted
    font.family: Theme.fontFamily
    font.pixelSize: Theme.sizeBody
    Accessible.name: label || placeholderText
    Accessible.description: error
    background: ControlFrame {
        id: frame
        control: field
        y: field.header
        height: field.height - field.header - field.footer
        held: press.pressed
        resting: Theme.base
        destructive: !!field.error
    }
    TapHandler { id: press }
    Text {
        id: caption
        width: parent.width
        text: field.label
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeSmall
        font.weight: Font.DemiBold
        color: field.enabled ? Theme.text : Theme.muted
    }
    Text {
        x: field.leftPadding
        y: field.header
        width: field.width - x - field.rightPadding
        height: frame.height
        verticalAlignment: Text.AlignVCenter
        visible: !field.text && !field.preeditText
        text: field.placeholderText
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font: field.font
        color: field.placeholderTextColor
    }
    Text {
        id: hint
        y: field.height - implicitHeight
        width: parent.width
        text: field.error
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeSmall
        color: Theme.danger
    }
}
