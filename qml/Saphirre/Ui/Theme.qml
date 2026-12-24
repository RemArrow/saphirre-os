// Generated from design/tokens.json by design/generate.py
pragma Singleton
import QtQuick

QtObject {
    property bool dark: true
    readonly property color base: dark ? "#080f1d" : "#eaf0f9"
    readonly property color surface: dark ? "#101b2e" : "#ffffff"
    readonly property color raised: dark ? "#1a2940" : "#dce7f6"
    readonly property color line: dark ? "#405370" : "#8698b2"
    readonly property color text: dark ? "#f4f8ff" : "#0b1930"
    readonly property color muted: dark ? "#b0bfd6" : "#40536d"
    readonly property color accent: dark ? "#2061e8" : "#2061e8"
    readonly property color accentText: dark ? "#ffffff" : "#ffffff"
    readonly property color focus: dark ? "#85baff" : "#0847b8"
    readonly property color selected: dark ? "#142e55" : "#d6e6ff"
    readonly property color danger: dark ? "#ff979d" : "#a51432"
    readonly property color warning: dark ? "#ffca75" : "#794300"
    readonly property color ok: dark ? "#67dfb5" : "#006449"
    readonly property int space: 4
    readonly property int gutter: 16
    readonly property int target: 44
    readonly property int chamferSmall: 4
    readonly property int chamfer: 8
    readonly property int chamferLarge: 16
    readonly property string fontFamily: "Noto Sans"
    readonly property int sizeSmall: 13
    readonly property int sizeBody: 15
    readonly property int sizeTitle: 22
    readonly property int sizeDisplay: 36
    readonly property int fast: 100
    readonly property int slow: 220
    readonly property color gemIce: "#b6eaff"
    readonly property color gemSky: "#62bbff"
    readonly property color gemBlue: "#328aff"
    readonly property color gemDeep: "#103dc1"
    readonly property color gemInk: "#081f82"
}
