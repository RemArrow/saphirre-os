pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Saphirre.Ui

Page {
    id: page
    required property var info
    property var ticked: ({})
    readonly property var chosen: info.bundles.filter(b => ticked[b.id] && (!b.parent || ticked[b.parent])).map(b => b.id)
    title: qsTr("What will you use it for?")
    intro: qsTr("Gaming and Development are downloaded during the install, the rest is already here. You can add or remove all of them later; without them you get a small, plain system.")
    Component.onCompleted: {
        const t = {}
        info.bundles.forEach(b => t[b.id] = b.default)
        ticked = t
    }

    Repeater {
        model: page.info.bundles
        ChoiceCard {
            required property var modelData
            visible: !modelData.parent || !!page.ticked[modelData.parent]
            title: modelData.name
            detail: modelData.detail
            checked: !!page.ticked[modelData.id]
            onToggled: {
                const t = Object.assign({}, page.ticked)
                t[modelData.id] = checked
                page.ticked = t
            }
            Layout.fillWidth: true
            Layout.leftMargin: modelData.parent ? 8 * Theme.space : 0
        }
    }
}
