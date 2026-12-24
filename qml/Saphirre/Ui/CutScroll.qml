import QtQuick
import QtQuick.Templates as T

T.ScrollView {
    id: view
    implicitWidth: Math.max(Theme.target, contentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(Theme.target, contentHeight + topPadding + bottomPadding)
    clip: true
    focusPolicy: Qt.StrongFocus
    hoverEnabled: true
    padding: Theme.space
    rightPadding: verticalBar.visible ? Theme.target : padding
    bottomPadding: horizontalBar.visible ? Theme.target : padding
    Accessible.name: qsTr("Scrollable content")
    background: ControlFrame {
        control: view
        quiet: true
        resting: "transparent"
        held: verticalBar.pressed || horizontalBar.pressed
        focused: view.activeFocus
        anchors.fill: parent
        anchors.margins: Theme.space
    }
    T.ScrollBar.vertical: CutBar {
        id: verticalBar
        parent: view
        x: view.width - width
        height: view.availableHeight
        y: view.topPadding
    }
    T.ScrollBar.horizontal: CutBar {
        id: horizontalBar
        parent: view
        y: view.height - height
        width: view.availableWidth
        x: view.leftPadding
    }
}
