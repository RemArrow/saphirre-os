// SPDX-License-Identifier: GPL-3.0-or-later
// Ends with 0 for yes and 1 for no. Shown by "saphirre-session ask".
import QtQuick
import QtQuick.Templates as T
import QtQuick.Layouts
import Saphirre.Desktop

T.ApplicationWindow {
    id: window
    title: qsTr("Console mode")
    width: 460
    // Without a frame, because the frame would show the icon of the program that runs this file.
    flags: Qt.Dialog | Qt.FramelessWindowHint
    color: "transparent"
    onClosing: Qt.exit(1)
    Component.onCompleted: {
        Qt.application.domain = "console.saphirre.org";
        // The text decides how high the window is, and that is only known now.
        Qt.callLater(() => {
            const high = Math.ceil(words.implicitHeight) + 48;
            minimumWidth = maximumWidth = width;
            minimumHeight = maximumHeight = height = high;
            visible = true;
        });
    }

    component Choice: T.Button {
        id: choice
        property bool main: false
        implicitWidth: implicitContentWidth + 32
        implicitHeight: implicitContentHeight + 18
        hoverEnabled: true
        focusPolicy: Qt.StrongFocus
        Keys.onReturnPressed: click()
        Keys.onEnterPressed: click()
        contentItem: Text {
            text: choice.text
            font.weight: choice.main ? Font.DemiBold : Font.Medium
            color: choice.main && !choice.down ? Rice.accentText : Rice.text
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
        background: Facet {
            size: Rice.sizeSmall
            color: choice.down ? Rice.selected : choice.main ? Rice.accent : choice.hovered ? Rice.raised : Rice.surface
            borderWidth: choice.visualFocus ? Math.max(2, Rice.border) : Math.max(1, Rice.border)
            borderColor: choice.visualFocus ? Rice.focusColor : choice.main ? Rice.accent : Rice.line
        }
    }

    Facet {
        anchors.fill: parent
        color: Rice.base
        borderColor: Rice.line
        borderWidth: Math.max(1, Rice.border)
    }
    ColumnLayout {
        id: words
        x: 24
        y: 24
        width: window.width - 48
        spacing: 10
        Keys.onEscapePressed: Qt.exit(1)
        Text {
            text: qsTr("Switch to console mode?")
            color: Rice.text
            font.pointSize: 14
            font.weight: Font.DemiBold
        }
        Text {
            text: qsTr("Steam takes over the whole screen, and you can play with a controller. Your open programs are closed first, like when you log out.\n\nTo come back, open Steam's power menu and choose Switch to Desktop.")
            color: Rice.muted
            wrapMode: Text.Wrap
            Layout.fillWidth: true
        }
        RowLayout {
            Layout.topMargin: 8
            Layout.alignment: Qt.AlignRight
            spacing: 8
            Choice { text: qsTr("Cancel"); onClicked: Qt.exit(1) }
            Choice { text: qsTr("Switch"); main: true; focus: true; onClicked: Qt.exit(0) }
        }
    }
}
