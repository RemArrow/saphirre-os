// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import Saphirre.Portal

ColumnLayout {
    id: page

    required property var what
    // Somebody has chosen, and has nothing more to say.
    signal said()

    property var cards: what.cards
    // Whatever is the only one at first needs no choice, but still a yes. What is the only one later was never seen as chosen.
    property var chosen: what.cards.length === 1 ? [what.cards[0].id] : []
    property var area: [0, 0, 0, 0]
    // Windows of these screens only, if any
    property var only: []
    readonly property var screens: cards.filter(card => card.screen.length > 0)
    readonly property int breadth: 42
    readonly property Item first: search
    readonly property bool fits: chosen.length > 0
    readonly property bool isEmpty: false
    // An area has to be drawn first.
    readonly property bool needsMore: chosen.includes("Region") && area[2] === 0

    function reply(): var { return {shared: chosen, area, size: what.sizes[sizes.currentIndex][1], remembers: remember.visible && remember.checked} }

    function more() {
        const window = page.Window.window
        picker.isOpen = true
        // It would be in the way.
        window.hide()
    }

    function choose(id: string) {
        area = [0, 0, 0, 0]
        chosen = !what.multiple ? [id] : chosen.includes(id) ? chosen.filter(other => other !== id) : [...chosen, id]
    }

    function isShown(card: var): bool {
        const words = search.text.toLowerCase()
        return (only.length === 0 || card.on.some(screen => only.includes(screen))) && card.name.toLowerCase().includes(words)
    }

    spacing: Kirigami.Units.largeSpacing

    Connections {
        target: Talk
        function onOffered(cards: string) {
            // Another screen can have the same place to plug it in.
            const before = page.cards
            const label = (all, id) => all.find(card => card.id === id)?.label
            page.cards = JSON.parse(cards)
            const rest = page.chosen.filter(id => page.cards.some(card => card.id === id) && label(page.cards, id) === label(before, id))
            if (rest.length !== page.chosen.length) {
                page.chosen = rest
            }
            page.only = page.only.filter(name => page.screens.some(card => card.screen === name))
        }
    }

    Area {
        id: picker

        help: page.what.help
        title: page.Window.window?.title ?? ""
        onPicked: area => {
            page.area = [area.x, area.y, area.width, area.height]
            page.said()
        }
        onAborted: {
            const window = page.Window.window
            window.show()
            Talk.begin(window)
        }
    }

    RowLayout {
        spacing: Kirigami.Units.largeSpacing

        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            visible: page.screens.length > 1

            Repeater {
                model: page.screens.length > 1 ? page.screens.map(card => [card.screen, card.label]) : []

                Kirigami.Chip {
                    required property var modelData

                    text: modelData[1]
                    closable: false
                    checked: page.only.includes(modelData[0])
                    onToggled: page.only = checked ? [...page.only, modelData[0]] : page.only.filter(name => name !== modelData[0])
                }
            }
        }

        Kirigami.SearchField {
            id: search

            Layout.fillWidth: true
            autoAccept: false
            // Whoever finds a single one has chosen it, but still has to say yes.
            onAccepted: {
                const found = page.cards.filter(page.isShown)
                if (page.fits && text.length === 0) {
                    page.said()
                } else if (found.length > 0 && !page.chosen.includes(found[0].id)) {
                    page.choose(found[0].id)
                } else if (found.length > 0) {
                    page.said()
                }
            }
        }
    }

    // Cards of one kind. Their pictures move, so the ones that stay must not begin anew when another one comes or goes.
    component Section: GridLayout {
        id: section

        // Names of what is outside aren't known in here.
        required property var list
        required property string kind
        readonly property var all: section.list.cards.filter(card => (["screen", "window"].find(kind => card[kind].length > 0) ?? "other") === kind)
        readonly property bool hasSome: all.some(section.list.isShown)

        function follow() {
            for (let i = model.count - 1; i >= 0; i--) {
                if (!all.some(card => card.id === model.get(i).name)) {
                    model.remove(i)
                }
            }
            all.forEach((card, at) => {
                let now = 0
                while (now < model.count && model.get(now).name !== card.id) {
                    now++
                }
                if (now === model.count) {
                    model.insert(at, {name: card.id})
                } else if (now !== at) {
                    model.move(now, at, 1)
                }
            })
        }

        Layout.fillWidth: true
        columns: 3
        uniformCellWidths: true
        columnSpacing: Kirigami.Units.largeSpacing
        rowSpacing: Kirigami.Units.largeSpacing
        visible: hasSome
        onAllChanged: follow()
        Component.onCompleted: follow()

        ListModel { id: model }

        Repeater {
            model: model

            QQC2.ItemDelegate {
                id: card

                required property string name
                readonly property var about: section.all.find(card => card.id === name) ?? ({name: "", more: "", icon: "", screen: "", window: ""})
                readonly property bool isChosen: section.list.chosen.includes(name)

                Layout.fillWidth: true
                Layout.preferredWidth: 1
                Layout.alignment: Qt.AlignTop
                visible: section.list.isShown(about)
                highlighted: isChosen
                Accessible.name: about.name
                Accessible.description: about.more
                Accessible.role: section.list.what.multiple ? Accessible.CheckBox : Accessible.RadioButton
                Accessible.checkable: true
                Accessible.checked: isChosen
                onClicked: section.list.choose(name)
                // Cards can move when another window opens. The second click only counts where the first one was.
                onDoubleClicked: if (isChosen) section.list.said()
                Keys.onReturnPressed: event => { if (!event.isAutoRepeat && isChosen) section.list.said(); else click() }
                Keys.onEnterPressed: event => { if (!event.isAutoRepeat && isChosen) section.list.said(); else click() }

                contentItem: ColumnLayout {
                    spacing: Kirigami.Units.smallSpacing

                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: Kirigami.Units.gridUnit * 7
                        visible: section.kind !== "other"

                        Kirigami.Icon {
                            anchors.centerIn: parent
                            width: Kirigami.Units.iconSizes.huge
                            height: width
                            source: card.about.icon
                            fallback: "application-x-executable"
                            visible: !(live.item?.isReady ?? false)
                        }

                        Loader {
                            id: live

                            anchors.fill: parent
                            asynchronous: true
                            Component.onCompleted: if (section.kind !== "other") setSource("Preview.qml", {screen: card.about.screen, window: card.about.window})
                        }
                    }

                    RowLayout {
                        spacing: Kirigami.Units.smallSpacing

                        Kirigami.Icon {
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                            Layout.alignment: Qt.AlignTop
                            source: card.isChosen ? "checkmark" : card.about.icon
                            fallback: "application-x-executable"
                        }

                        ColumnLayout {
                            spacing: 0

                            QQC2.Label {
                                Layout.fillWidth: true
                                text: card.about.name
                                textFormat: Text.PlainText
                                font.bold: card.isChosen
                                wrapMode: Text.Wrap
                                elide: Text.ElideRight
                                maximumLineCount: 2
                            }

                            QQC2.Label {
                                Layout.fillWidth: true
                                text: card.about.more
                                textFormat: Text.PlainText
                                font: Kirigami.Theme.smallFont
                                wrapMode: Text.Wrap
                                elide: Text.ElideRight
                                maximumLineCount: 3
                                visible: text.length > 0
                            }
                        }
                    }
                }
            }
        }
    }

    QQC2.ScrollView {
        id: scroll

        Layout.fillWidth: true
        // Everything around the list has to be in the window as well, also on a small screen.
        Layout.preferredHeight: Math.min(all.implicitHeight, Kirigami.Units.gridUnit * 26, (Screen.desktopAvailableHeight || Infinity) * 0.45)
        contentWidth: availableWidth
        background: null

        ColumnLayout {
            id: all

            width: scroll.availableWidth
            spacing: Kirigami.Units.largeSpacing

            Section {
                id: screenCards
                list: page
                kind: "screen"
            }

            Section {
                id: otherCards
                list: page
                kind: "other"
            }

            Kirigami.Heading {
                Layout.fillWidth: true
                level: 4
                text: page.what.windows
                textFormat: Text.PlainText
                visible: windowCards.hasSome && (screenCards.hasSome || otherCards.hasSome)
            }

            Section {
                id: windowCards
                list: page
                kind: "window"
            }
        }
    }

    RowLayout {
        spacing: Kirigami.Units.smallSpacing
        visible: page.chosen.includes("Virtual")

        QQC2.Label {
            text: page.what.size
            textFormat: Text.PlainText
        }

        QQC2.ComboBox {
            id: sizes

            model: page.what.sizes.map(([text]) => text)
            currentIndex: page.what.sizes.findIndex(([text, [width, height]]) => width === 1920 && height === 1080)
            Accessible.name: page.what.size
        }
    }

    QQC2.CheckBox {
        id: remember

        Layout.fillWidth: true
        text: page.what.remember.replace(/&/g, "&&")
        checked: true
        visible: page.what.remember.length > 0
    }
}
