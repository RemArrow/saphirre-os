import QtQuick
import Saphirre.Desktop
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// Pip's house. While it's open Pip is in here, and the panel shows a little cottage.
Window {
    id: win
    property var brain: null
    function start() { visible = true }
    function cmd(action) { brain.act(action) }
    transientParent: null
    title: (brain ? brain.petName : "Pip") + "'s House"
    width: 960; height: 600
    minimumWidth: 640; minimumHeight: 400
    color: Rice.surface
    onClosing: if (brain) brain.closeHouse(stageLoader.item)

    // a button that drops down a menu
    component Group: QQC2.Button {
        id: group
        default property alias items: menu.contentData
        flat: true
        onClicked: menu.popup(group, 0, group.height)
        QQC2.Menu { id: menu }
    }
    component Choice: QQC2.MenuItem {
        height: visible ? implicitHeight : 0
    }

    Rectangle { anchors.fill: parent; color: Rice.surface }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        Loader {
            Layout.fillWidth: true
            active: !!win.brain
            sourceComponent: RowLayout {
                id: bar
                readonly property var b: win.brain
                Group {
                    text: "Food"; icon.name: "food"
                    Choice { text: "Feed " + bar.b.petName; onTriggered: win.cmd("feed") }
                    Choice { text: "Give Candy"; onTriggered: win.cmd("candy") }
                    Choice { text: "Give " + bar.b.dragonName + " Candy"; visible: bar.b.config.dragon; onTriggered: win.cmd("fire") }
                    Choice { text: "Leave a Cookie Out Tonight"; visible: !bar.b.strayLives && !bar.b.config.cookieOut; onTriggered: bar.b.config.cookieOut = true }
                }
                Group {
                    text: "Play"; icon.name: "games-highscores"
                    Choice { text: "Throw Ball"; onTriggered: win.cmd("ball") }
                    Choice { text: "Do a Flip"; onTriggered: win.cmd("flip") }
                    Choice { text: "Dance"; onTriggered: win.cmd("dance") }
                    Choice {
                        text: "Go Fishing (outside)"
                        onTriggered: bar.b.goFishing()
                    }
                }
                Group {
                    text: "Home"; icon.name: "go-home"
                    Choice { text: "Change Hat"; onTriggered: bar.b.changeHat() }
                    Choice { text: "Change Costume"; onTriggered: bar.b.dressUp() }
                    Choice { text: "Plant a Seed (" + bar.b.config.seeds + ")"; enabled: bar.b.config.seeds > 0 && bar.b.garden.length < 3; onTriggered: bar.b.plantSeed() }
                    Choice { text: "Hatch the Dragon Egg"; visible: !!bar.b.collection.egg && !bar.b.config.eggAt && !bar.b.config.dragon; onTriggered: bar.b.startEgg() }
                }
                Group {
                    text: "Work"; icon.name: "chronometer"
                    Choice { text: bar.b.focusing ? "Stop Focusing (" + bar.b.focusLeft + " min left)" : "Focus for 25 Minutes"; onTriggered: bar.b.setFocus(!bar.b.focusing) }
                }
                QQC2.Button { flat: true; text: "Book"; icon.name: "view-calendar-journal"; onClicked: bar.b.openBook() }
                Item { Layout.fillWidth: true }
                QQC2.Label {
                    Layout.minimumWidth: 0
                    elide: Text.ElideRight
                    Layout.rightMargin: Kirigami.Units.largeSpacing
                    color: Rice.text
                    text: "Level " + bar.b.level + (bar.b.personality ? "  ·  " + bar.b.personality : "") + "  ·  tummy " + Math.round(bar.b.fullness) + "%"
                }
            }
        }
        Loader {
            id: stageLoader
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: !!win.brain
            sourceComponent: Pet {
                id: pet
                brain: win.brain
                house: true
                // wait for a real size before Pip walks in
                onColsChanged: enter()
                property bool entered: false
                function enter() {
                    if (entered || cols < 100) return
                    entered = true
                    if (brain.lane) takeFrom(brain.lane)
                    brain.indoors = true
                }
            }
        }
    }
}
