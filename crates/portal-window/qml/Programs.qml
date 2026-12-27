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
    // Somebody has picked one.
    signal said()

    property var choices: what.choices
    property var known: ({programs: [], usual: "", about: "", hasStore: false})
    property bool isRemembered: false
    // Gets the keyboard
    readonly property Item first: search
    // Has to be a program that is still there, and that can be seen.
    readonly property bool fits: list.currentIndex >= 0 && list.currentIndex < shown.length
    readonly property bool isEmpty: false
    readonly property bool hasFitting: known.programs.some(p => p.fits)
    property bool showsAll: false
    readonly property var shown: sorted(search.text)

    function load() { known = JSON.parse(Talk.programs(what.opens, JSON.stringify(choices))) }

    function reply(): var { return {name: shown[list.currentIndex]?.id ?? "", kind: isRemembered ? what.opens : ""} }

    function matches(program: var, words: string): bool {
        const part = words.toLowerCase()
        const ending = words.slice(words.lastIndexOf(".") + 1)
        return program.words.some(w => w.toLowerCase().includes(part)) || program.endings.some(e => e === words || e === ending)
    }

    // The usual one comes first, then those whose name has the words in it, the last one, and those for this kind of file.
    function sorted(words: string): var {
        const rank = p => [p.id === known.usual, words.length > 0 && p.name.toLowerCase().includes(words.toLowerCase()), p.id === what.last, p.fits]
        const all = known.programs.filter(p => (showsAll || !hasFitting || p.fits) && (words.length === 0 || matches(p, words)))
        return all.map(p => [rank(p), p]).sort(([a, p], [b, q]) => {
            const other = a.findIndex((yes, i) => yes !== b[i])
            return other >= 0 ? (a[other] ? -1 : 1) : p.name.localeCompare(q.name)
        }).map(([rank, p]) => p)
    }

    spacing: Kirigami.Units.largeSpacing

    Component.onCompleted: {
        Talk.watch(Talk)
        load()
    }

    Connections {
        target: Talk
        function onOffered(choices: string) {
            if (choices.length > 0) {
                page.choices = JSON.parse(choices)
            }
            page.load()
        }
    }

    QQC2.CheckBox {
        Layout.fillWidth: true
        text: page.what.remember.replace("%1", () => page.known.about).replace(/&/g, "&&")
        visible: page.what.opens.length > 0
        onToggled: page.isRemembered = checked
    }

    RowLayout {
        spacing: Kirigami.Units.smallSpacing

        Kirigami.SearchField {
            id: search

            Layout.fillWidth: true
            // It would say that this is accepted a moment after each letter.
            autoAccept: false
            // Whoever looks for something looks at all of them.
            onTextChanged: {
                page.showsAll = page.showsAll || text.length > 0
                list.currentIndex = text.length > 0 && page.shown.length === 1 ? 0 : -1
            }
            onAccepted: if (page.fits) page.said()
            Keys.onDownPressed: {
                list.currentIndex = 0
                list.forceActiveFocus()
            }
        }

        QQC2.Button {
            icon.name: "view-more-symbolic"
            text: page.what.all
            checkable: true
            checked: page.showsAll
            visible: page.hasFitting
            onToggled: page.showsAll = checked
        }
    }

    QQC2.ScrollView {
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(Math.max(list.contentHeight, Kirigami.Units.gridUnit * 8), Kirigami.Units.gridUnit * 22)

        GridView {
            id: list

            readonly property int size: Kirigami.Units.iconSizes.huge

            clip: true
            activeFocusOnTab: true
            currentIndex: -1
            cellWidth: Math.floor(width / Math.max(Math.floor(width / (size + Kirigami.Units.gridUnit * 4)), 2))
            cellHeight: size + Kirigami.Units.gridUnit * 5
            model: page.shown
            onModelChanged: if (currentIndex >= count) currentIndex = -1
            onActiveFocusChanged: if (activeFocus && currentIndex < 0) currentIndex = 0
            Keys.onReturnPressed: event => { if (page.fits && !event.isAutoRepeat) page.said() }
            Keys.onEnterPressed: event => { if (page.fits && !event.isAutoRepeat) page.said() }

            delegate: QQC2.ItemDelegate {
                id: program

                required property var modelData
                required property int index
                readonly property string mark: modelData.id === page.known.usual ? page.what.usual_mark : modelData.id === page.what.last ? page.what.last_mark : ""

                width: list.cellWidth
                height: list.cellHeight
                highlighted: GridView.isCurrentItem
                Accessible.name: modelData.name
                Accessible.description: mark
                onClicked: {
                    list.currentIndex = index
                    page.said()
                }

                contentItem: ColumnLayout {
                    spacing: Kirigami.Units.smallSpacing

                    Kirigami.Icon {
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: list.size
                        Layout.preferredHeight: list.size
                        source: program.modelData.icon
                        fallback: "application-x-executable"
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        Layout.fillHeight: program.mark.length === 0
                        text: program.modelData.name
                        textFormat: Text.PlainText
                        font.bold: program.modelData.id === page.known.usual
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: program.mark.length > 0 ? 1 : 2
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        text: program.mark
                        textFormat: Text.PlainText
                        font: Kirigami.Theme.smallFont
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: 2
                        visible: text.length > 0
                    }
                }
            }

            QQC2.Label {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.gridUnit * 4
                text: search.text.length > 0 ? page.what.no_match : page.what.nothing
                textFormat: Text.PlainText
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                elide: Text.ElideRight
                maximumLineCount: 5
                visible: list.count === 0
            }
        }
    }

    QQC2.Button {
        text: page.what.more
        icon.name: "plasmadiscover"
        visible: page.known.hasStore
        onClicked: Talk.findMore(page.what.opens)
    }
}
