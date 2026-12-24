import QtQuick
import QtQuick.Templates as T
import Saphirre.Desktop

T.TextField {
    id: field
    implicitWidth: 240
    implicitHeight: contentHeight + topPadding + bottomPadding
    padding: 9
    leftPadding: 12
    rightPadding: 12
    color: Rice.text
    selectionColor: Rice.accent
    selectedTextColor: Rice.accentText
    placeholderTextColor: Rice.muted
    verticalAlignment: TextInput.AlignVCenter
    Accessible.name: placeholderText
    background: Facet {
        size: Rice.sizeSmall
        color: Rice.base
        borderWidth: field.activeFocus ? Math.max(2, Rice.border) : Math.max(1, Rice.border)
        borderColor: field.activeFocus ? Rice.focusColor : Rice.line
    }
    Text {
        x: field.leftPadding
        anchors.verticalCenter: parent.verticalCenter
        visible: !field.text && !field.preeditText
        text: field.placeholderText
        font: field.font
        color: field.placeholderTextColor
    }
}
