pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Templates as T
import Saphirre.Desktop
import Saphirre.Rices

T.ApplicationWindow {
    id: window

    property bool making: false
    // What still has to be confirmed: {text, detail, button, run}
    property var question: null
    property string problem: ""

    function act(name: string, details: var) {
        problem = "";
        engine.run(name, JSON.stringify(details ?? {}));
    }
    function choose(rice: var) {
        if (rice.error || engine.busy) {
            return;
        }
        const apply = allowCode => act("apply", { id: rice.id, keepPanels: keepPanels.checked, allowCode });
        if (rice.code.length === 0) {
            apply(false);
            return;
        }
        question = {
            text: qsTr("%1 contains programs").arg(rice.name),
            detail: qsTr("They can do anything you can do, like reading and deleting your files. Only use it if you trust %1.").arg(rice.author || qsTr("whoever made it")),
            button: qsTr("Use it anyway"),
            run: () => apply(true),
        };
    }

    title: qsTr("Rices")
    width: 1080
    height: 720
    minimumWidth: 640
    minimumHeight: 460
    visible: true
    color: Rice.base

    Engine {
        id: engine
        Component.onCompleted: load()
        onFinished: (action, result, problem) => {
            window.problem = problem;
            const ask = problem && result ? JSON.parse(result) : null;
            if (action === "make" && !problem) {
                window.making = false;
            } else if (ask?.ask === "code") {
                window.problem = "";
                window.question = {
                    text: qsTr("%1 contains programs").arg(ask.name),
                    detail: qsTr("They can do anything you can do, like reading and deleting your files. Only add it if you trust %1.").arg(ask.author || qsTr("whoever made it")),
                    button: qsTr("Add it anyway"),
                    run: () => {
                        openFile.allowCode = true;
                        window.act(action, { path: openFile.path, allowCode: true });
                    },
                };
            } else if (ask?.ask === "overwrite") {
                window.problem = "";
                window.question = {
                    text: qsTr("%1 is already there").arg(ask.name), detail: qsTr("Replace that file with this rice?"), button: qsTr("Replace"),
                    run: () => window.act("export", { id: saveFile.rice, path: saveFile.path, replace: true }),
                };
            } else if (action === "install" && /--replace/.test(problem)) {
                window.problem = "";
                window.question = {
                    text: qsTr("You already have this rice"), detail: qsTr("Replace your version with the one from the file?"), button: qsTr("Replace"),
                    run: () => window.act("replace", { path: openFile.path, allowCode: openFile.allowCode }),
                };
            }
        }
    }

    FileDialog {
        id: openFile
        title: qsTr("Add a rice")
        currentFolder: StandardPaths.writableLocation(StandardPaths.HomeLocation)
        property string path
        property bool allowCode
        nameFilters: [qsTr("Rices (*.rice)")]
        onAccepted: {
            allowCode = false;
            path = engine.path_of(selectedFile);
            window.act("install", { path });
        }
    }
    FileDialog {
        id: saveFile
        title: qsTr("Share this rice")
        property string rice
        property string path
        fileMode: FileDialog.SaveFile
        options: FileDialog.DontConfirmOverwrite
        defaultSuffix: "rice"
        nameFilters: [qsTr("Rices (*.rice)")]
        onAccepted: {
            path = engine.path_of(selectedFile);
            window.act("export", { id: rice, path });
        }
    }

    ColumnLayout {
        anchors { fill: parent; margins: 24 }
        spacing: 16
        enabled: !window.question

        GridLayout {
            Layout.fillWidth: true
            columns: width >= heading.implicitWidth + keepPanels.implicitWidth + actions.implicitWidth + 48 ? 2 : 1
            columnSpacing: 20
            rowSpacing: 8
            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                Text {
                    id: heading
                    Layout.fillWidth: true
                    text: window.making ? qsTr("Make your own") : qsTr("Rices")
                    color: Rice.text
                    elide: Text.ElideRight
                    font.family: Application.font.family
                    font.pointSize: Application.font.pointSize * 1.9
                    font.weight: Font.DemiBold
                    Accessible.role: Accessible.Heading
                }
                T.CheckBox {
                    id: keepPanels
                    visible: !window.making
                    enabled: !engine.busy
                    text: qsTr("Keep my panels")
                    Accessible.name: text
                    Accessible.description: qsTr("Keep the current panel layout when choosing a rice.")
                    implicitWidth: mark.width + spacing + implicitContentWidth
                    implicitHeight: Math.max(mark.height, implicitContentHeight) + 16
                    spacing: 8
                    leftPadding: mark.width + spacing
                    hoverEnabled: true
                    focusPolicy: Qt.StrongFocus
                    indicator: Facet {
                        id: mark
                        y: (keepPanels.height - height) / 2
                        width: 20
                        height: 20
                        size: Rice.sizeSmall
                        color: keepPanels.checked ? Rice.accent : Rice.surface
                        borderColor: keepPanels.visualFocus || keepPanels.hovered ? Rice.focusColor : keepPanels.checked ? Rice.accent : Rice.line
                        borderWidth: keepPanels.visualFocus ? 2 : 1
                        Text {
                            anchors.centerIn: parent
                            visible: keepPanels.checked
                            text: "✓"
                            font.bold: true
                            color: Rice.accentText
                        }
                    }
                    contentItem: Text {
                        text: keepPanels.text
                        font: keepPanels.font
                        color: keepPanels.enabled ? Rice.text : Rice.muted
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }
            RowLayout {
                id: actions
                visible: !window.making
                Layout.alignment: Qt.AlignRight
                spacing: 8
                GemButton { text: qsTr("Undo last switch"); enabled: !engine.busy; onClicked: window.act("back") }
                GemButton { text: qsTr("Add from file…"); enabled: !engine.busy; onClicked: openFile.open() }
                GemButton { text: qsTr("Make your own"); main: true; onClicked: window.making = true }
            }
        }

        Facet {
            Layout.fillWidth: true
            visible: window.problem !== ""
            implicitHeight: message.implicitHeight + 20
            color: Rice.surface
            borderWidth: Math.max(1, Rice.border)
            borderColor: Rice.danger
            Text {
                id: message
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 14 }
                text: window.problem
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                font: Application.font
                color: Rice.text
                onTextChanged: if (text) Accessible.announce(text, Accessible.Assertive)
            }
        }

        Flickable {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !window.making
            contentHeight: cards.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            GridLayout {
                id: cards
                width: scroll.width
                columns: Math.max(1, Math.floor((width + columnSpacing) / 300))
                columnSpacing: 16
                rowSpacing: 16
                uniformCellWidths: true
                Repeater {
                    model: engine.rices ? JSON.parse(engine.rices) : []
                    RiceCard {
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignTop
                        Layout.preferredWidth: 1
                        onActiveFocusChanged: if (activeFocus) scroll.contentY = Math.max(0, Math.min(y, Math.max(scroll.contentY, y + height - scroll.height)))
                        onChosen: window.choose(modelData)
                        onAction: name => {
                            if (name === "edit") {
                                Qt.openUrlExternally("file://" + modelData.file);
                            } else if (name === "export") {
                                saveFile.rice = modelData.id;
                                saveFile.selectedFile = `${StandardPaths.writableLocation(StandardPaths.HomeLocation)}/${modelData.id}.rice`;
                                saveFile.open();
                            } else {
                                window.question = {
                                    text: qsTr("Delete %1?").arg(modelData.name), detail: qsTr("Its folder is removed for good."), button: qsTr("Delete"),
                                    run: () => window.act("remove", { id: modelData.id }),
                                };
                            }
                        }
                    }
                }
            }
        }
        Loader {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: active
            active: window.making
            sourceComponent: MakePage {
                engine: engine
                onLeave: window.making = false
                onMade: design => { window.problem = ""; engine.run("make", design); }
            }
        }
    }

    // Switching takes a moment.
    Rectangle {
        id: running
        width: parent.width / 4
        height: 3
        color: Rice.focusColor
        visible: engine.busy
        NumberAnimation on x { running: running.visible; from: -running.width; to: window.width; duration: 900; loops: Animation.Infinite }
    }

    Rectangle {
        anchors.fill: parent
        visible: !!window.question
        color: Qt.alpha(Rice.base, 0.8)
        onVisibleChanged: if (visible) cancel.forceActiveFocus(Qt.TabFocusReason)
        Keys.onEscapePressed: window.question = null
        MouseArea { anchors.fill: parent; hoverEnabled: true; onClicked: window.question = null }
        Facet {
            anchors.centerIn: parent
            width: Math.min(parent.width - 48, 460)
            height: ask.implicitHeight + 40
            color: Rice.surface
            borderWidth: Math.max(1, Rice.border)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: window.question?.text ?? ""
            MouseArea { anchors.fill: parent }
            ColumnLayout {
                id: ask
                anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; margins: 20 }
                spacing: 10
                Text { Layout.fillWidth: true; wrapMode: Text.Wrap; textFormat: Text.PlainText; text: window.question?.text ?? ""; color: Rice.text; font.family: Application.font.family; font.pointSize: Application.font.pointSize * 1.25; font.weight: Font.DemiBold }
                Text { Layout.fillWidth: true; wrapMode: Text.Wrap; textFormat: Text.PlainText; text: window.question?.detail ?? ""; color: Rice.muted; font: Application.font }
                RowLayout {
                    Layout.alignment: Qt.AlignRight
                    Layout.topMargin: 6
                    spacing: 8
                    GemButton { id: cancel; text: qsTr("Cancel"); onClicked: window.question = null }
                    GemButton { text: window.question?.button ?? ""; danger: true; onClicked: { const run = window.question.run; window.question = null; run(); } }
                }
            }
        }
    }
}
