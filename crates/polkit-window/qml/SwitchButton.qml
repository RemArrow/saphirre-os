/*  This file is part of the KDE project
 *  SPDX-FileCopyrightText: 2021 Aleix Pol Gonzalez <aleixpol@kde.org>
 *  SPDX-FileCopyrightText: 2023 Devin Lin <devin@kde.org>
 *  SPDX-FileCopyrightText: 2026 Arjen Hiemstra <ahiemstra@heimr.nl>
 *
 *  SPDX-FileCopyrightText: 2026 The Saphirre OS authors
 *  SPDX-License-Identifier: GPL-2.0-or-later
 */

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami 2.19 as Kirigami
import Saphirre.Polkit

Kirigami.LinkButton {
    id: control

    property var model: []
    property int currentIndex: -1
    property string currentDisplay: model[currentIndex] ?? ""

    property alias count: menu.count

    text: Talk.words("Switch…")

    onClicked: {
        menu.popup(0, height)
    }

    QQC2.Menu {
        id: menu
        Repeater {
            model: control.model

            QQC2.MenuItem {
                required property int index
                required property string modelData

                text: modelData
                checkable: true
                checked: index == control.currentIndex
                autoExclusive: true

                onClicked: {
                    control.currentIndex = index
                }
            }
        }
    }
}
