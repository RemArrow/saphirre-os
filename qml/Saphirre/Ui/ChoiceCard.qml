import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T

T.Button {
    id: card
    property string title
    property string detail
    property url iconSource
    property string badge
    // Only one card of the group can be picked.
    property bool exclusive: false
    checkable: true
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    implicitWidth: 320
    implicitHeight: Math.max(Theme.target, implicitContentHeight + 2 * padding)
    padding: Theme.gutter
    font.family: Theme.fontFamily
    font.pixelSize: Theme.sizeBody
    Accessible.name: title
    Accessible.description: [detail, badge].filter(Boolean).join(", ")
    background: ControlFrame {
        control: card
        selected: card.checked
        chamfer: Theme.chamferLarge
    }
    contentItem: RowLayout {
        spacing: 3 * Theme.space
        Image {
            visible: source.toString().length > 0
            source: card.iconSource
            sourceSize.width: 36
            sourceSize.height: 36
            fillMode: Image.PreserveAspectFit
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.space
            RowLayout {
                Layout.fillWidth: true
                spacing: 2 * Theme.space
                Text {
                    Layout.fillWidth: true
                    text: card.title
                    textFormat: Text.PlainText
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.sizeBody
                    font.weight: Font.DemiBold
                    color: enabled ? Theme.text : Theme.muted
                    wrapMode: Text.Wrap
                }
                CutPanel {
                    Accessible.ignored: true
                    visible: !!card.badge
                    Layout.maximumWidth: card.availableWidth * 0.4
                    implicitWidth: tag.implicitWidth + 16
                    implicitHeight: tag.implicitHeight + 4
                    chamfer: Theme.chamferSmall
                    color: Theme.base
                    lineColor: "transparent"
                    Text {
                        id: tag
                        anchors.centerIn: parent
                        width: parent.width - 16
                        elide: Text.ElideRight
                        text: card.badge
                        textFormat: Text.PlainText
                        color: enabled ? Theme.focus : Theme.muted
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.sizeSmall
                        font.weight: Font.DemiBold
                    }
                }
            }
            Text {
                visible: !!card.detail
                Layout.fillWidth: true
                text: card.detail
                textFormat: Text.PlainText
                color: Theme.muted
                font.family: Theme.fontFamily
                font.pixelSize: Theme.sizeSmall
                wrapMode: Text.Wrap
            }
        }
        OptionMark { checked: card.checked; radio: card.exclusive }
    }
}
