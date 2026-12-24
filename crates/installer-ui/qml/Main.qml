import QtQuick
import QtQuick.Layouts
import QtQuick.Window
import Saphirre.Ui
import Saphirre.Installer

Window {
    id: win
    width: 1000
    // Leaves room for the panel on small laptop screens.
    height: Math.max(minimumHeight, Math.min(700, Screen.height - 130))
    minimumWidth: 760
    minimumHeight: 560
    visible: true
    title: qsTr("Install Saphirre")
    color: Theme.base
    property int step: 0
    property var info: null
    readonly property bool busy: backend.state === "running"
    readonly property bool finished: backend.state === "done"
    readonly property Page page: pages.count ? pages.itemAt(step)?.item ?? null : null
    onStepChanged: Qt.callLater(() => win.page?.enter())
    onClosing: close => { if (busy) close.accepted = false }

    Engine {
        id: backend
        state: "idle"
        onProbeChanged: win.info = JSON.parse(probe)
        Component.onCompleted: load()
    }

    function item(i) { return pages.itemAt(i)?.item ?? null }
    function config() {
        const w = item(0), d = item(1), a = item(2), b = item(3)
        const c = {
            disk: d.disk.path, disk_id: d.disk.id, mode: d.mode,
            locale: w.locale, layout: w.layout, variant: w.variant, timezone: w.timezone,
            full_name: a.fullName, username: a.username, password: a.password, hostname: a.hostname,
            autologin: a.autologin, bundles: b.chosen
        }
        if (d.mode === "manual") c.manual = { root: d.rootPart, esp: d.bootPart }
        if (d.passphrase) c.encryption = d.passphrase
        return JSON.stringify(c)
    }
    function next() {
        if (!page || !page.ready) return
        if (step < 4) { step++; return }
        const c = config(), wrong = backend.config_problem(c)
        if (wrong) { backend.message = wrong; backend.state = "failed" }
        else backend.start(c)
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 252
            color: Theme.surface
            Image {
                id: mark
                x: 24; y: 28
                source: "file:///usr/share/saphirre/logo/saphirre.svg"
                sourceSize: Qt.size(56, 56)
            }
            StepRail {
                x: 24
                anchors.top: mark.bottom
                anchors.topMargin: 32
                steps: [qsTr("Language"), qsTr("Disk"), qsTr("Account"), qsTr("Software"), qsTr("Install")]
                current: win.finished ? 5 : win.step
                // Going back is always fine; going ahead happens one checked step at a time.
                onStepRequested: index => { if (index < win.step && !win.busy && !win.finished) win.step = index }
            }
            Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: Theme.line }
        }
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.margins: 32
            spacing: 4 * Theme.space

            Text {
                visible: !win.info
                Layout.fillWidth: true
                Layout.fillHeight: true
                wrapMode: Text.Wrap
                text: backend.probe_error ? qsTr("Couldn't look at this computer's disks: %1").arg(backend.probe_error)
                                         : qsTr("Looking at this computer...")
                color: backend.probe_error ? Theme.danger : Theme.muted
                font.family: Theme.fontFamily; font.pixelSize: Theme.sizeBody
            }
            Repeater {
                id: pages
                model: win.info ? [welcome, disks, account, bundles, install] : []
                Loader {
                    required property var modelData
                    required property int index
                    sourceComponent: modelData
                    visible: index === win.step
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                }
            }
            RowLayout {
                visible: !!win.info && !win.busy
                spacing: 3 * Theme.space
                Item { Layout.fillWidth: true }
                CutButton {
                    text: qsTr("Back")
                    visible: win.step > 0 && !win.finished
                    onClicked: {
                        win.step--
                        // Look again, in case a disk was connected.
                        if (win.step === 0) backend.load()
                    }
                }
                CutButton {
                    visible: !win.finished
                    kind: win.step < 4 ? "primary" : win.item(1)?.mode === "alongside" ? "primary" : "danger"
                    text: win.step < 4 ? qsTr("Continue") : backend.state === "failed" ? qsTr("Try again") : qsTr("Install")
                    enabled: !!win.page && win.page.ready
                    onClicked: win.next()
                }
                CutButton { visible: win.finished; kind: "primary"; text: qsTr("Restart now"); onClicked: backend.restart() }
            }
        }
    }

    Component { id: welcome; WelcomePage { info: win.info } }
    Component { id: disks; DiskPage { info: win.info } }
    Component { id: account; AccountPage { engine: backend } }
    Component { id: bundles; BundlesPage { info: win.info } }
    Component {
        id: install
        InstallPage {
            readonly property var d: win.item(1)
            engine: backend
            disk: d?.disk ?? null
            mode: d?.mode ?? "erase"
            rootPart: d?.rootPart ?? ""
            encrypted: !!d?.passphrase
            username: win.item(2)?.username ?? ""
            bundleNames: win.info.bundles.filter(b => (win.item(3)?.chosen ?? []).includes(b.id)).map(b => b.name)
        }
    }
}
