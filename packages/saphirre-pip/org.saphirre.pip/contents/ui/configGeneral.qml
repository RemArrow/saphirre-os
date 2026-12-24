import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import org.kde.kquickcontrols as KQControls
import org.kde.kcmutils as KCM
import Saphirre.Desktop

KCM.SimpleKCM {
    id: page
    property alias cfg_petName: nameField.text
    property string cfg_bodyColor
    property string cfg_look
    property alias cfg_roamWidth: room.value
    property alias cfg_seasonal: seasons.checked
    property alias cfg_reactToMusic: music.checked

    Kirigami.FormLayout {
        QQC2.TextField {
            id: nameField
            Kirigami.FormData.label: i18n("Name")
            maximumLength: 32
            placeholderText: "Pip"
        }
        Row {
            Kirigami.FormData.label: i18n("Body colour")
            spacing: Kirigami.Units.smallSpacing
            KQControls.ColorButton {
                color: page.cfg_bodyColor || Rice.text
                showAlphaChannel: false
                onAccepted: chosen => page.cfg_bodyColor = String(chosen)
            }
            QQC2.Button {
                text: i18n("Use theme")
                enabled: !!page.cfg_bodyColor
                onClicked: page.cfg_bodyColor = ""
            }
        }
        QQC2.ComboBox {
            Kirigami.FormData.label: i18n("Look")
            model: [i18n("Pup"), i18n("Cat")]
            currentIndex: page.cfg_look === "cat" ? 1 : 0
            onActivated: page.cfg_look = currentIndex === 1 ? "cat" : "pup"
        }
        QQC2.SpinBox {
            id: room
            Kirigami.FormData.label: i18n("Room to roam (px)")
            from: 24
            to: 1000
            stepSize: 8
        }
        QQC2.CheckBox { id: seasons; text: i18n("Seasons and holidays") }
        QQC2.CheckBox { id: music; text: i18n("Dance to music and show song titles") }
    }
}
