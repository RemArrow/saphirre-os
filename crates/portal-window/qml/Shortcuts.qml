// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls as QQC2
import org.kde.kcmutils as KCMUtils
import org.kde.kirigami as Kirigami
import org.kde.kquickcontrols as KQuickControls
import Saphirre.Portal

ColumnLayout {
    id: page

    required property var what
    readonly property string none: "[0,0,0,0]"
    readonly property var usual: what.all.map(([text, trigger]) => Talk.proposal(trigger))
    // What each has now, and what these keys do already
    property var chosen: usual.slice()
    property var takers: chosen.map(keys => JSON.parse(Talk.taker(keys)))
    readonly property bool fits: chosen.every((keys, i) => takers[i].action === undefined && !isTwice(keys))
    readonly property bool isEmpty: false

    function reply(): var { return {keys: chosen.map(keys => JSON.parse(keys)), usual: usual.map(keys => JSON.parse(keys))} }

    function isTwice(keys: string): bool { return keys !== none && chosen.indexOf(keys) !== chosen.lastIndexOf(keys) }

    function choose(index: int, keys: string) {
        takers = takers.map((taker, i) => i === index ? JSON.parse(Talk.taker(keys)) : taker)
        chosen = chosen.map((old, i) => i === index ? keys : old)
    }

    function problem(index: int): string {
        const [taker, keys] = [takers[index], chosen[index]]
        const fill = (text, ...words) => text.replace(/%([12])/g, (all, n) => words[n - 1] ?? all)
        if (taker.action !== undefined) {
            return fill(what.taken, taker.action, taker.program)
        }
        // Nobody can agree to this, so it has to be said first.
        if (isTwice(keys)) {
            return fill(what.several, Qt.locale().createSeparatedList(what.all.filter((one, i) => chosen[i] === keys).map(([text]) => text)))
        }
        return taker.usual !== undefined ? fill(what.usual, taker.usual) : ""
    }

    spacing: Kirigami.Units.largeSpacing

    QQC2.ScrollView {
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(list.contentHeight, Kirigami.Units.gridUnit * 20)
        // Without a frame around all lines when one of them has the focus
        background: null

        ListView {
            id: list

            clip: true
            spacing: Kirigami.Units.largeSpacing
            model: page.what.all

            delegate: ColumnLayout {
                id: shortcut

                required property var modelData
                required property int index

                width: ListView.view.width
                spacing: Kirigami.Units.smallSpacing

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: shortcut.modelData[0]
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: 3
                    }

                    KQuickControls.KeySequenceItem {
                        showCancelButton: true
                        keySequence: Talk.keys(page.chosen[shortcut.index])
                        onKeySequenceModified: page.choose(shortcut.index, Talk.numbers(keySequence))
                    }
                }

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    visible: problem.text.length > 0

                    Kirigami.Icon {
                        Layout.alignment: Qt.AlignTop
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        source: "data-warning"
                    }

                    QQC2.Label {
                        id: problem

                        Layout.fillWidth: true
                        text: page.problem(shortcut.index)
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: 5
                        font: Kirigami.Theme.smallFont
                    }
                }
            }
        }
    }

    QQC2.Button {
        text: page.what.others
        icon.name: "systemsettings"
        visible: page.what.program.length > 0
        onClicked: KCMUtils.KCMLauncher.openSystemSettings("kcm_keys", page.what.program)

        QQC2.ToolTip.text: page.what.others_hint
        QQC2.ToolTip.visible: hovered
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
    }
}
