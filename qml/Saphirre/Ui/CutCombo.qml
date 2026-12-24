pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Templates as T

T.ComboBox {
    id: combo
    implicitWidth: Math.max(180, implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.max(Theme.target, implicitContentHeight + 4 * Theme.space)
    leftPadding: 3 * Theme.space
    rightPadding: 10 * Theme.space
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    font.family: Theme.fontFamily
    font.pixelSize: Theme.sizeBody
    Accessible.name: displayText
    contentItem: Text {
        text: combo.displayText
        textFormat: Text.PlainText
        font: combo.font
        color: frame.ink
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    indicator: Item {
        x: combo.width - 30
        y: (combo.height - height) / 2
        implicitWidth: 12; implicitHeight: 8
        rotation: combo.popup.visible ? 180 : 0
        Repeater {
            model: 2
            Rectangle {
                required property int index
                x: index * 6 - 2; y: 3
                width: 10; height: 2
                rotation: index ? -45 : 45
                color: frame.ink
            }
        }
    }
    background: ControlFrame {
        id: frame
        control: combo
    }
    delegate: T.ItemDelegate {
        id: choice
        required property int index
        width: list.width
        height: Theme.target
        padding: 3 * Theme.space
        text: combo.textAt(index)
        font: combo.font
        highlighted: combo.highlightedIndex === index
        hoverEnabled: true
        Accessible.name: text
        contentItem: OptionText { control: choice }
        background: ControlFrame {
            control: choice
            quiet: true
            selected: choice.highlighted
        }
    }
    popup: T.Popup {
        y: combo.height + Theme.space
        width: combo.width
        padding: Theme.space
        margins: Theme.space
        implicitHeight: Math.min(list.contentHeight, 6 * Theme.target) + 2 * padding
        background: CutPanel {}
        contentItem: ListView {
            id: list
            clip: true
            model: combo.popup.visible ? combo.delegateModel : null
            currentIndex: combo.highlightedIndex
            highlightMoveDuration: 0
            boundsBehavior: Flickable.StopAtBounds
            T.ScrollIndicator.vertical: T.ScrollIndicator {
                implicitWidth: 3
                visible: size < 1
                contentItem: Rectangle { color: Theme.focus }
            }
        }
    }
}
