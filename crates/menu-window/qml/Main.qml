// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQml
import Saphirre.Menus

QtObject {
    id: main

    property Corner corner: null

    /// Every menu gets a new window. Qt 6.12 leaves something behind on the one that a menu opened on, and that calls the
    /// old menu when the window appears again (`s_windowExposedObserver.release()` in qquickpopup.cpp).
    readonly property Component corners: Component {
        Corner {
            id: self

            onDone: {
                if (main.corner === self) {
                    main.corner = null;
                }
                self.destroy();
            }
        }
    }

    readonly property Connections talk: Connections {
        target: Talk

        function onShow(x: int, y: int, chosen: int, items: string): void {
            main.corner = main.corners.createObject(main);
            main.corner.open(x, y, chosen, JSON.parse(items));
        }

        function onFill(id: int, items: string): void {
            main.corner?.menu.find(id)?.fill(JSON.parse(items));
        }

        function onHide(): void {
            main.corner?.menu.close();
        }
    }

    Component.onCompleted: Talk.begin()
}
