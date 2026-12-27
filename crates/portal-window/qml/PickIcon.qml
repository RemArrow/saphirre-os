// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.iconthemes as KIconThemes

QQC2.Button {
    id: button

    property string name
    property string label

    icon.name: name || "preferences-desktop-icons"
    Accessible.name: label
    onClicked: dialog.open()

    KIconThemes.IconDialog {
        id: dialog

        onIconNameChanged: button.name = iconName
    }
}
