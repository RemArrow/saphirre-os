import QtQuick
import QtQuick.Layouts
import Saphirre.Ui

// One installer screen: heading, explanation, then scrolling content.
ColumnLayout {
    id: page
    property string title
    property string intro
    property bool ready: true
    default property alias content: body.data
    spacing: 4 * Theme.space

    /// Puts the keyboard on the first control, so people can start typing right away.
    function enter() { body.nextItemInFocusChain(true)?.forceActiveFocus(Qt.TabFocusReason) }

    Text {
        text: page.title
        color: Theme.text
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeTitle
        font.weight: Font.DemiBold
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    Text {
        visible: !!page.intro
        text: page.intro
        color: Theme.muted
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeBody
        wrapMode: Text.Wrap
        Layout.fillWidth: true
    }
    CutScroll {
        id: scroll
        hoverEnabled: false
        focusPolicy: Qt.NoFocus
        contentWidth: availableWidth
        contentHeight: body.implicitHeight + 6
        // Keep the control being used on screen.
        readonly property Item used: Window.activeFocusItem
        onUsedChanged: {
            if (!used || !page.visible) return
            let p = used
            while (p && p !== body) p = p.parent
            if (!p) return
            const flick = contentItem, y = used.mapToItem(body, 0, 0).y, most = Math.max(0, contentHeight - availableHeight)
            if (y + used.height + 24 > flick.contentY + availableHeight) flick.contentY = Math.min(most, y + used.height + 24 - availableHeight)
            else if (y < flick.contentY) flick.contentY = Math.max(0, y - 24)
        }
        implicitWidth: 200
        implicitHeight: 200
        Layout.fillWidth: true
        Layout.fillHeight: true
        ColumnLayout {
            id: body
            // 3 px keeps focus outlines from being cut off.
            x: 3
            y: 3
            width: scroll.availableWidth - 6
            spacing: 4 * Theme.space
        }
    }
}
