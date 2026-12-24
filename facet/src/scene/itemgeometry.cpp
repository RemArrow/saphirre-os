/*
    SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2022 Arjen Hiemstra <ahiemstra@heimr.nl>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "scene/itemgeometry.h"

#include "facet/quads.h"
#include "facet/scene.h"

#include <QMatrix4x4>

namespace KWin
{

WindowQuad WindowQuad::makeSubQuad(double x1, double y1, double x2, double y2) const
{
    Q_ASSERT(x1 < x2 && y1 < y2 && x1 >= left() && x2 <= right() && y1 >= top() && y2 <= bottom());
    WindowQuad ret;
    Facet::facet_quad_part(*this, x1, y1, x2, y2, ret);
    return ret;
}

static WindowQuadList take(const Facet::RawQuads &raw)
{
    WindowQuadList ret;
    ret.reserve(raw.len);
    std::copy_n(raw.quads, raw.len, std::back_inserter(ret));
    return ret;
}

WindowQuadList WindowQuadList::splitAtX(double x) const
{
    return take(Facet::facet_quads_split(data(), size(), x, true));
}

WindowQuadList WindowQuadList::splitAtY(double y) const
{
    return take(Facet::facet_quads_split(data(), size(), y, false));
}

WindowQuadList WindowQuadList::makeGrid(int maxQuadSize) const
{
    return take(Facet::facet_quads_grid(data(), size(), maxQuadSize, maxQuadSize));
}

WindowQuadList WindowQuadList::makeRegularGrid(int xSubdivisions, int ySubdivisions) const
{
    return take(Facet::facet_quads_regular_grid(data(), size(), xSubdivisions, ySubdivisions));
}

void RenderGeometry::copy(std::span<GLVertex2D> destination)
{
    Q_ASSERT(int(destination.size()) >= size());
    std::copy(cbegin(), cend(), destination.begin());
}

void RenderGeometry::appendWindowVertex(const WindowVertex &windowVertex, qreal deviceScale)
{
    GLVertex2D vertex;
    Facet::facet_mesh_vertex(windowVertex, deviceScale, m_vertexSnappingMode == VertexSnappingMode::Round, vertex);
    append(vertex);
}

void RenderGeometry::appendWindowQuad(const WindowQuad &quad, qreal deviceScale)
{
    GLVertex2D triangles[6];
    Facet::facet_mesh_whole(quad, deviceScale, m_vertexSnappingMode == VertexSnappingMode::Round, triangles);
    std::copy_n(triangles, 6, std::back_inserter(*this));
}

void RenderGeometry::appendSubQuad(const WindowQuad &quad, const RectF &subquad, qreal deviceScale)
{
    GLVertex2D triangles[6];
    Facet::facet_mesh_part(quad, subquad, deviceScale, triangles);
    std::copy_n(triangles, 6, std::back_inserter(*this));
}

void RenderGeometry::postProcessTextureCoordinates(const QMatrix4x4 &textureMatrix)
{
    if (!textureMatrix.isIdentity()) {
        const QVector2D coeff(textureMatrix(0, 0), textureMatrix(1, 1));
        const QVector2D offset(textureMatrix(0, 3), textureMatrix(1, 3));

        for (auto &vertex : (*this)) {
            vertex.texcoord = vertex.texcoord * coeff + offset;
        }
    }
}

} // namespace KWin
