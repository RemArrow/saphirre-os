/*
 KWin - the KDE window manager
 This file is part of the KDE project.

 SPDX-FileCopyrightText: 2020 Chris Holland <zrenfire@gmail.com>
 SPDX-FileCopyrightText: 2023 Nate Graham <nate@kde.org>

 SPDX-License-Identifier: GPL-2.0-or-later
 */

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.kwin as KWin
import org.kde.kirigami as Kirigami
import Saphirre.Desktop

KWin.TabBoxSwitcher {
    id: tabBox

    Instantiator {
        active: tabBox.visible
        delegate: PlasmaCore.Dialog {
            location: PlasmaCore.Types.Floating
            backgroundHints: PlasmaCore.Dialog.NoBackground
            flags: Qt.ToolTip | Qt.X11BypassWindowManagerHint
            visible: true
            x: tabBox.screenGeometry.x + Math.round((tabBox.screenGeometry.width - frame.width) / 2)
            y: tabBox.screenGeometry.y + Math.round((tabBox.screenGeometry.height - frame.height) / 2)

            mainItem: FocusScope {
                id: frame
                focus: true
                readonly property int unit: Kirigami.Units.gridUnit
                readonly property int gap: Kirigami.Units.largeSpacing
                readonly property int inset: gap * 2
                readonly property int maxWidth: Math.max(1, Math.floor(tabBox.screenGeometry.width * 0.92) - 2 * inset)
                readonly property int maxHeight: Math.max(1, Math.floor(tabBox.screenGeometry.height * 0.86) - 2 * inset - footer.height)
                readonly property int entries: Math.max(1, grid.count)
                readonly property int minWidth: Math.min(maxWidth, unit * 10)
                readonly property int maxColumns: Math.max(1, Math.min(entries, Math.floor(maxWidth / minWidth)))

                // Find the largest 16:9 previews that fit together. Below the
                // readable minimum, keep whole rows and scroll to the selection.
                readonly property int columns: {
                    let best = maxColumns
                    let largest = minWidth - 1
                    for (let n = 1; n <= maxColumns; ++n) {
                        const rows = Math.ceil(entries / n)
                        const w = Math.min(maxWidth / n, (maxHeight / rows - grid.captionHeight) * 16 / 9)
                        if (w > largest) {
                            largest = w
                            best = n
                        }
                    }
                    return best
                }
                readonly property int rows: Math.ceil(entries / columns)
                readonly property int visibleRows: Math.min(rows, Math.max(1, Math.floor(maxHeight / grid.cellHeight)))
                width: grid.cellWidth * columns + 2 * inset
                height: grid.cellHeight * visibleRows + footer.height + 2 * inset

                Facet {
                    anchors.fill: parent
                    color: Rice.surface
                    borderColor: Rice.line
                    borderWidth: Rice.border
                    size: Rice.size
                }

                GridView {
                    id: grid
                    anchors.top: parent.top
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.topMargin: frame.inset
                    width: parent.width - 2 * frame.inset
                    height: frame.visibleRows * cellHeight
                    clip: true
                    focus: true
                    model: tabBox.model
                    currentIndex: tabBox.currentIndex
                    onCurrentIndexChanged: {
                        if (currentIndex >= 0 && currentIndex < count) {
                            tabBox.currentIndex = currentIndex
                        }
                    }

                    readonly property int captionHeight: frame.unit * 2 + frame.gap
                    cellWidth: Math.floor(Math.max(frame.minWidth, Math.min(
                        frame.maxWidth / frame.columns, frame.unit * (count <= 1 ? 22 : 17),
                        (frame.maxHeight / frame.rows - captionHeight) * 16 / 9)))
                    // Allow a little letterboxing before introducing scrolling.
                    cellHeight: Math.min(frame.maxHeight, Math.floor(cellWidth * 9 / 16) + captionHeight,
                                         Math.max(frame.unit * 6, Math.floor(frame.maxHeight / frame.rows)))

                    keyNavigationWraps: true
                    highlightMoveDuration: 0
                    boundsBehavior: Flickable.StopAtBounds
                    snapMode: GridView.SnapToRow
                    PlasmaComponents.ScrollBar.vertical: PlasmaComponents.ScrollBar {}

                    // While the switcher closes its parts go one by one, hence the question marks.
                    delegate: MouseArea {
                        id: tile
                        required property int index
                        required property var model
                        readonly property bool selected: GridView.isCurrentItem
                        width: (grid?.cellWidth ?? 0)
                        height: (grid?.cellHeight ?? 0)
                        hoverEnabled: true
                        focus: selected
                        Accessible.name: model.caption
                        Accessible.role: Accessible.ListItem
                        Accessible.selected: selected
                        Accessible.onPressAction: tabBox.model.activate(index)
                        onClicked: tabBox.model.activate(index)

                        Facet {
                            id: plate
                            anchors.fill: parent
                            anchors.margins: (frame?.gap ?? 0) / 2
                            color: tile.selected ? Rice.selected : tile.containsMouse ? Rice.raised : Rice.base
                            borderColor: tile.selected ? Kirigami.Theme.focusColor : Rice.line
                            borderWidth: tile.selected ? Math.max(2, Rice.border) : Rice.border
                            size: Rice.sizeSmall
                        }

                        KWin.WindowThumbnail {
                            anchors.fill: plate
                            anchors.margins: (frame?.gap ?? 0)
                            anchors.bottomMargin: (grid?.captionHeight ?? 0)
                            wId: tile.model.windowId
                        }

                        RowLayout {
                            anchors.left: plate.left
                            anchors.right: plate.right
                            anchors.bottom: plate.bottom
                            anchors.margins: (frame?.gap ?? 0)
                            spacing: (frame?.gap ?? 0)

                            Kirigami.Icon {
                                implicitWidth: Kirigami.Units.iconSizes.smallMedium
                                implicitHeight: implicitWidth
                                source: tile.model.icon
                            }
                            PlasmaComponents.Label {
                                Layout.fillWidth: true
                                text: tile.model.caption
                                textFormat: Text.PlainText
                                elide: Text.ElideRight
                                font.weight: tile.selected ? Font.DemiBold : Font.Normal
                            }
                        }

                        PlasmaComponents.Button {
                            id: closeButton
                            anchors.top: plate.top
                            anchors.right: plate.right
                            width: Math.max(implicitWidth, (frame?.unit ?? 0) * 2.5)
                            height: width
                            visible: tile.model.closeable && typeof tabBox.model.close === "function"
                                && (tile.containsMouse || hovered || Kirigami.Settings.tabletMode
                                    || Kirigami.Settings.hasTransientTouchInput)
                            icon.name: "window-close-symbolic"
                            Accessible.name: i18nd("kwin", "Close")
                            onClicked: tabBox.model.close(tile.index)
                        }
                    }
                }

                RowLayout {
                    id: footer
                    anchors.top: grid.bottom
                    anchors.left: grid.left
                    anchors.right: grid.right
                    height: grid.count > 1 ? (frame?.unit ?? 0) * 2 : 0
                    visible: height > 0
                    spacing: (frame?.gap ?? 0)

                    PlasmaComponents.Label {
                        Layout.fillWidth: true
                        text: grid.currentItem?.Accessible.name ?? ""
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                    }
                    PlasmaComponents.Label {
                        text: (grid.currentIndex + 1) + " / " + grid.count
                        color: Rice.muted
                    }
                }

                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: grid.width
                    icon.source: "edit-none"
                    text: i18ndc("kwin", "@info:placeholder no entries in the task switcher", "No open windows")
                    visible: grid.count === 0
                }

                Keys.onLeftPressed: grid.moveCurrentIndexLeft()
                Keys.onRightPressed: grid.moveCurrentIndexRight()
                Keys.onUpPressed: grid.moveCurrentIndexUp()
                Keys.onDownPressed: grid.moveCurrentIndexDown()
            }

            // Avoid a fatal error on graphics reset.
            onSceneGraphError: () => {}
        }
    }
}
