// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.Portal

Kirigami.AbstractApplicationWindow {
    id: root

    readonly property var ask: JSON.parse(Talk.ask)
    readonly property var pages: ({picture: "Picture", launcher: "Launcher", choices: "Choices", person: "Person", devices: "Devices", programs: "Programs", share: "Share", shot: "Screenshot", shortcuts: "Shortcuts"})
    readonly property int breadth: Kirigami.Units.gridUnit * (page.item?.breadth ?? 28)
    readonly property int fitting: Math.min(Math.ceil(column.implicitHeight) + 2 * column.anchors.margins, Screen.desktopAvailableHeight * 0.85 || Infinity)

    // One more thing to do after a yes. Then it's said.
    property bool isBusy: false

    // A click or a key that was on its way to another window doesn't mean yes.
    property bool isSeen: false
    property bool isSettled: false
    readonly property bool canAgree: isSeen && (page.item?.fits ?? true)

    function say(yes: bool) {
        if (yes && (page.item?.needsMore ?? false)) {
            if (canAgree) {
                page.item.more()
            }
        } else if (yes && ask.what.kind === "programs") {
            if (canAgree && !isBusy) {
                isBusy = true
                const {name, kind} = page.item.reply()
                Talk.choose(Talk, root, name, kind)
            }
        } else if (!yes || canAgree) {
            Talk.reply(JSON.stringify(Object.assign({yes}, page.item?.reply() ?? {})))
        }
    }

    title: ask.title
    flags: Qt.Dialog | Qt.WindowCloseButtonHint | Qt.WindowTitleHint | Qt.WindowSystemMenuHint
    modality: ask.modal ? Qt.WindowModal : Qt.NonModal
    width: breadth
    height: fitting
    minimumWidth: breadth
    maximumWidth: breadth
    minimumHeight: fitting
    maximumHeight: fitting
    onFittingChanged: {
        height = fitting
        fitLater.restart()
    }

    Component.onCompleted: {
        const name = pages[ask.what.kind]
        if (name) {
            page.setSource(name + ".qml", {what: ask.what})
        }
        // While the old limit was there, it couldn't grow.
        width = breadth
        Talk.begin(root)
        show()
        const first = page.item?.first ?? column
        first.forceActiveFocus()
    }
    onClosing: say(false)
    onActiveChanged: isSettled = false

    // If the focus comes back at the same moment, the compositor still answers with the old height.
    Timer {
        id: fitLater

        interval: 300
        onTriggered: root.height = root.fitting
    }
    Timer {
        interval: 500
        running: root.visible && !root.isSeen
        onTriggered: root.isSeen = true
    }
    Timer {
        interval: 500
        running: root.active && !root.isSettled
        onTriggered: root.isSettled = true
    }

    // While KDE's field for keys asks something in a window of its own, this one still counts as active, and would get the key
    // first. Then no focus is here.
    Shortcut {
        sequences: [StandardKey.Cancel]
        enabled: root.activeFocusItem !== null
        autoRepeat: false
        onActivated: root.say(false)
    }

    Kirigami.Separator {
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
        }
    }

    ColumnLayout {
        id: column

        anchors {
            fill: parent
            margins: Kirigami.Units.gridUnit
        }
        spacing: Kirigami.Units.gridUnit

        RowLayout {
            spacing: Kirigami.Units.gridUnit

            Kirigami.Icon {
                Layout.alignment: Qt.AlignTop
                Layout.preferredWidth: Kirigami.Units.iconSizes.huge
                Layout.preferredHeight: Kirigami.Units.iconSizes.huge
                source: root.ask.icon
                fallback: "dialog-question"
                visible: root.ask.icon.length > 0
            }

            // However much a program has to say, it can't push the buttons out of the window.
            ColumnLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Heading {
                    Layout.fillWidth: true
                    level: 3
                    text: root.ask.text
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    elide: Text.ElideRight
                    maximumLineCount: 5
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    text: root.ask.more
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    elide: Text.ElideRight
                    maximumLineCount: 10
                    visible: text.length > 0
                }

                // Who asks
                QQC2.Label {
                    Layout.fillWidth: true
                    text: root.ask.program
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                    elide: Text.ElideRight
                    maximumLineCount: 4
                    font: Kirigami.Theme.smallFont
                    color: Kirigami.Theme.disabledTextColor
                }
            }
        }

        QQC2.ScrollView {
            id: area

            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            visible: page.status === Loader.Ready && !page.item.isEmpty

            Loader {
                id: page

                width: area.availableWidth

                Connections {
                    target: page.item
                    ignoreUnknownSignals: true
                    function onSaid() { root.say(true) }
                }
            }
        }

        QQC2.DialogButtonBox {
            Layout.fillWidth: true
            padding: 0

            Answer {
                means: true
                isSettled: root.isSettled
                word: root.ask.yes || usual.standardButton(QQC2.DialogButtonBox.Ok).text
                icon.name: "dialog-ok"
                enabled: root.canAgree
                onSaid: root.say(true)
                QQC2.DialogButtonBox.buttonRole: QQC2.DialogButtonBox.AcceptRole
            }

            Answer {
                means: false
                word: root.ask.no || usual.standardButton(QQC2.DialogButtonBox.Cancel).text
                icon.name: "dialog-cancel"
                onSaid: root.say(false)
                QQC2.DialogButtonBox.buttonRole: QQC2.DialogButtonBox.RejectRole
            }
        }
    }

    // Has the usual words in the user's language.
    QQC2.DialogButtonBox {
        id: usual

        visible: false
        standardButtons: QQC2.DialogButtonBox.Ok | QQC2.DialogButtonBox.Cancel
    }
}
