/*
    SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "utils/svgcursorreader.h"
#include "facet/cursor.h"
#include "utils/common.h"

#include <QDir>
#include <QFile>
#include <QPainter>
#include <QSvgRenderer>

namespace KWin
{

QList<CursorSprite> SvgCursorReader::load(const QString &containerPath, int desiredSize, qreal devicePixelRatio)
{
    const QDir containerDir(containerPath);

    QFile metadata(containerDir.filePath(QStringLiteral("metadata.json")));
    const QByteArray description = metadata.open(QIODevice::ReadOnly | QIODevice::Text) ? metadata.readAll() : QByteArray();

    QList<CursorSprite> sprites;
    uint64_t usedPixels = 0;
    auto draw = [&](const Facet::CursorDrawing &drawing) {
        const QString filePath = containerDir.filePath(QString(reinterpret_cast<const QChar *>(drawing.file), drawing.fileLen));

        QSvgRenderer renderer(filePath);
        const QSize size = renderer.defaultSize();
        Facet::CursorDrawn drawn;
        const bool fits = renderer.isValid() && Facet::facet_theme_drawn(size.width(), size.height(), drawing.nominalSize, desiredSize, devicePixelRatio, usedPixels, drawn);
        // Null if a side is too long for Qt. With such a picture, nobody would look for another cursor.
        QImage image = fits ? QImage(drawn.width, drawn.height, QImage::Format_ARGB32_Premultiplied) : QImage();
        if (image.isNull()) {
            qCWarning(KWIN_CORE) << "Failed to render" << filePath;
            return false;
        }
        image.fill(Qt::transparent);

        // Set the device pixel ratio only after rendering, QtSvg renders filtered content
        // at logical resolution otherwise, see QTBUG-151165.
        QPainter painter(&image);
        renderer.render(&painter, image.rect());
        painter.end();
        image.setDevicePixelRatio(devicePixelRatio);

        sprites.append(CursorSprite(image, QPointF(drawing.hotspotX, drawing.hotspotY) * drawn.scale, std::chrono::milliseconds(drawing.delay)));
        return true;
    };
    const bool complete = Facet::facet_theme_drawings(description.constData(), description.size(), &draw, [](void *context, const Facet::CursorDrawing &drawing) {
        return (*static_cast<decltype(draw) *>(context))(drawing);
    });
    if (!complete) {
        qCWarning(KWIN_CORE) << "Failed to load the cursor in" << containerPath;
        return {};
    }
    return sprites;
}

} // namespace KWin
