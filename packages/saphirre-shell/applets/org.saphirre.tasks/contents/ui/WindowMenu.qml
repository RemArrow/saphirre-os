// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import org.kde.plasma.extras as PlasmaExtras
import org.kde.taskmanager as TaskManager

// Right click on a task.
Item {
    id: root

    required property Item tasks
    required property TaskManager.TasksModel windows
    required property TaskManager.VirtualDesktopInfo desktops
    property var entries: []
    // Gone with its window.
    property Item target: null
    onTargetChanged: if (!target) menu.close()

    // KDE's own wording, so its translations apply.
    function tr(text: string): string {
        return i18nd("plasma_applet_org.kde.plasma.taskmanager", text);
    }

    function open(button: Item) {
        const m = button.model, w = windows, url = m.LauncherUrlWithoutIcon, geometry = w.screenGeometry;
        target = button;
        const list = [];
        const add = (text, icon, run, extra) => list.push(Object.assign({ text, icon, run }, extra));
        // Asked for when it is used: windows come and go while the menu is open.
        const on = act => () => { if (target) act(target.at()); };
        if (m.CanLaunchNewInstance || m.IsLauncher) {
            add(m.IsLauncher ? tr("Open") : tr("Open New Window"), "window-new", on(at => w.requestNewInstance(at)));
        }
        if (String(url) !== "") {
            const pinned = w.launcherPosition(url) !== -1;
            add(pinned ? tr("Unpin from Task Manager") : tr("Pin to Task Manager"), pinned ? "window-unpin" : "window-pin",
                () => pinned ? w.requestRemoveLauncher(url) : w.requestAddLauncher(url));
        }
        if (!m.IsLauncher && !m.IsStartup) {
            list.push({ type: "separator" });
            const names = desktops.desktopNames, ids = desktops.desktopIds;
            if (m.IsVirtualDesktopsChangeable && ids.length > 1) {
                add(tr("Move to Desktop"), "virtual-desktops", null, { below: names.map((name, i) => ({
                    text: name, checkable: true, checked: m.VirtualDesktops.indexOf(ids[i]) >= 0 && !m.IsOnAllVirtualDesktops,
                    run: on(at => w.requestVirtualDesktops(at, [ids[i]])),
                })).concat([{ type: "separator" }, {
                    text: tr("All Desktops"), checkable: true, checked: m.IsOnAllVirtualDesktops,
                    run: on(at => w.requestVirtualDesktops(at, m.IsOnAllVirtualDesktops ? [desktops.currentDesktopByScreenGeometry(geometry)] : [])),
                }]) });
            }
            if (m.IsMinimizable) {
                add(tr("Minimize"), "window-minimize", on(at => w.requestToggleMinimized(at)), { checkable: true, checked: m.IsMinimized });
            }
            if (m.IsMaximizable) {
                add(tr("Maximize"), "window-maximize", on(at => w.requestToggleMaximized(at)), { checkable: true, checked: m.IsMaximized });
            }
            add(tr("Keep Above Others"), "window-keep-above", on(at => w.requestToggleKeepAbove(at)), { checkable: true, checked: m.IsKeepAbove });
            if (m.IsFullScreenable) {
                add(tr("Fullscreen"), "view-fullscreen", on(at => w.requestToggleFullScreen(at)), { checkable: true, checked: m.IsFullScreen });
            }
            list.push({ type: "separator" });
            add(m.IsGroupParent ? tr("Close All") : tr("Close"), "window-close", on(at => w.requestClose(at)), { enabled: m.IsClosable });
        }
        entries = list;
        menu.visualParent = button;
        menu.openRelative();
    }

    PlasmaExtras.Menu {
        id: menu
        placement: PlasmaExtras.Menu.TopPosedLeftAlignedPopup
    }
    Instantiator {
        model: root.entries
        delegate: entry
        onObjectAdded: (index, object) => menu.addMenuItem(object)
        onObjectRemoved: (index, object) => menu.removeMenuItem(object)
    }
    Component {
        id: submenu
        PlasmaExtras.Menu {}
    }
    Component {
        id: entry
        PlasmaExtras.MenuItem {
            id: item
            required property var modelData
            readonly property PlasmaExtras.Menu below: modelData.below ? submenu.createObject(this, { visualParent: action }) : null
            readonly property Instantiator belowItems: Instantiator {
                active: item.below !== null
                model: item.modelData.below
                delegate: entry
                onObjectAdded: (index, object) => item.below.addMenuItem(object)
                onObjectRemoved: (index, object) => item.below.removeMenuItem(object)
            }
            text: modelData.text ?? ""
            icon: modelData.icon ?? null
            separator: modelData.type === "separator"
            enabled: modelData.enabled ?? true
            checkable: modelData.checkable ?? false
            checked: modelData.checked ?? false
            onClicked: if (modelData.run) modelData.run()
        }
    }
}
