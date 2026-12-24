pragma ComponentBehavior: Bound
import QtQuick
import Saphirre.Ui

Window {
    id: window
    width: 1440
    height: page.height
    visible: true
    title: "Saphirre • Components"
    color: Theme.base
    readonly property bool capture: Qt.application.arguments.includes("--capture")
    Component.onCompleted: Theme.dark = !Qt.application.arguments.includes("--light")

    // Freeze the same frame inputs that the controls bind to pointer and focus events.
    function pose(widget, i) {
        const frame = widget.background
        if (i === 1) frame.hot = true
        if (i === 2) frame.held = true
        if (i === 3) frame.focused = true
        if (i === 4) widget.enabled = false
    }

    component Label: Text {
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeBody
        color: Theme.text
    }
    component Eyebrow: Label {
        font.pixelSize: Theme.sizeSmall
        font.letterSpacing: 1.5
        font.weight: Font.Bold
        color: Theme.focus
    }

    Rectangle {
        id: page
        width: window.width
        height: footer.y + footer.height + 56
        color: Theme.base
        Image {
            anchors.right: parent.right
            width: 496; height: 204
            sourceSize.width: 1120
            source: Theme.dark ? "wallpapers/dark.png" : "wallpapers/light.png"
            fillMode: Image.PreserveAspectCrop
        }
        CutPanel {
            width: 1158; height: 420; y: -108
            transformOrigin: Item.TopRight
            rotation: 36
            color: Theme.base; lineColor: "transparent"; chamfer: 0
        }
        Row {
            x: 56; y: 50; spacing: 22
            Image { width: 76; height: 76; source: "logo/saphirre.svg" }
            Column {
                spacing: 2
                Eyebrow { text: "SAPHIRRE   /   UI" }
                Label { text: "Installer components"; font.pixelSize: Theme.sizeDisplay; font.weight: Font.DemiBold }
            }
        }
        CutPanel {
            id: sample
            Accessible.name: "Bundle selection"
            x: 56; y: 160; width: page.width - 112; height: 332
            chamfer: Theme.chamferLarge
            StepRail {
                id: rail
                x: 28; y: 40; width: 218
                steps: ["Language", "Disk", "Account", "Bundles", "Install"]
                current: 3
                onStepRequested: index => current = index
            }
            Rectangle { x: 274; width: 1; height: parent.height; color: Theme.line }
            Label {
                x: 316; y: 34; text: "Choose your bundles"
                font.pixelSize: Theme.sizeTitle; font.weight: Font.DemiBold
            }
            Label { x: 316; y: 72; text: "Select the tools you want ready on your first sign-in."; color: Theme.muted }
            Row {
                x: 316; y: 118; spacing: 20
                ChoiceCard {
                    width: 456; height: 90
                    title: "Development"; detail: "Compilers, Git and build tools"
                    checked: true; badge: "3.1 GB"
                    iconSource: "logo/saphirre.svg"
                }
                ChoiceCard {
                    width: 494; height: 90
                    title: "Gaming"; detail: "Steam and controller support"
                    checked: false; badge: "2.8 GB"
                }
            }
            CutProgress { x: 316; y: 248; width: 296; value: 0.8 }
            Label { x: 634; y: 259; text: "4 of 5"; color: Theme.muted }
            Row {
                anchors.right: parent.right; anchors.rightMargin: 42
                y: 248; spacing: 16
                CutButton { text: "Back"; onClicked: rail.current = Math.max(0, rail.current - 1) }
                CutButton { text: "Continue"; kind: "primary"; onClicked: rail.current = 4 }
            }
        }
        Row {
            id: matrix
            x: 56; y: 546; spacing: 22
            Repeater {
                model: ["Default", "Hover", "Pressed", "Focus", "Disabled"]
                Column {
                    id: cell
                    required property int index
                    required property string modelData
                    width: 248
                    spacing: 16
                    Eyebrow { text: cell.modelData.toUpperCase() }
                    Rectangle { width: parent.width; height: 1; color: Theme.line }
                    Repeater {
                        model: ["primary", "plain", "danger"]
                        CutButton {
                            required property int index
                            required property string modelData
                            width: cell.width
                            kind: modelData
                            text: ["Install Saphirre", "Go back", "Erase disk"][index]
                            Component.onCompleted: window.pose(this, cell.index)
                        }
                    }
                    CutField {
                        width: parent.width
                        label: "Full name"; placeholderText: "Enter your name"
                        text: cell.index ? "Ari Chen" : ""
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    CutField {
                        width: parent.width
                        label: "Username"; text: "Ari Chen"
                        error: "Use lowercase letters only."
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    CutCombo {
                        width: parent.width
                        model: ["English (US)", "Français", "Deutsch", "Italiano"]
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    CutCheck {
                        width: parent.width
                        text: "Encrypt disk"
                        checked: cell.index !== 0
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    CutRadio {
                        width: parent.width
                        text: "Use entire disk"
                        checked: cell.index !== 0
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    ChoiceCard {
                        width: parent.width; height: 88
                        title: "Dev"; detail: "Git and build tools"
                        badge: "3.1 GB"; checked: cell.index !== 0
                        Component.onCompleted: window.pose(this, cell.index)
                    }
                    StepRail {
                        width: parent.width
                        steps: ["Account", "Bundles", "Install"]; current: 1
                        Component.onCompleted: {
                            for (const child of children)
                                if (child.background) window.pose(child, cell.index)
                        }
                    }
                    CutScroll {
                        width: parent.width; height: 104
                        contentWidth: availableWidth
                        Component.onCompleted: window.pose(this, cell.index)
                        Column {
                            Repeater {
                                model: ["Detroit", "Chicago", "Denver", "Los Angeles", "Phoenix", "Anchorage"]
                                Label {
                                    required property string modelData
                                    leftPadding: 12; height: 32
                                    verticalAlignment: Text.AlignVCenter
                                    text: modelData
                                    color: enabled ? Theme.text : Theme.muted
                                }
                            }
                        }
                    }
                    CutProgress {
                        width: parent.width
                        value: [0, 0.48, 1, 0, 0.65][cell.index]
                        indeterminate: cell.index === 3
                        enabled: cell.index !== 4
                    }
                }
            }
        }
        CutPanel {
            id: footer
            x: 56; y: matrix.y + matrix.height + 36
            width: page.width - 112; height: 298
            Accessible.name: "Additional states"
            chamfer: Theme.chamferLarge
            Column {
                x: 36; y: 32; spacing: 20
                Eyebrow { text: "OPEN MENU" }
                CutCombo {
                    id: menu
                    width: 310
                    model: ["English (US)", "Français", "Deutsch"]
                    currentIndex: 1
                }
            }
            Column {
                x: 442; y: 32; spacing: 20
                Eyebrow { text: "SELECTION" }
                CutCheck { text: "All bundles"; tristate: true; checkState: Qt.PartiallyChecked }
                CutButton { text: "Advanced options"; checkable: true; checked: true }
                CutField { width: 360; label: "Disk password"; echoMode: TextInput.Password; text: "example" }
            }
            Column {
                x: 906; y: 32; spacing: 20
                Eyebrow { text: "STATUS" }
                Label { text: "Ready to install"; color: Theme.ok; height: 44; verticalAlignment: Text.AlignVCenter }
                Label { text: "Power adapter disconnected"; color: Theme.warning; height: 44; verticalAlignment: Text.AlignVCenter }
                Label { text: "Insufficient disk space"; color: Theme.danger; height: 44; verticalAlignment: Text.AlignVCenter }
            }
        }
    }
    Timer {
        interval: 180
        running: true
        onTriggered: menu.popup.open()
    }
    Timer {
        interval: 450
        running: window.capture
        onTriggered: window.contentItem.grabToImage(result => {
            const path = Qt.application.arguments[Qt.application.arguments.length - 1]
            Qt.exit(result.saveToFile(path) ? 0 : 1)
        })
    }
}
