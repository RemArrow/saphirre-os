// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.ksvg as KSvg
import org.kde.plasma.core as PlasmaCore // makes KSvg use the Plasma style, also outside the shell

// The values of the rice in use. In a Plasma style that isn't a rice, KDE's own colours take their place.
Item {
    id: rice

    readonly property string corner: turn >= 0 && svg.hasElement("corner-cut") ? "cut" : svg.hasElement("corner-square") ? "square" : "round"
    readonly property real size: number("size", 5, turn)
    readonly property real sizeSmall: number("sizeSmall", 5, turn)
    readonly property real border: number("border", 1, turn)

    readonly property color base: pick("base", viewColors.Kirigami.Theme.backgroundColor, turn)
    readonly property color surface: pick("surface", Kirigami.Theme.backgroundColor, turn)
    readonly property color raised: pick("raised", buttonColors.Kirigami.Theme.backgroundColor, turn)
    readonly property color line: pick("line", Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.25), turn)
    readonly property color text: pick("text", Kirigami.Theme.textColor, turn)
    readonly property color muted: pick("muted", Kirigami.Theme.disabledTextColor, turn)
    readonly property color accent: pick("accent", Kirigami.Theme.highlightColor, turn)
    readonly property color accentText: pick("accentText", Kirigami.Theme.highlightedTextColor, turn)
    readonly property color focusColor: pick("focus", Kirigami.Theme.focusColor, turn)
    readonly property color selected: pick("selected", Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.highlightColor, 0.3), turn)
    readonly property color danger: pick("danger", Kirigami.Theme.negativeTextColor, turn)
    readonly property color warning: pick("warning", Kirigami.Theme.neutralTextColor, turn)
    readonly property color ok: pick("ok", Kirigami.Theme.positiveTextColor, turn)

    readonly property int fast: Kirigami.Units.shortDuration
    readonly property int slow: Kirigami.Units.longDuration

    // Goes up when the style changes, which makes everything above read again.
    property int turn: 0

    // The style carries the values as sizes of invisible parts; see crates/rice/src/style.rs.
    function number(name: string, otherwise: real, now: int): real {
        return svg.hasElement(name) ? svg.elementSize(name).width - 1 : otherwise;
    }
    function pick(name: string, otherwise: color, now: int): color {
        if (!svg.hasElement(name + "-rg")) {
            return otherwise;
        }
        const rg = svg.elementSize(name + "-rg"), b = svg.elementSize(name + "-b");
        return Qt.rgba((rg.width - 1) / 255, (rg.height - 1) / 255, (b.width - 1) / 255, 1);
    }

    KSvg.Svg {
        id: svg
        imagePath: "saphirre/rice"
        onRepaintNeeded: rice.turn++
    }
    Item {
        id: viewColors
        Kirigami.Theme.colorSet: Kirigami.Theme.View
        Kirigami.Theme.inherit: false
    }
    Item {
        id: buttonColors
        Kirigami.Theme.colorSet: Kirigami.Theme.Button
        Kirigami.Theme.inherit: false
    }
}
