// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.ksvg as KSvg
import org.kde.plasma.components as PC3
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.taskmanager as TaskManager
import Saphirre.Desktop

// A pinned app, a window or a group of windows.
Item {
    id: button

    required property var model
    required property int index
    required property Item tasks
    required property TaskManager.TasksModel windows
    required property WindowCards preview
    required property WindowGroup group
    required property var menu

    readonly property bool labelled: Plasmoid.configuration.labels && !tasks.vertical && !model.IsLauncher
    readonly property real wanted: labelled ? tasks.wide : tasks.slot
    readonly property string state_: model.IsDemandingAttention ? "attention" : model.IsLauncher ? "" : model.IsActive ? "focus" : model.IsMinimized ? "minimized" : "normal"
    readonly property string edge: ({ [PlasmaCore.Types.TopEdge]: "north-", [PlasmaCore.Types.LeftEdge]: "west-", [PlasmaCore.Types.RightEdge]: "east-" })[Plasmoid.location] ?? "south-"

    function at() {
        return windows.makeModelIndex(index);
    }

    // What a click does. Groups show their windows first, unless one is all there is.
    function press(fresh: bool) {
        tip.hideImmediately();
        if (fresh) {
            windows.requestNewInstance(at());
        } else if (model.IsGroupParent) {
            group.toggle(button);
        } else if (model.IsActive && model.IsMinimizable) {
            windows.requestToggleMinimized(at());
        } else {
            windows.requestActivate(at());
        }
    }

    Accessible.role: Accessible.Button
    Accessible.name: model.IsLauncher ? model.AppName : model.display
    Accessible.description: model.IsGroupParent ? i18np("%1 window", "%1 windows", model.ChildCount) : ""
    Accessible.onPressAction: press(false)
    activeFocusOnTab: true
    Keys.onReturnPressed: press(false)
    Keys.onSpacePressed: press(false)
    Keys.onMenuPressed: menu.open(button)
    Keys.onPressed: event => {
        if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            menu.open(button);
            event.accepted = true;
        }
    }

    KSvg.FrameSvgItem {
        anchors { fill: parent; margins: 2 }
        imagePath: "widgets/tasks"
        prefix: {
            const s = button.state_ === "attention" || button.state_ === "focus" ? button.state_
                : mouse.containsMouse || button.activeFocus ? "hover" : button.state_ || "none";
            return [button.edge + s, s];
        }
        visible: button.state_ !== "" || mouse.containsMouse || button.activeFocus
    }
    Kirigami.Icon {
        id: icon
        readonly property int side: Math.round(Math.min(tasks.thickness, tasks.slot * 1.2, button.labelled ? 999 : tasks.vertical ? button.height : button.width) * 0.58)
        width: side
        height: side
        x: button.labelled ? Kirigami.Units.largeSpacing : Math.round((button.width - width) / 2)
        y: Math.round((button.height - height) / 2)
        source: button.model.decoration
        active: mouse.containsMouse
        opacity: button.model.IsMinimized ? 0.72 : 1
        scale: mouse.pressed ? 0.9 : 1
        Behavior on scale { NumberAnimation { duration: Rice.fast } }

        // Starting: the icon breathes until its window is there.
        SequentialAnimation on opacity {
            running: button.model.IsStartup && Rice.slow > 0
            loops: Animation.Infinite
            alwaysRunToEnd: true
            NumberAnimation { to: 0.35; duration: Rice.slow * 2; easing.type: Easing.InOutSine }
            NumberAnimation { to: 1; duration: Rice.slow * 2; easing.type: Easing.InOutSine }
        }
    }
    PC3.Label {
        visible: button.labelled
        anchors { left: icon.right; right: parent.right; verticalCenter: parent.verticalCenter; margins: Kirigami.Units.smallSpacing * 1.5 }
        text: button.model.display ?? ""
        textFormat: Text.PlainText
        elide: Text.ElideRight
    }
    // How many windows are behind this button: small gems, up to three.
    Row {
        visible: button.model.IsGroupParent
        spacing: 3
        anchors { right: parent.right; top: parent.top; margins: 6 }
        Repeater {
            model: button.model.IsGroupParent ? Math.min(3, button.model.ChildCount) : 0
            Rectangle { width: 5; height: 5; rotation: 45; color: button.model.IsActive ? Rice.focusColor : Rice.muted }
        }
    }

    PlasmaCore.ToolTipArea {
        id: tip
        readonly property bool pictures: Plasmoid.configuration.previews && button.model.IsWindow
        anchors.fill: parent
        location: Plasmoid.location
        active: !button.tasks.dragging && !button.group.visible
        interactive: pictures
        mainText: button.model.IsLauncher ? button.model.AppName : button.model.display ?? ""
        subText: button.model.IsLauncher ? button.model.GenericName : ""
        textFormat: Text.PlainText
        mainItem: pictures ? button.preview : null
        onAboutToShow: if (pictures) button.preview.button = button
        Connections {
            target: button.preview
            enabled: tip.containsMouse || button.preview.button === button
            function onDone() {
                tip.hideImmediately();
            }
        }

        // Inside, because pointing at something only reaches it and its parents.
        MouseArea {
            id: mouse
            property real from
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
            onPressed: event => from = tasks.vertical ? event.y : event.x
            onClicked: event => {
                if (event.button === Qt.RightButton) {
                    // Not on press: the menu takes the mouse, and this area would never see the button come up.
                    tip.hideImmediately();
                    button.menu.open(button);
                } else if (!tasks.dragging) {
                    button.press(event.button === Qt.MiddleButton || (event.modifiers & Qt.ShiftModifier));
                }
            }
            // Drag to change the order.
            onPositionChanged: event => {
                if (!(pressedButtons & Qt.LeftButton)) {
                    return;
                }
                const here = tasks.vertical ? event.y : event.x, size = tasks.vertical ? button.height : button.width;
                if (Math.abs(here - from) > Application.styleHints.startDragDistance * 1.5) {
                    tasks.dragging = true;
                    tip.hideImmediately();
                }
                if (tasks.dragging && (here < 0 || here > size)) {
                    const to = button.index + (here < 0 ? -1 : 1);
                    if (to >= 0 && to < button.windows.count) {
                        button.windows.move(button.index, to);
                    }
                }
            }
            onReleased: Qt.callLater(finish)
            onCanceled: finish()
            function finish() {
                if (tasks.dragging) {
                    tasks.dragging = false;
                    button.windows.syncLaunchers();
                }
            }
        }
    }

    // Tells the compositor where a window goes when it is minimised.
    Timer {
        id: place
        interval: 200
        onTriggered: if (!button.model.IsLauncher) {
            const p = button.mapToGlobal(0, 0);
            button.windows.requestPublishDelegateGeometry(button.at(), Qt.rect(p.x, p.y, button.width, button.height), button);
        }
    }
    onXChanged: place.restart()
    onYChanged: place.restart()
    onWidthChanged: place.restart()
    onHeightChanged: place.restart()
    Connections {
        target: button.tasks
        // The panel moved or changed its length.
        function onWidthChanged() { place.restart(); }
        function onHeightChanged() { place.restart(); }
        function onXChanged() { place.restart(); }
        function onYChanged() { place.restart(); }
    }
    Component.onCompleted: place.restart()
}
