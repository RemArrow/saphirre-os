// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.draganddrop as DND
import org.kde.kirigami as Kirigami
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.taskmanager as TaskManager
import Saphirre.Desktop

PlasmoidItem {
    id: tasks

    readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
    readonly property int thickness: vertical ? width : height
    // Size of an icon-only button along the panel, and of one with a title.
    readonly property int slot: Math.max(24, thickness * (vertical ? 1 : 1.18))
    readonly property int wide: Kirigami.Units.gridUnit * 10
    property bool dragging: false

    preferredRepresentation: fullRepresentation
    Plasmoid.constraintHints: Plasmoid.CanFillArea

    Layout.fillWidth: vertical
    Layout.fillHeight: !vertical
    Layout.minimumWidth: vertical ? 0 : slot
    Layout.minimumHeight: vertical ? slot : 0
    Layout.preferredWidth: vertical ? -1 : Math.max(slot, list.wanted)
    Layout.preferredHeight: vertical ? Math.max(slot, list.wanted) : -1

    // For Saphirre.Desktop's TaskBar, which gets Meta+1 to Meta+9 and the launcher's "Pin to Task Manager".
    readonly property bool oneScreen: Plasmoid.configuration.thisScreen
    readonly property bool busy: model.activeTask.valid
    function activateTaskAtIndex(index: int) {
        const at = model.makeModelIndex(index);
        if (at.valid) {
            const button = repeater.itemAt(index);
            button ? button.press(false) : model.requestActivate(at);
        }
    }

    function isPinned(launcher: string): bool {
        return model.launcherPosition(launcher) !== -1;
    }
    function pin(launcher: string) {
        model.requestAddLauncher(launcher);
    }
    function unpin(launcher: string) {
        model.requestRemoveLauncher(launcher);
    }
    Component.onCompleted: TaskBar.add(tasks)
    Component.onDestruction: TaskBar.remove(tasks)

    TaskManager.VirtualDesktopInfo { id: desktops }
    TaskManager.ActivityInfo { id: activities }
    TaskManager.TasksModel {
        id: model
        activity: activities.currentActivity
        screenGeometry: Plasmoid.containment.screenGeometry
        // The one on this screen: each can show another.
        filterByCurrentVirtualDesktop: Plasmoid.configuration.thisDesktop
        filterByScreen: Plasmoid.configuration.thisScreen
        filterByActivity: true
        filterHidden: true
        launchInPlace: true
        separateLaunchers: false
        hideActivatedLaunchers: true
        sortMode: TaskManager.TasksModel.SortManual
        groupMode: Plasmoid.configuration.group ? TaskManager.TasksModel.GroupApplications : TaskManager.TasksModel.GroupDisabled
        groupInline: false
        onLauncherListChanged: Plasmoid.configuration.launchers = launcherList
        Component.onCompleted: launcherList = Plasmoid.configuration.launchers
    }
    Connections {
        target: Plasmoid.configuration
        // Another rice or a sync tool may have changed the list.
        function onLaunchersChanged() {
            if (String(model.launcherList) !== String(Plasmoid.configuration.launchers)) {
                model.launcherList = Plasmoid.configuration.launchers;
            }
        }
    }

    fullRepresentation: Item {}

    Item {
        id: list

        readonly property real wanted: {
            let sum = 0;
            for (let i = 0; i < repeater.count; ++i) {
                sum += repeater.itemAt(i)?.wanted ?? tasks.slot;
            }
            return sum;
        }
        // Everything shrinks together once the panel is full.
        readonly property real squeeze: Math.min(1, (tasks.vertical ? height : width) / Math.max(1, wanted))

        anchors.fill: parent

        Grid {
            anchors { horizontalCenter: tasks.vertical ? parent.horizontalCenter : undefined; left: tasks.vertical ? undefined : parent.left; top: parent.top }
            columns: tasks.vertical ? 1 : Math.max(1, repeater.count)
            move: Transition { NumberAnimation { properties: "x,y"; duration: Kirigami.Units.longDuration; easing.type: Easing.OutCubic } }

            Repeater {
                id: repeater
                model: model
                delegate: TaskButton {
                    tasks: tasks
                    windows: model
                    preview: preview
                    group: group
                    menu: windowMenu
                    width: tasks.vertical ? tasks.width : Math.floor(wanted * list.squeeze)
                    height: tasks.vertical ? Math.floor(wanted * list.squeeze) : tasks.height
                }
            }
        }

        DND.DropArea {
            anchors.fill: parent
            preventStealing: true
            onDrop: event => {
                // An app dropped on the bar is pinned.
                const apps = Array.from(event.mimeData.urls ?? []).map(String).filter(u => /\.desktop$/.test(u) || u.startsWith("applications:"));
                for (const url of apps) {
                    model.requestAddLauncher(url);
                }
                apps.length > 0 ? event.accept(Qt.CopyAction) : event.ignore();
            }
        }
        WheelHandler {
            enabled: Plasmoid.configuration.wheel
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: event => {
                const count = repeater.count;
                let at = -1;
                for (let i = 0; i < count; ++i) {
                    if (repeater.itemAt(i).model.IsActive) {
                        at = i;
                    }
                }
                for (let n = 1; n <= count; ++n) {
                    const next = ((at + (event.angleDelta.y > 0 ? -n : n)) % count + count) % count;
                    if (repeater.itemAt(next).model.IsWindow) {
                        model.requestActivate(model.makeModelIndex(next));
                        break;
                    }
                }
            }
        }
    }

    // One tooltip content for all buttons; the one pointed at fills it in.
    WindowCards { id: preview; windows: model; visible: false }
    WindowGroup { id: group; windows: model }
    WindowMenu { id: windowMenu; tasks: tasks; windows: model; desktops: desktops }
}
