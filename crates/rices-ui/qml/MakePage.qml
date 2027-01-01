pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Templates as T
import Saphirre.Desktop
import Saphirre.Rices

// Make a rice from one colour and a few choices.
Item {
    id: page
    required property Engine engine
    signal leave
    signal made(design: string)

    property real hue: 0.6
    property real strength: 0.8
    property real light: 0.52
    property bool bright: false
    property string corner: "cut"
    property int size: 8
    property string edge: "bottom"
    property bool floating: false
    property string wallpaper: ""
    readonly property string accent: String(Qt.hsla(hue, strength, light, 1)).slice(0, 7)
    readonly property var design: ({
        name: name.text.trim() || qsTr("My rice"), accent, mode: bright ? "light" : "dark", corner, size, edge, floating, wallpaper: wallpaper || null,
    })
    readonly property var preview: ({
        colors: JSON.parse(engine.palette(accent, bright)), corner, size, border: 1,
        panels: [{ edge, size: 44, floating, fit: floating, align: "center" }],
        wallpaper: wallpaper || `/usr/share/wallpapers/${bright ? "SaphirreLight" : "Saphirre"}/contents/images/3840x2160.png`,
    })

    component Slide: T.Slider {
        id: slide
        property Component track: null
        implicitHeight: 26
        Layout.fillWidth: true
        background: Loader { y: (slide.height - height) / 2; width: slide.width; height: 12; sourceComponent: slide.track }
        handle: Facet {
            x: slide.visualPosition * (slide.width - width); y: (slide.height - height) / 2
            width: 16; height: 24; size: Rice.sizeSmall
            color: Rice.text
            borderWidth: slide.visualFocus ? 3 : 2
            borderColor: slide.visualFocus ? Rice.focusColor : Rice.base
        }
    }
    component Label: Text { color: Rice.muted; font: Application.font }

    FileDialog {
        id: pictures
        title: qsTr("Choose a wallpaper")
        currentFolder: StandardPaths.writableLocation(StandardPaths.PicturesLocation)
        nameFilters: [qsTr("Pictures (*.png *.jpg *.jpeg *.webp *.svg)")]
        onAccepted: page.wallpaper = page.engine.path_of(selectedFile)
    }

    RowLayout {
        anchors.fill: parent
        spacing: 24

        Flickable {
            Layout.preferredWidth: Math.min(420, page.width * 0.45)
            Layout.fillHeight: true
            contentHeight: choices.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: choices
                width: parent.width - 12
                spacing: 16

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Label { text: qsTr("Name") }
                    GemField { id: name; Layout.fillWidth: true; placeholderText: qsTr("My rice"); maximumLength: 40; Component.onCompleted: forceActiveFocus() }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Label { text: qsTr("Colour") }
                    Slide {
                        Accessible.name: qsTr("Hue")
                        value: page.hue
                        onMoved: page.hue = value
                        track: Rectangle {
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0; color: "#f00" }
                                GradientStop { position: 1 / 6; color: "#ff0" }
                                GradientStop { position: 2 / 6; color: "#0f0" }
                                GradientStop { position: 3 / 6; color: "#0ff" }
                                GradientStop { position: 4 / 6; color: "#00f" }
                                GradientStop { position: 5 / 6; color: "#f0f" }
                                GradientStop { position: 1; color: "#f00" }
                            }
                        }
                    }
                    Slide {
                        Accessible.name: qsTr("Strength")
                        value: page.strength
                        onMoved: page.strength = value
                        track: Rectangle {
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0; color: Qt.hsla(page.hue, 0, page.light, 1) }
                                GradientStop { position: 1; color: Qt.hsla(page.hue, 1, page.light, 1) }
                            }
                        }
                    }
                    Slide {
                        Accessible.name: qsTr("Brightness")
                        from: 0.2; to: 0.85
                        value: page.light
                        onMoved: page.light = value
                        track: Rectangle {
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0; color: Qt.hsla(page.hue, page.strength, 0.2, 1) }
                                GradientStop { position: 0.5; color: Qt.hsla(page.hue, page.strength, 0.52, 1) }
                                GradientStop { position: 1; color: Qt.hsla(page.hue, page.strength, 0.85, 1) }
                            }
                        }
                    }
                }
                Choice {
                    Layout.fillWidth: true
                    label: qsTr("Background"); value: page.bright
                    options: [[false, qsTr("Dark")], [true, qsTr("Light")]]
                    onPicked: v => page.bright = v
                }
                Choice {
                    Layout.fillWidth: true
                    label: qsTr("Corners"); value: page.corner
                    options: [["cut", qsTr("Cut")], ["round", qsTr("Round")], ["square", qsTr("Square")]]
                    onPicked: v => page.corner = v
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    visible: page.corner !== "square"
                    spacing: 6
                    Label { text: qsTr("Corner size") }
                    Slide {
                        Accessible.name: qsTr("Corner size")
                        from: 2; to: 20; stepSize: 1
                        value: page.size
                        onMoved: page.size = value
                        track: Rectangle { color: Rice.raised; border { width: 1; color: Rice.line } }
                    }
                }
                Choice {
                    Layout.fillWidth: true
                    label: qsTr("Panel"); value: page.edge
                    options: [["bottom", qsTr("Bottom")], ["top", qsTr("Top")], ["left", qsTr("Left")], ["right", qsTr("Right")]]
                    onPicked: v => page.edge = v
                }
                Choice {
                    Layout.fillWidth: true
                    label: qsTr("Panel style"); value: page.floating
                    options: [[false, qsTr("Whole edge")], [true, qsTr("Floating dock")]]
                    onPicked: v => page.floating = v
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Label { text: qsTr("Wallpaper") }
                    Flow {
                        Layout.fillWidth: true
                        spacing: 6
                        GemButton { text: qsTr("Choose a picture…"); onClicked: pictures.open() }
                        GemButton { text: qsTr("Saphirre's"); checked: !page.wallpaper; onClicked: page.wallpaper = "" }
                    }
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 16
            Miniature {
                Layout.fillWidth: true
                Layout.preferredHeight: width * 9 / 16
                Layout.maximumHeight: page.height - 80
                rice: page.preview
            }
            Label { Layout.fillWidth: true; wrapMode: Text.Wrap; text: qsTr("Every other colour follows from yours, so that text stays easy to read.") }
            Item { Layout.fillHeight: true }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                GemButton { text: qsTr("Cancel"); onClicked: page.leave() }
                GemButton { text: qsTr("Save and use"); main: true; enabled: !page.engine.busy; onClicked: page.made(JSON.stringify(page.design)) }
            }
        }
    }
}
