import QtQuick
import QtQuick.Layouts
import Saphirre.Ui
import Saphirre.Installer

Page {
    id: page
    required property Engine engine
    required property var disk
    required property string mode
    required property string rootPart
    required property bool encrypted
    required property string username
    required property var bundleNames
    readonly property bool idle: engine.state !== "running" && engine.state !== "done"
    readonly property bool confirmed: sure.checked
    ready: idle && confirmed
    // The tick was for what was on screen then, not for another disk.
    readonly property string target: [disk?.id, mode, rootPart].join("|")
    onTargetChanged: sure.checked = false
    title: ({ running: qsTr("Installing Saphirre"), done: qsTr("Saphirre is installed"), failed: qsTr("The install didn't finish") })[engine.state]
           ?? qsTr("Ready to install")
    intro: ({ running: qsTr("You can keep using this session. Don't turn the computer off."),
              done: qsTr("Restart, and take out the USB stick when the screen goes dark."), failed: engine.message })[engine.state]
           ?? qsTr("Check this before you start.")

    component Row: RowLayout {
        id: row
        property string name
        property string value
        spacing: 4 * Theme.space
        Text {
            text: row.name; color: Theme.muted
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
            Layout.preferredWidth: 130
        }
        Text {
            text: row.value; color: Theme.text
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
            wrapMode: Text.Wrap
            Layout.fillWidth: true
        }
    }

    ColumnLayout {
        visible: page.idle
        Layout.fillWidth: true
        spacing: 2 * Theme.space
        Row { name: qsTr("Disk"); value: page.disk ? page.disk.model + " (" + page.disk.path + ")" : "" }
        Row { name: qsTr("Encryption"); value: page.encrypted ? qsTr("On") : qsTr("Off") }
        Row { name: qsTr("Account"); value: page.username }
        Row { name: qsTr("Extra software"); value: page.bundleNames.length ? page.bundleNames.join(", ") : qsTr("None") }
    }
    CutPanel {
        visible: page.idle
        Layout.fillWidth: true
        implicitHeight: note.implicitHeight + 2 * Theme.gutter
        lineColor: page.mode === "alongside" ? Theme.line : Theme.danger
        color: Theme.base
        Text {
            id: note
            x: Theme.gutter; y: Theme.gutter
            width: parent.width - 2 * Theme.gutter
            wrapMode: Text.Wrap
            color: page.mode === "alongside" ? Theme.text : Theme.danger
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
            text: {
                if (!page.disk) return ""
                if (page.mode === "alongside")
                    return qsTr("Only unused space is used. The partitions already on this disk stay as they are.")
                if (page.mode === "manual")
                    return qsTr("Everything on %1 will be deleted. This can't be undone.").arg(page.rootPart)
                const p = page.disk.partitions.map(p => p.label ? p.about + " \"" + p.label + "\"" : p.about)
                return p.length ? qsTr("Everything on this disk will be deleted: %1. This can't be undone.").arg(p.join(", "))
                                : qsTr("This disk will be erased. It looks empty.")
            }
        }
    }
    CutCheck {
        id: sure
        visible: page.idle
        text: page.mode === "alongside" ? qsTr("Yes, install Saphirre on this disk")
            : page.mode === "manual" ? qsTr("Yes, delete everything on %1").arg(page.rootPart)
            : qsTr("Yes, delete everything on %1").arg(page.disk ? page.disk.model : "")
    }

    ColumnLayout {
        visible: page.engine.state === "running"
        Layout.fillWidth: true
        spacing: 3 * Theme.space
        Text {
            text: page.engine.step_title; color: Theme.text
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
        }
        CutProgress {
            Layout.fillWidth: true
            indeterminate: page.engine.progress < 0
            value: Math.max(0, page.engine.progress)
        }
        Text {
            text: qsTr("Step %1 of %2").arg(page.engine.step_index).arg(page.engine.step_total); color: Theme.muted
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall
        }
    }
    Text {
        visible: !!page.engine.warnings && page.engine.state !== "idle"
        text: page.engine.warnings
        color: Theme.warning; wrapMode: Text.Wrap
        font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
        Layout.fillWidth: true
    }
}
