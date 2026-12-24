// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.plasma.components as PC3
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.plasma.private.kicker as Kicker
import Saphirre.Desktop

PlasmoidItem {
    id: launcher

    readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
    property alias query: runner.query

    Plasmoid.icon: Plasmoid.configuration.icon
    toolTipMainText: expanded ? "" : i18n("Launcher")
    toolTipSubText: ""
    hideOnWindowDeactivate: true
    preferredRepresentation: compactRepresentation
    switchWidth: Kirigami.Units.gridUnit * 20
    switchHeight: Kirigami.Units.gridUnit * 20

    readonly property Kicker.RootModel apps: Kicker.RootModel {
        autoPopulate: false
        appletInterface: launcher
        appNameFormat: 0
        flat: true
        sorted: true
        showSeparators: false
        showTopLevelItems: true
        showAllApps: true
        showAllAppsCategorized: false
        showRecentApps: false
        showRecentDocs: false
        showPowerSession: false
        showFavoritesPlaceholder: true
        highlightNewlyInstalledApps: true

        Component.onCompleted: {
            // The same list as KDE's launchers, so pinned apps survive switching between them.
            favoritesModel.initForClient("org.kde.plasma.kickoff.favorites.instance-" + Plasmoid.id);
            if (!Plasmoid.configuration.pinnedSetUp) {
                if (favoritesModel.count < 1) {
                    favoritesModel.portOldFavorites(Plasmoid.configuration.pinned);
                }
                Plasmoid.configuration.pinnedSetUp = true;
            }
        }
    }
    readonly property Kicker.RunnerModel results: Kicker.RunnerModel {
        id: runner
        appletInterface: launcher
        mergeResults: true
        favoritesModel: launcher.apps.favoritesModel
    }
    // KDE's session menu needs no copy of its rules here: each action knows whether it is allowed.
    readonly property Kicker.ProcessRunner processes: Kicker.ProcessRunner {}

    compactRepresentation: MouseArea {
        id: button

        property bool wasOpen: false
        readonly property bool named: !launcher.vertical && label.text !== ""

        Layout.minimumWidth: launcher.vertical ? 0 : named ? row.implicitWidth + Kirigami.Units.largeSpacing * 2 : height * 1.15
        Layout.minimumHeight: launcher.vertical ? width : 0
        Layout.maximumWidth: launcher.vertical ? Infinity : Layout.minimumWidth
        Layout.maximumHeight: launcher.vertical ? Layout.minimumHeight : Infinity
        hoverEnabled: true
        activeFocusOnTab: true
        Accessible.name: i18n("Launcher")
        Accessible.role: Accessible.Button
        Accessible.onPressAction: launcher.expanded = !launcher.expanded
        Keys.onReturnPressed: launcher.expanded = true
        Keys.onSpacePressed: launcher.expanded = true
        onPressed: wasOpen = launcher.expanded
        onClicked: launcher.expanded = !wasOpen

        Facet {
            anchors { fill: parent; margins: 3 }
            size: Rice.sizeSmall
            color: launcher.expanded ? Rice.accent : button.containsMouse || button.activeFocus ? Rice.raised : Qt.alpha(Rice.raised, 0)
            Behavior on color { ColorAnimation { duration: Rice.fast } }
        }
        RowLayout {
            id: row
            anchors.centerIn: parent
            spacing: Kirigami.Units.smallSpacing
            Kirigami.Icon {
                readonly property int side: Math.min(button.named || !launcher.vertical ? button.height : button.width, 64) * 0.62
                source: Plasmoid.configuration.icon
                implicitWidth: side
                implicitHeight: side
                isMask: /-symbolic$/.test(String(source))
                color: launcher.expanded ? Rice.accentText : Rice.text
            }
            PC3.Label {
                id: label
                visible: button.named
                text: Plasmoid.configuration.label
                textFormat: Text.PlainText
                color: launcher.expanded ? Rice.accentText : Rice.text
            }
        }
    }

    fullRepresentation: LauncherPopup { launcher: launcher }

    Plasmoid.contextualActions: [
        PlasmaCore.Action {
            text: i18ndc("plasma_applet_org.kde.plasma.kickoff", "@action:inmenu launches kmenuedit", "Edit Applications…")
            icon.name: "kmenuedit"
            onTriggered: launcher.processes.runMenuEditor()
        }
    ]

    Component.onCompleted: Plasmoid.activationTogglesExpanded = true
}
