import QtQuick
import QtQuick.Templates as T

T.ProgressBar {
    id: progress
    implicitWidth: 220
    implicitHeight: Theme.target
    Accessible.name: indeterminate ? qsTr("Working") : qsTr("%1% complete").arg(Math.round(position * 100))
    contentItem: Item {
        CutPanel {
            id: track
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width
            height: 10
            chamfer: 5
            color: Theme.raised
            lineColor: "transparent"
        }
        CutPanel {
            anchors.verticalCenter: parent.verticalCenter
            height: track.height
            id: fill
            width: progress.indeterminate ? track.width * 0.28 : track.width * progress.position
            visible: width > 0
            chamfer: 5
            color: enabled ? Theme.accent : Theme.line
            lineColor: "transparent"
            SequentialAnimation on x {
                running: progress.indeterminate && progress.visible && progress.enabled
                loops: Animation.Infinite
                NumberAnimation { from: 0; to: track.width * 0.72; duration: 4 * Theme.slow; easing.type: Easing.InOutSine }
                NumberAnimation { from: track.width * 0.72; to: 0; duration: 4 * Theme.slow; easing.type: Easing.InOutSine }
                onStopped: fill.x = 0
            }
        }
    }
}
