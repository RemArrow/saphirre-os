import QtQuick

Text {
    required property var control
    text: control.text
    textFormat: Text.PlainText
    font: control.font
    color: enabled ? Theme.text : Theme.muted
    verticalAlignment: Text.AlignVCenter
    elide: Text.ElideRight
}
