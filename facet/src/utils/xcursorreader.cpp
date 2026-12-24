/*
    SPDX-FileCopyrightText: 2024 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "utils/xcursorreader.h"

#include "facet/cursor.h"

#include <QFile>

namespace KWin
{

QList<CursorSprite> XCursorReader::load(const QString &filePath, int desiredSize, qreal devicePixelRatio)
{
    QFile file(filePath);
    if (!file.open(QFile::ReadOnly)) {
        return {};
    }
    const QByteArray data = file.readAll();

    struct Context
    {
        const int desiredSize;
        QList<CursorSprite> sprites;
    } context{desiredSize, {}};

    Facet::facet_cursor_load(reinterpret_cast<const uint8_t *>(data.constData()), data.size(), std::max(0, int(desiredSize * devicePixelRatio)), &context, [](void *opaque, const Facet::CursorImage &source) {
        auto context = static_cast<Context *>(opaque);
        const qreal scale = std::max(qreal(1), qreal(source.nominalSize) / context->desiredSize);
        const QPointF hotspot(source.hotspotX, source.hotspotY);

        QImage image(source.width, source.height, QImage::Format_ARGB32_Premultiplied);
        if (image.isNull()) {
            return;
        }
        image.setDevicePixelRatio(scale);
        Q_ASSERT(size_t(image.sizeInBytes()) == source.bytes);
        memcpy(image.bits(), source.pixels, source.bytes);
        context->sprites.append(CursorSprite(image, hotspot / scale, std::chrono::milliseconds(source.delay)));
    });

    return context.sprites;
}

} // namespace KWin
