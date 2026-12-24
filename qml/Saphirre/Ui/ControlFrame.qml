import QtQuick

CutPanel {
    id: frame
    required property var control
    implicitWidth: 0
    implicitHeight: 0
    property bool hot: control.hovered
    property bool held: control.down
    property bool focused: control.activeFocus
    property bool primary: false
    property bool selected: false
    property bool destructive: false
    property bool quiet: false
    property color resting: Theme.surface
    readonly property color ink: !control.enabled ? Theme.muted
        : primary ? Theme.accentText : destructive ? Theme.danger : Theme.text

    Accessible.ignored: true
    color: !control.enabled ? (quiet ? resting : Theme.base)
        : primary ? Qt.darker(Theme.accent, held ? 1.32 : hot ? 1.1 : 1)
        : held ? Qt.darker(Theme.selected, 1.1)
        : hot ? Theme.raised : selected ? Theme.selected : resting
    lineColor: !control.enabled ? (quiet ? "transparent" : Theme.line) : destructive ? Theme.danger
        : held || selected || hot ? Theme.focus
        : primary ? color : quiet ? "transparent" : Theme.line
    Behavior on color {
        enabled: frame.control.enabled && !frame.held
        ColorAnimation { duration: Theme.fast }
    }

    CutPanel {
        visible: frame.focused && frame.control.enabled
        anchors.fill: parent
        anchors.margins: -3
        color: "transparent"
        lineWidth: 2
        lineColor: Theme.focus
        chamfer: frame.chamfer + 1
        Accessible.ignored: true
    }
}
