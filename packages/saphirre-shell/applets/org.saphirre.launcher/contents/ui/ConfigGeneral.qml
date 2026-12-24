// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.iconthemes as KIconThemes
import org.kde.kcmutils as KCM
import org.kde.kirigami as Kirigami

KCM.SimpleKCM {
    property string cfg_icon
    property alias cfg_label: label.text
    property alias cfg_startWithAll: startWithAll.checked
    property alias cfg_columns: columns.value
    property alias cfg_rows: rows.value

    Kirigami.FormLayout {
        RowLayout {
            Kirigami.FormData.label: i18n("Icon:")
            QQC2.Button {
                icon.name: cfg_icon
                text: i18n("Choose…")
                onClicked: dialog.open()
                KIconThemes.IconDialog {
                    id: dialog
                    onIconNameChanged: name => cfg_icon = name || "saphirre-symbolic"
                }
            }
            QQC2.Button {
                text: i18n("Default")
                enabled: cfg_icon !== "saphirre-symbolic"
                onClicked: cfg_icon = "saphirre-symbolic"
            }
        }
        QQC2.TextField {
            id: label
            Kirigami.FormData.label: i18n("Text next to the icon:")
            placeholderText: i18n("None")
        }
        QQC2.CheckBox {
            id: startWithAll
            Kirigami.FormData.label: i18n("When it opens:")
            text: i18n("Show all applications instead of the pinned ones")
        }
        QQC2.SpinBox {
            id: columns
            Kirigami.FormData.label: i18n("Columns:")
            from: 3; to: 8
        }
        QQC2.SpinBox {
            id: rows
            Kirigami.FormData.label: i18n("Rows:")
            from: 3; to: 7
        }
    }
}
