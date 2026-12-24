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
    // Fixed, because padding that follows the bars' visibility changes the content
    // size, which changes whether the bars are visible.
    rightPadding: 5 * Theme.space
    Accessible.name: qsTr("Scrollable content")
    background: ControlFrame {
        control: view
        quiet: true
        resting: "transparent"
        held: verticalBar.pressed || horizontalBar.pressed
        // The view has focus whenever something inside it does, so only the bars show it.
        focused: false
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
