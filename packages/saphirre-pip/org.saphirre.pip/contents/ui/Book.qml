import QtQuick
import Saphirre.Desktop
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import "Souvenirs.js" as Souv

// Pip's diary and souvenir collection
Window {
    id: book
    required property var brain
    property int startTab: 0
    function showTab(n) { tabs.currentIndex = n }
    readonly property var owned: brain.collection
    transientParent: null
    title: brain.petName + "'s Book"
    width: 620; height: 520
    minimumWidth: 320; minimumHeight: 260
    color: Rice.base

    Rectangle { anchors.fill: parent; color: Rice.base }
    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        QQC2.TabBar {
            id: tabs
            currentIndex: book.startTab
            Layout.fillWidth: true
            QQC2.TabButton { text: "Diary" }
            QQC2.TabButton { text: "Collection" }
        }
        StackLayout {
            currentIndex: tabs.currentIndex
            ListView {
                clip: true
                spacing: Kirigami.Units.largeSpacing
                model: [{ d: "Today so far", text: book.brain.todayText }].concat(book.brain.diary)
                QQC2.ScrollBar.vertical: QQC2.ScrollBar {}
                delegate: Column {
                    required property var modelData
                    width: ListView.view.width - Kirigami.Units.gridUnit
                    QQC2.Label {
                        color: Rice.text
                        width: parent.width
                        font.bold: true
                        text: /^\d{4}-/.test(modelData.d)
                              ? Qt.formatDate(new Date(modelData.d + "T12:00:00"), "dddd, MMMM d, yyyy") : modelData.d
                        textFormat: Text.PlainText
                    }
                    QQC2.Label { color: Rice.text; width: parent.width; wrapMode: Text.Wrap; text: modelData.text; textFormat: Text.PlainText }
                }
            }
            GridView {
                clip: true
                cellWidth: Math.floor(width / Math.max(1, Math.floor(width / 130))); cellHeight: 112
                model: Object.keys(Souv.list)
                delegate: Column {
                    id: cellItem
                    required property string modelData
                    readonly property var info: Souv.list[modelData]
                    readonly property int count: book.owned[modelData] || 0
                    width: GridView.view.cellWidth
                    spacing: 4
                    Canvas {
                        width: 60; height: 60
                        anchors.horizontalCenter: parent.horizontalCenter
                        readonly property int count: cellItem.count
                        onCountChanged: requestPaint()
                        onPaint: {
                            var ctx = getContext("2d"), rows = cellItem.info.rows
                            ctx.clearRect(0, 0, width, height)
                            for (var r = 0; r < rows.length; r++)
                                for (var k = 0; k < rows[r].length; k++)
                                    if (rows[r][k] !== ".") {
                                        ctx.fillStyle = count ? Souv.colors[rows[r][k]] : "rgba(128,128,128,0.3)"
                                        ctx.fillRect(k * 12, r * 12, 12, 12)
                                    }
                        }
                    }
                    QQC2.Label {
                        color: Rice.text
                        width: parent.width
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        text: cellItem.count ? cellItem.info.name + " ×" + cellItem.count
                              : cellItem.info.hint ? "??? (" + cellItem.info.hint + ")" : cellItem.info.secret ? "Secret" : cellItem.info.rare ? "??? (rare)" : "???"
                    }
                }
            }
        }
    }
}
