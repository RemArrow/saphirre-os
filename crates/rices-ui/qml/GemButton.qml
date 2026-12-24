import QtQuick
import QtQuick.Templates as T
import Saphirre.Desktop

T.Button {
    id: button
    property bool main: false
    property bool danger: false
    readonly property color ink: !enabled ? Rice.muted : main && !down ? Rice.accentText : danger ? Rice.danger : Rice.text

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: implicitContentHeight + topPadding + bottomPadding
    padding: 9
    leftPadding: 16
    rightPadding: 16
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    font.weight: main ? Font.DemiBold : Font.Medium
    Accessible.name: text
    Keys.onReturnPressed: click()
    Keys.onEnterPressed: click()

    contentItem: Text {
        text: button.text
        textFormat: Text.PlainText
        font: button.font
        color: button.ink
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    background: Facet {
        size: Rice.sizeSmall
        color: button.down || button.checked ? Rice.selected : button.main && button.enabled ? Rice.accent : button.hovered ? Rice.raised : Rice.surface
        borderWidth: button.visualFocus ? Math.max(2, Rice.border) : Math.max(1, Rice.border)
        borderColor: button.visualFocus || button.checked ? Rice.focusColor : button.main && button.enabled ? Rice.accent : Rice.line
        Behavior on color { ColorAnimation { duration: Rice.fast } }
    }
}
