// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes

// A filled shape with the corners of the rice: cut, round or square.
Item {
    id: facet

    enum Cut { None = 0, TopLeft = 1, TopRight = 2, BottomRight = 4, BottomLeft = 8, All = 15 }

    property color color: Rice.surface
    property color borderColor: Rice.line
    property real borderWidth: 0
    property real size: Rice.size
    property int cuts: Facet.All
    // "cut", "round" or "square". Only pictures of other rices set this.
    property string corner: Rice.corner

    function outline(w: real, h: real, inset: real): string {
        const x = inset, y = inset, r = w - inset, b = h - inset;
        const n = corner === "square" ? 0 : Math.max(0, Math.min(size, w / 2, h / 2) - inset * 0.59);
        const at = cut => (cuts & cut) ? n : 0;
        const turn = (s, to) => s <= 0 ? `L${to}` : corner === "round" ? `A${s} ${s} 0 0 1 ${to}` : `L${to}`;
        const tl = at(Facet.TopLeft), tr = at(Facet.TopRight), br = at(Facet.BottomRight), bl = at(Facet.BottomLeft);
        return `M${x + tl} ${y}H${r - tr}${turn(tr, `${r} ${y + tr}`)}V${b - br}${turn(br, `${r - br} ${b}`)}`
            + `H${x + bl}${turn(bl, `${x} ${b - bl}`)}V${y + tl}${turn(tl, `${x + tl} ${y}`)}z`;
    }

    Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            fillColor: facet.borderWidth > 0 ? facet.borderColor : facet.color
            strokeWidth: -1
            PathSvg { path: facet.outline(facet.width, facet.height, 0) }
        }
        ShapePath {
            fillColor: facet.borderWidth > 0 ? facet.color : "transparent"
            strokeWidth: -1
            PathSvg { path: facet.outline(facet.width, facet.height, facet.borderWidth) }
        }
    }
}
