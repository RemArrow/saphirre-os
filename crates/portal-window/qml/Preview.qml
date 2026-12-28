// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.pipewire as PipeWire
import org.kde.taskmanager as TaskManager

// What a screen or a window looks like at the moment. Only we see it, and it ends with our window.
Item {
    id: preview

    required property string screen
    required property string window
    readonly property bool isReady: video.ready

    PipeWire.PipeWireSourceItem {
        id: video

        anchors.fill: parent
        // Shown before it is ready: a hidden one never starts.
        visible: nodeId > 0
        nodeId: request.nodeId
    }

    TaskManager.ScreencastingRequest {
        id: request

        outputName: preview.screen
        uuid: preview.window
    }
}
