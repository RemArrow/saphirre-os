import QtQuick
import QtQuick.Layouts
import Saphirre.Ui

Page {
    id: page
    required property var info
    readonly property string locale: localeBox.currentValue ?? ""
    readonly property string layout: layoutBox.currentValue ?? ""
    readonly property string variant: variantBox.currentValue ?? ""
    readonly property string timezone: zoneBox.currentValue ?? ""
    ready: !!locale && !!layout && !!timezone
    title: qsTr("Welcome to Saphirre")
    intro: qsTr("Pick your language, keyboard and time zone.")

    // "pt_BR.UTF-8" reads better as "português (Brasil)".
    function localeName(id) {
        const l = Qt.locale(id.split(".")[0])
        if (l.name === "C") return id
        const name = l.nativeLanguageName || id
        return l.nativeTerritoryName ? name + " (" + l.nativeTerritoryName + ")" : name
    }
    function pick(box, value) {
        box.currentIndex = Math.max(0, box.model.findIndex(m => m.value === value))
    }
    function setup() {
        const seen = {}
        localeBox.model = info.locales
            .filter(id => id.indexOf("@") < 0)
            .map(id => ({ value: id, text: localeName(id) }))
            .filter(m => !seen[m.text] && (seen[m.text] = true))
            .sort((a, b) => a.text.localeCompare(b.text))
        layoutBox.model = info.layouts.map(l => ({ value: l.id, text: l.name }))
        zoneBox.model = info.timezones.map(z => ({ value: z, text: z.replace(/_/g, " ") }))
        pick(localeBox, "en_US.UTF-8")
        pick(layoutBox, "us")
        // The live system starts in UTC, so there is no useful guess to make.
        pick(zoneBox, "America/New_York")
    }
    Component.onCompleted: setup()

    component Caption: Text {
        color: Theme.text
        font.family: Theme.fontFamily
        font.pixelSize: Theme.sizeSmall
        font.weight: Font.DemiBold
        Layout.bottomMargin: -2 * Theme.space
    }
    component Choice: CutCombo {
        textRole: "text"
        valueRole: "value"
        Layout.fillWidth: true
        Layout.maximumWidth: 460
    }

    Caption { text: qsTr("Language") }
    Choice { id: localeBox; Accessible.name: qsTr("Language") }
    Caption { text: qsTr("Keyboard") }
    Choice {
        id: layoutBox
        Accessible.name: qsTr("Keyboard")
        onCurrentValueChanged: {
            const l = page.info.layouts.find(l => l.id === currentValue)
            variantBox.model = [{ value: "", text: qsTr("Standard") }].concat(
                (l ? l.variants : []).map(v => ({ value: v.id, text: v.name })))
            variantBox.currentIndex = 0
        }
    }
    Caption { text: qsTr("Keyboard variant"); visible: variantBox.visible }
    Choice { id: variantBox; visible: count > 1; Accessible.name: qsTr("Keyboard variant") }
    Caption { text: qsTr("Time zone") }
    Choice { id: zoneBox; Accessible.name: qsTr("Time zone") }
}
