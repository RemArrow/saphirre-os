// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Lets widgets of the same desktop talk to the task bars, e.g. to pin an app from the launcher.
QtObject {
    // Items with isPinned(launcher), pin(launcher) and unpin(launcher).
    property var bars: []

    function add(bar: Item) {
        bars = bars.concat([bar]);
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
}
