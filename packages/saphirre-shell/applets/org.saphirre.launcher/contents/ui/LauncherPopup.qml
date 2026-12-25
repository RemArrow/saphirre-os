// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.coreaddons as KCoreAddons
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PC3
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.plasmoid
import org.kde.plasma.private.sessions as Sessions
import Saphirre.Desktop

FocusScope {
    id: popup

    required property PlasmoidItem launcher
    readonly property bool searching: search.text !== ""
    readonly property int tile: Kirigami.Units.gridUnit * 6
    property int category: Plasmoid.configuration.startWithAll ? 1 : 0

    readonly property bool rtl: Application.layoutDirection === Qt.RightToLeft
    // As many as wanted, or as fit on this screen.
    readonly property int aside: rail.width + Kirigami.Units.largeSpacing * 3
    readonly property int above: header.height + footer.height + Kirigami.Units.largeSpacing * 2
    readonly property int columns: Math.max(3, Math.min(Plasmoid.configuration.columns, Math.floor((launcher.Screen.width * 0.94 - aside) / tile)))
    readonly property int rows: Math.max(2, Math.min(Plasmoid.configuration.rows, Math.floor((launcher.Screen.height * 0.86 - above) / tile)))

    Layout.minimumWidth: aside + tile * columns
    Layout.minimumHeight: above + tile * rows
    Layout.preferredWidth: Layout.minimumWidth
    Layout.preferredHeight: Layout.minimumHeight
    Layout.maximumWidth: Layout.minimumWidth
    Layout.maximumHeight: Layout.minimumHeight

    function run(model, index: int, action: string, argument) {
        if (model.trigger(index, action, argument ?? null)) {
            launcher.expanded = false;
        }
    }

    function reset() {
        hits.pending = false;
        search.clear();
        category = Plasmoid.configuration.startWithAll ? 1 : 0;
        grid.currentIndex = -1;
        grid.positionViewAtBeginning();
        search.forceActiveFocus();
    }

    Connections {
        target: popup.launcher
        function onExpandedChanged() {
            if (popup.launcher.expanded) {
                popup.reset();
            }
        }
    }

    Component.onCompleted: {
        launcher.apps.refresh();
        reset();
    }

    Keys.onEscapePressed: searching ? search.clear() : launcher.expanded = false
    // Typing anywhere searches.
    Keys.onPressed: event => {
        if (!search.activeFocus && event.text.trim() !== "" && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) {
            search.text += event.text;
            search.forceActiveFocus();
            event.accepted = true;
        } else if (!search.activeFocus && event.key === Qt.Key_Backspace && searching) {
            search.text = search.text.slice(0, -1);
            search.forceActiveFocus();
            event.accepted = true;
        }
    }

    ItemMenu { id: menu; popup: popup }

    // Categories
    Facet {
        id: rail
        anchors.left: parent.left
        width: Kirigami.Units.gridUnit * 10
        height: parent.height
        color: Rice.raised
        size: Math.max(0, Rice.size - Rice.border)
        cuts: popup.rtl ? Facet.TopRight | Facet.BottomRight : Facet.TopLeft | Facet.BottomLeft

        ListView {
            id: categories
            anchors { fill: parent; margins: Kirigami.Units.smallSpacing; topMargin: Kirigami.Units.largeSpacing; bottomMargin: footer.height }
            clip: true
            model: popup.launcher.apps
            currentIndex: popup.searching ? -1 : popup.category
            keyNavigationEnabled: false
            activeFocusOnTab: true
            boundsBehavior: Flickable.StopAtBounds
            PC3.ScrollBar.vertical: PC3.ScrollBar {}
            Keys.onUpPressed: choose(-1)
            Keys.onDownPressed: choose(1)
            Keys.onRightPressed: if (!popup.rtl) grid.take()
            Keys.onLeftPressed: if (popup.rtl) grid.take()
            Keys.onReturnPressed: grid.take()

            function choose(step: int) {
                let at = popup.category + step;
                while (at >= 0 && at < count && !itemAtIndex(at)?.enabled) {
                    at += step;
                }
                if (at >= 0 && at < count) {
                    popup.category = at;
                    positionViewAtIndex(at, ListView.Contain);
                }
            }

            delegate: PC3.ItemDelegate {
                id: entry
                required property var model
                required property int index
                readonly property bool current: ListView.isCurrentItem

                width: ListView.view.width
                height: enabled ? implicitHeight : 0
                visible: enabled
                enabled: !model.isSeparator
                activeFocusOnTab: false
                topPadding: Math.round(Kirigami.Units.smallSpacing * 1.75)
                bottomPadding: topPadding
                leftPadding: Kirigami.Units.largeSpacing + 2
                rightPadding: Kirigami.Units.largeSpacing
                text: index === 0 ? i18n("Pinned") : model.display ?? ""
                icon.name: index === 0 ? "window-pin" : model.decoration ?? ""
                onClicked: {
                    search.clear();
                    popup.category = index;
                }
                background: Facet {
                    size: Rice.sizeSmall
                    color: entry.current ? Rice.selected : entry.hovered ? Rice.surface : Qt.alpha(Rice.surface, 0)
                    borderWidth: entry.current && categories.activeFocus ? Math.max(1, Rice.border) : 0
                    borderColor: Rice.focusColor
                    Rectangle {
                        visible: entry.current
                        color: Rice.focusColor
                        width: 2
                        anchors { left: parent.left; top: parent.top; bottom: parent.bottom; topMargin: Rice.sizeSmall + 2; bottomMargin: Rice.sizeSmall + 2 }
                    }
                }
            }
        }
    }

    // Search
    Item {
        id: header
        anchors { left: rail.right; right: parent.right; top: parent.top }
        height: search.height + Kirigami.Units.largeSpacing * 2

        PC3.TextField {
            id: search
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: Kirigami.Units.largeSpacing }
            height: Kirigami.Units.gridUnit * 2
            readonly property int beside: glass.width + Kirigami.Units.largeSpacing * 2
            leftPadding: popup.rtl ? Kirigami.Units.largeSpacing : beside
            rightPadding: popup.rtl ? beside : Kirigami.Units.largeSpacing
            focus: true
            placeholderText: i18n("Search apps, files and settings")
            Accessible.role: Accessible.EditableText
            Accessible.searchEdit: true
            onTextChanged: {
                hits.pending = false;
                patience.expired = false;
                patience.restart();
                popup.launcher.query = text;
                hits.currentIndex = 0;
            }
            Keys.onDownPressed: popup.searching ? hits.step(1) : grid.take()
            Keys.onUpPressed: if (popup.searching) hits.step(-1)
            onAccepted: if (popup.searching) hits.start()
            Keys.onMenuPressed: hits.openMenu()
            Keys.onPressed: event => {
                if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
                    hits.openMenu();
                    event.accepted = true;
                }
            }

            Kirigami.Icon {
                id: glass
                anchors { left: parent.left; leftMargin: Kirigami.Units.largeSpacing; verticalCenter: parent.verticalCenter }
                width: Kirigami.Units.iconSizes.small
                height: width
                source: "search-symbolic"
                color: Rice.muted
            }
            PC3.ToolButton {
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                visible: popup.searching
                icon.name: "edit-clear"
                text: i18ndc("kxmlgui6", "@action:button", "Clear")
                display: PC3.AbstractButton.IconOnly
                onClicked: { search.clear(); search.forceActiveFocus(); }
            }
        }
    }

    // Apps
    GridView {
        id: grid
        anchors { left: rail.right; right: parent.right; top: header.bottom; bottom: footer.top; leftMargin: Kirigami.Units.largeSpacing; rightMargin: Kirigami.Units.smallSpacing }
        visible: !popup.searching
        clip: true
        cellWidth: popup.tile
        cellHeight: popup.tile
        currentIndex: -1
        model: popup.category === 0 ? popup.launcher.apps.favoritesModel : popup.launcher.apps.modelForRow(popup.category)
        activeFocusOnTab: true
        boundsBehavior: Flickable.StopAtBounds
        PC3.ScrollBar.vertical: PC3.ScrollBar {}
        onModelChanged: currentIndex = -1
        Keys.onReturnPressed: if (currentIndex >= 0) popup.run(model, currentIndex, "", null)
        Keys.onEnterPressed: if (currentIndex >= 0) popup.run(model, currentIndex, "", null)
        Keys.onMenuPressed: if (currentItem) menu.open(currentItem)
        Keys.onLeftPressed: popup.rtl ? moveCurrentIndexLeft() : towardsRail()
        Keys.onRightPressed: popup.rtl ? towardsRail() : moveCurrentIndexRight()
        Keys.onUpPressed: currentIndex < popup.columns ? search.forceActiveFocus(Qt.BacktabFocusReason) : moveCurrentIndexUp()

        function towardsRail() {
            if (currentIndex % popup.columns === 0) {
                categories.forceActiveFocus(Qt.BacktabFocusReason);
            } else {
                popup.rtl ? moveCurrentIndexRight() : moveCurrentIndexLeft();
            }
        }
        function take() {
            if (count > 0) {
                currentIndex = Math.max(0, currentIndex);
                forceActiveFocus(Qt.TabFocusReason);
            }
        }

        delegate: AppTile {
            width: grid.cellWidth
            height: grid.cellHeight
            source: grid.model
            pinned: popup.category === 0
            onStarted: popup.run(grid.model, index, "", null)
            onMenuWanted: menu.open(this)
        }
        PlasmaExtras.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: grid.count === 0
            iconName: "window-pin"
            text: i18n("Nothing pinned yet")
            explanation: i18n("Right-click an app and choose Pin.")
        }
    }

    // Search results
    ListView {
        id: hits
        anchors { fill: grid }
        visible: popup.searching
        clip: true
        model: popup.launcher.results.count > 0 ? popup.launcher.results.modelForRow(0) : null
        currentIndex: 0
        boundsBehavior: Flickable.StopAtBounds
        PC3.ScrollBar.vertical: PC3.ScrollBar {}
        // Keep the best hit chosen while more results come in.
        onCountChanged: if (currentIndex < 0) currentIndex = 0

        function step(by: int) {
            currentIndex = Math.max(0, Math.min(count - 1, currentIndex + by));
            positionViewAtIndex(currentIndex, ListView.Contain);
        }
        // What Enter starts belongs to the text that is there now, so it waits for that search, but not for its slowest part.
        property bool pending: false
        function start() {
            if (popup.launcher.results.querying && !patience.expired) {
                pending = true;
            } else if (count > 0) {
                pending = false;
                popup.run(model, Math.max(0, currentIndex), "", null);
            }
        }
        function openMenu() {
            if (popup.searching && currentItem) {
                menu.open(currentItem);
            }
        }
        Connections {
            target: popup.launcher.results
            function onQueryingChanged() {
                if (hits.pending && !popup.launcher.results.querying) {
                    hits.start();
                }
            }
        }
        Timer {
            id: patience
            property bool expired: false
            interval: 600
            onTriggered: {
                expired = true;
                if (hits.pending) {
                    hits.start();
                }
            }
        }
        // The focus stays in the search field, so a screen reader has to be told.
        onCurrentItemChanged: if (popup.searching && currentItem) Qt.callLater(tell)
        function tell() {
            if (currentItem) {
                search.Accessible.announce(currentItem.Accessible.name);
            }
        }

        delegate: HitRow {
            width: hits.width - Kirigami.Units.largeSpacing
            source: hits.model
            current: ListView.isCurrentItem
            onStarted: popup.run(hits.model, index, "", null)
            onMenuWanted: menu.open(this)
            onPointed: hits.currentIndex = index
        }
        PlasmaExtras.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: hits.count === 0 && !popup.launcher.results.querying
            iconName: "edit-none"
            text: i18ndc("plasma_applet_org.kde.plasma.kickoff", "@info:status", "No matches")
        }
    }

    // Account and power
    Item {
        id: footer
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: Kirigami.Units.gridUnit * 3

        KCoreAddons.KUser { id: user }
        Sessions.SessionManagement { id: session }

        PC3.ToolButton {
            id: account
            anchors { left: parent.left; leftMargin: Kirigami.Units.smallSpacing; verticalCenter: parent.verticalCenter }
            width: rail.width - Kirigami.Units.smallSpacing * 2
            Accessible.name: user.fullName || user.loginName
            onClicked: { Qt.openUrlExternally("systemsettings:kcm_users"); popup.launcher.expanded = false; }
            contentItem: RowLayout {
                spacing: Kirigami.Units.smallSpacing
                Kirigami.Icon {
                    implicitWidth: Kirigami.Units.iconSizes.medium
                    implicitHeight: implicitWidth
                    source: String(user.faceIconUrl) || "user-identity"
                    fallback: "user-identity"
                }
                PC3.Label {
                    Layout.fillWidth: true
                    text: user.fullName || user.loginName
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }
            }
        }
        Row {
            anchors { right: parent.right; rightMargin: Kirigami.Units.largeSpacing; verticalCenter: parent.verticalCenter }
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: [
                    { icon: "system-lock-screen-symbolic", name: i18nd("libkicker", "Lock"), can: session.canLock, go: () => session.lock() },
                    { icon: "system-suspend-symbolic", name: i18ndc("libkicker", "Suspend to RAM", "Sleep"), can: session.canSuspend, go: () => session.suspend() },
                    { icon: "system-log-out-symbolic", name: i18nd("libkicker", "Log Out"), can: session.canLogout, go: () => session.requestLogout() },
                    { icon: "system-reboot-symbolic", name: i18nd("libkicker", "Restart"), can: session.canReboot, go: () => session.requestReboot() },
                    { icon: "system-shutdown-symbolic", name: i18nd("libkicker", "Shut Down"), can: session.canShutdown, go: () => session.requestShutdown() },
                ]
                PC3.ToolButton {
                    required property var modelData
                    visible: modelData.can
                    icon.name: modelData.icon
                    text: modelData.name
                    display: PC3.AbstractButton.IconOnly
                    PC3.ToolTip.text: text
                    PC3.ToolTip.visible: hovered || visualFocus
                    PC3.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onClicked: { popup.launcher.expanded = false; modelData.go(); }
                }
            }
        }
    }
}
