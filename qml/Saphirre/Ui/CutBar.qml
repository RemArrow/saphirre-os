import QtQuick
import QtQuick.Templates as T

T.ScrollBar {
    id: bar
    implicitWidth: Theme.target
    implicitHeight: Theme.target
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    visible: size < 1 && policy !== T.ScrollBar.AlwaysOff
    minimumSize: Math.min(1, Theme.target / Math.max(1, vertical ? height : width))
    Accessible.name: vertical ? qsTr("Vertical scroll") : qsTr("Horizontal scroll")
    Keys.onUpPressed: decrease()
    Keys.onDownPressed: increase()
    Keys.onLeftPressed: decrease()
    Keys.onRightPressed: increase()
    contentItem: Item {
        CutPanel {
            x: bar.vertical ? parent.width - width - Theme.space : 0
            y: bar.vertical ? 0 : parent.height - height - Theme.space
            width: bar.vertical ? 8 : parent.width
            height: bar.vertical ? parent.height : 8
            chamfer: Theme.chamferSmall
            lineColor: "transparent"
            color: !enabled ? Theme.line : bar.pressed ? Theme.accent
                : bar.activeFocus || bar.hovered ? Theme.focus : Theme.muted
        }
    }
}
