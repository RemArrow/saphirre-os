/*
    SPDX-FileCopyrightText: 2025 Yifan Zhu <fanzhuyifan@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

pragma Singleton

import QtQuick

// What the screens share
QtObject {
    property string password
    /// How many screens show the card
    property int cards: 0
    /// Somebody has pressed Enter, and PAM is still thinking. It may go on when the card hides, for example because the mouse went
    /// to another screen.
    property bool isChecking: false
    /// What PAM has said when no screen had a card
    property string missed
}
