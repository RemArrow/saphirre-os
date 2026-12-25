// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// A corner without a picture that the menu hangs on. A menu needs a window below it, and this one never takes the keyboard
// away from the program: some close or forget what is selected when that happens.
import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
import Saphirre.Menus

Window {
    id: corner

    readonly property Entries menu: Entries {
        entry: 0
        parent: corner.contentItem
        onClosed: corner.done()
    }

    signal done

    width: 1
    height: 1
    color: "transparent"
    flags: Qt.FramelessWindowHint

    LayerShell.Window.scope: "menu"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorLeft
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone
    LayerShell.Window.exclusionZone: -1

    /// At this place of the whole desktop
    function open(x: int, y: int, chosen: int, items: var): void {
        const all = Application.screens;
        const here = all.find(s => x >= s.virtualX && x < s.virtualX + s.width && y >= s.virtualY && y < s.virtualY + s.height) ?? all[0];
        screen = here;
        LayerShell.Window.margins.left = x - here.virtualX - 1;
        LayerShell.Window.margins.top = y - here.virtualY - 1;
        show();
        Talk.prepare(corner);
        menu.fill(items);
        menu.popup(contentItem, 1, 1);
        menu.choose(chosen);
    }
}
