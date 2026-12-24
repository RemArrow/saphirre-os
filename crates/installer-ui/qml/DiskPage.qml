pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Saphirre.Ui

Page {
    id: page
    required property var info
    property int chosen: -1
    readonly property var disk: chosen >= 0 ? info.disks[chosen] : null
    readonly property real minimum: 30 * 1024 * 1024 * 1024
    readonly property bool roomBeside: info.uefi && !!disk && disk.table === "gpt" && !!disk.largest_free && disk.largest_free.size >= minimum
    // Windows moves its own files out of the way safely, also with BitLocker. A tool from outside can't, and one that gets
    // interrupted leaves a disk that Windows has to repair.
    readonly property bool roomPossible: info.uefi && !!disk && !roomBeside && disk.table === "gpt" && disk.size >= 2 * minimum
                                         && disk.partitions.some(p => p.size >= minimum)
    readonly property bool hasWindows: !!disk && disk.partitions.some(p => p.fstype === "ntfs" || p.fstype === "BitLocker")
    property bool explained: false
    property bool advanced: false
    readonly property string mode: manual.checked ? "manual" : beside.checked ? "alongside" : "erase"
    readonly property string rootPart: rootBox.currentValue ?? ""
    readonly property string bootPart: bootBox.currentValue ?? ""
    readonly property string passphrase: encrypt.checked ? pass.text : ""
    readonly property bool passOk: !encrypt.checked || (pass.text.length >= 8 && pass.text === again.text)
    ready: !!disk && passOk && (mode !== "alongside" || roomBeside)
           && (mode !== "manual" || (!!rootPart && !!bootPart && rootPart !== bootPart))
    title: qsTr("Where should Saphirre go?")
    intro: info.disks.length ? qsTr("Nothing changes until you confirm on the last screen.")
                             : qsTr("No disk was found. Connect one and go back to look again.")

    function size(bytes) {
        return bytes >= 1e12 ? (bytes / 1e12).toFixed(1) + " TB" : Math.round(bytes / 1e9) + " GB"
    }
    function contents(d) {
        if (d.blocked) return d.blocked
        if (!d.partitions.length) return qsTr("Empty")
        const names = d.partitions.map(p => p.about)
        return qsTr("Has: %1").arg(names.filter((n, i) => names.indexOf(n) === i).join(", "))
    }
    function parts(filter) {
        if (!disk) return []
        return disk.partitions.filter(filter).map(p => ({
            value: p.path,
            text: p.path.replace("/dev/", "") + "  " + size(p.size) + "  " + (p.label || p.about)
        }))
    }
    onDiskChanged: { erase.checked = true; advanced = false; explained = false }
    Component.onCompleted: {
        const usable = info.disks.map((d, i) => i).filter(i => !info.disks[i].blocked)
        if (usable.length === 1) chosen = usable[0]
    }

    Repeater {
        model: page.info.disks
        ChoiceCard {
            required property var modelData
            required property int index
            exclusive: true
            title: modelData.model
            detail: page.contents(modelData)
            badge: page.size(modelData.size)
            enabled: !modelData.blocked
            checked: page.chosen === index
            onClicked: { page.chosen = index; checked = Qt.binding(() => page.chosen === index) }
            Layout.fillWidth: true
        }
    }

    ColumnLayout {
        visible: !!page.disk
        spacing: Theme.space
        CutRadio { id: erase; checked: true; text: qsTr("Erase this disk and use all of it") }
        CutRadio {
            id: beside
            enabled: page.roomBeside
            text: page.roomBeside
                ? qsTr("Install alongside what's there, in %1 of unused space").arg(page.size(page.disk.largest_free.size))
                : !page.info.uefi ? qsTr("Install alongside what's there (needs a computer that starts in UEFI mode)")
                : page.disk?.table === "gpt" || !page.disk?.partitions.length ? qsTr("Install alongside what's there (needs 30 GB of unused space)")
                : qsTr("Install alongside what's there (needs a disk with a GPT partition table)")
        }
        CutButton {
            visible: page.roomPossible && !page.explained
            text: qsTr("How to make room")
            Layout.leftMargin: 8 * Theme.space
            onClicked: { page.explained = true; how.forceActiveFocus() }
        }
        Text {
            id: how
            visible: page.roomPossible && page.explained
            text: page.hasWindows
                ? qsTr("Windows can make room by itself, and your files stay where they are:\n\n"
                     + "1.  Start Windows. Right-click the Start button and pick Disk Management.\n"
                     + "2.  Right-click the largest partition, usually C:, and pick Shrink Volume.\n"
                     + "3.  Enter 100000 MB, or at least 35000, and click Shrink. Leave the new space empty.\n"
                     + "4.  Shut Windows down and start this installer again.\n\n"
                     + "Does Windows offer too little? Open Terminal as administrator, run  powercfg /h off , restart, and try again.")
                : qsTr("Make a backup first. Then make a partition at least 35 GB smaller with the disk program of the system that is there, "
                     + "leave the new space empty, and start this installer again.")
            color: Theme.text; font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
            wrapMode: Text.Wrap
            Accessible.role: Accessible.StaticText
            Accessible.name: text
            Layout.fillWidth: true
            Layout.leftMargin: 8 * Theme.space
        }
        CutRadio { id: manual; visible: page.advanced; text: qsTr("Choose partitions myself") }
    }

    ColumnLayout {
        visible: page.mode === "manual"
        Layout.fillWidth: true
        Layout.leftMargin: 8 * Theme.space
        spacing: 2 * Theme.space
        Text {
            text: qsTr("System partition. Everything on it will be deleted.")
            color: Theme.danger; font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall
        }
        CutCombo {
            id: rootBox
            textRole: "text"; valueRole: "value"
            model: page.parts(p => p.size >= page.minimum)
            Accessible.name: qsTr("System partition")
            Layout.fillWidth: true
        }
        Text {
            text: qsTr("Boot partition (FAT32, 1 GB or more). Files on it are kept.")
            color: Theme.muted; font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall
        }
        CutCombo {
            id: bootBox
            textRole: "text"; valueRole: "value"
            model: page.parts(p => p.fstype === "vfat")
            Accessible.name: qsTr("Boot partition")
            Layout.fillWidth: true
        }
    }

    ColumnLayout {
        visible: !!page.disk
        Layout.fillWidth: true
        spacing: 2 * Theme.space
        CutCheck { id: encrypt; text: qsTr("Encrypt the disk with a password"); onToggled: if (checked) Qt.callLater(() => pass.forceActiveFocus()) }
        RowLayout {
            visible: encrypt.checked
            spacing: 3 * Theme.space
            Layout.leftMargin: 8 * Theme.space
            CutField {
                id: pass
                label: qsTr("Disk password")
                echoMode: TextInput.Password
                error: text && text.length < 8 ? qsTr("Use at least 8 characters.") : ""
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
            }
            CutField {
                id: again
                label: qsTr("Repeat it")
                echoMode: TextInput.Password
                error: text && text !== pass.text ? qsTr("The passwords don't match.") : ""
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
            }
        }
        Text {
            visible: encrypt.checked
            text: qsTr("You'll type this every time the computer starts. If you forget it, your files can't be recovered.")
            color: Theme.warning
            font.family: Theme.fontFamily; font.pixelSize: Theme.sizeSmall
            wrapMode: Text.Wrap
            Layout.fillWidth: true
            Layout.leftMargin: 8 * Theme.space
        }
    }
    CutButton {
        visible: !!page.disk && !page.advanced && page.info.uefi
        text: qsTr("Advanced")
        onClicked: page.advanced = true
    }
}
