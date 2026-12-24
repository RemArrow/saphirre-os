// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick
import org.kde.plasma.workspace.dbus as DBus

// Lets widgets of the same desktop talk to the task bars, e.g. to pin an app from the launcher.
QtObject {
    id: taskBar

    // Items with isPinned(launcher), pin(launcher), unpin(launcher), activateTaskAtIndex(index), oneScreen and busy.
    property var bars: []

    function add(bar: Item) {
        bars = bars.concat([bar]);
        if (bars.length === 1) {
            registerKeys();
        }
    }
    function remove(bar: Item) {
        bars = bars.filter(b => b !== bar);
    }
    function isPinned(launcher: string): bool {
        return bars.some(b => b.isPinned(launcher));
    }
    function setPinned(launcher: string, on: bool) {
        for (const b of bars) {
            on ? b.pin(launcher) : b.unpin(launcher);
        }
    }

    // Meta+1 to Meta+9. KDE's task bar registers these in a plugin of its own; here they go to the bar with the active window.
    readonly property string component: "org.saphirre.tasks"
    function registerKeys() {
        for (let n = 1; n <= 9; ++n) {
            const id = [component, `task ${n}`, i18nd("plasma_applet_org.kde.plasma.taskmanager", "Task Manager"),
                i18nd("plasma_applet_org.kde.plasma.taskmanager", "Activate Task Manager Entry %1", n)];
            const call = (member, args, signature) => DBus.SessionBus.asyncCall({
                service: "org.kde.kglobalaccel", path: "/kglobalaccel", iface: "org.kde.KGlobalAccel", member, arguments: args, signature,
            });
            call("doRegister", [id], "(as)");
            // First the default (8), then the one in use (2): what the user chose before is kept.
            for (const flags of [8, 2]) {
                call("setShortcut", [id, [Qt.MetaModifier | (Qt.Key_0 + n)], flags], "(asaiu)");
            }
        }
    }
    readonly property DBus.SignalWatcher keys: DBus.SignalWatcher {
        busType: DBus.BusType.Session
        service: "org.kde.kglobalaccel"
        path: "/component/org_saphirre_tasks"
        iface: "org.kde.kglobalaccel.Component"

        function dbusglobalShortcutPressed(component: string, shortcut: string, time: var) {
            const bars = taskBar.bars, bar = bars.find(b => b.busy && !b.oneScreen) ?? bars.find(b => b.busy) ?? bars.find(b => !b.oneScreen) ?? bars[0];
            bar?.activateTaskAtIndex(Number(shortcut.split(" ")[1]) - 1);
        }
    }
}
