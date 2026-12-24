// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kcmutils as KCM
import org.kde.kirigami as Kirigami

KCM.SimpleKCM {
    property alias cfg_labels: labels.checked
    property alias cfg_group: group.checked
    property alias cfg_thisDesktop: thisDesktop.checked
    property alias cfg_thisScreen: thisScreen.checked
    property alias cfg_previews: previews.checked
    property alias cfg_wheel: wheel.checked

    Kirigami.FormLayout {
        QQC2.CheckBox { id: labels; Kirigami.FormData.label: i18n("Windows:"); text: i18n("Show titles") }
        QQC2.CheckBox { id: group; text: i18n("Group windows of the same app") }
        QQC2.CheckBox { id: thisDesktop; Kirigami.FormData.label: i18n("Only show windows:"); text: i18n("On this virtual desktop") }
        QQC2.CheckBox { id: thisScreen; text: i18n("On this screen") }
        QQC2.CheckBox { id: previews; Kirigami.FormData.label: i18n("Mouse:"); text: i18n("Show window previews when pointing at an app") }
        QQC2.CheckBox { id: wheel; text: i18n("Switch windows with the mouse wheel") }
    }
}
