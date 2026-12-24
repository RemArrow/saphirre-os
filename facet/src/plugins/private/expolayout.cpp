/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2024 Yifan Zhu <fanzhuyifan@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "expolayout.h"

#include <QQmlProperty>
#include "facet/effects.h"

namespace KWin
{

ExpoCell::ExpoCell(QQuickItem *parent)
    : QQuickItem(parent)
{
    connect(this, &ExpoCell::visibleChanged, this, [this]() {
        if (m_contentItem) {
            m_contentItem->setVisible(isVisible());
        }
    });

    // This only works for a static visual tree hierarchy.
    // TODO: Make it work with reparenting or warn if any parent in the tree changes?
    QQuickItem *ancestor = this;
    while (ancestor) {
        connect(ancestor, &QQuickItem::xChanged, this, &ExpoCell::polish);
        connect(ancestor, &QQuickItem::yChanged, this, &ExpoCell::polish);
        connect(ancestor, &QQuickItem::widthChanged, this, &ExpoCell::polish);
        connect(ancestor, &QQuickItem::heightChanged, this, &ExpoCell::polish);
        ancestor = ancestor->parentItem();
    }
}

ExpoCell::~ExpoCell()
{
    setLayout(nullptr);
}

void ExpoCell::componentComplete()
{
    QQuickItem::componentComplete();

    QQmlProperty xProperty(this, "Kirigami.ScenePosition.x", qmlContext(this));
    xProperty.connectNotifySignal(this, SLOT(updateContentItemGeometry()));
    QQmlProperty yProperty(this, "Kirigami.ScenePosition.y", qmlContext(this));
    yProperty.connectNotifySignal(this, SLOT(updateContentItemGeometry()));

    updateContentItemGeometry();
}

ExpoLayout *ExpoCell::layout() const
{
    return m_layout;
}

void ExpoCell::setLayout(ExpoLayout *layout)
{
    if (m_layout == layout) {
        return;
    }
    if (m_layout) {
        m_layout->removeCell(this);
    }
    m_layout = layout;
    if (m_layout && m_shouldLayout) {
        m_layout->addCell(this);
    }
    updateContentItemGeometry();
    Q_EMIT layoutChanged();
}

bool ExpoCell::shouldLayout() const
{
    return m_shouldLayout;
}

void ExpoCell::setShouldLayout(bool shouldLayout)
{
    if (shouldLayout == m_shouldLayout) {
        return;
    }

    m_shouldLayout = shouldLayout;

    if (m_layout) {
        if (m_shouldLayout) {
            m_layout->addCell(this);
        } else {
            m_layout->removeCell(this);
        }
    }

    Q_EMIT shouldLayoutChanged();
}

QQuickItem *ExpoCell::contentItem() const
{
    return m_contentItem;
}

void ExpoCell::setContentItem(QQuickItem *item)
{
    if (m_contentItem == item) {
        return;
    }

    if (m_contentItem) {
        disconnect(m_contentItem, &QQuickItem::parentChanged, this, &ExpoCell::updateContentItemGeometry);
    }

    m_contentItem = item;

    connect(m_contentItem, &QQuickItem::parentChanged, this, &ExpoCell::updateContentItemGeometry);

    if (m_contentItem) {
        m_contentItem->setVisible(isVisible());
    }

    updateContentItemGeometry();
    Q_EMIT contentItemChanged();
}

qreal ExpoCell::partialActivationFactor() const
{
    return m_partialActivationFactor;
}

void ExpoCell::setPartialActivationFactor(qreal factor)
{
    if (m_partialActivationFactor == factor) {
        return;
    }

    m_partialActivationFactor = factor;
    // Since this is an animation controller we want it to have immediate effect
    updateContentItemGeometry();

    Q_EMIT partialActivationFactorChanged();
}

void ExpoCell::updateLayout()
{
    if (m_layout) {
        m_layout->polish();
    }
}

qreal ExpoCell::offsetX() const
{
    return m_offsetX;
}

void ExpoCell::setOffsetX(qreal x)
{
    if (m_offsetX != x) {
        m_offsetX = x;
        updateContentItemGeometry();
        Q_EMIT offsetXChanged();
    }
}

qreal ExpoCell::offsetY() const
{
    return m_offsetY;
}

void ExpoCell::setOffsetY(qreal y)
{
    if (m_offsetY != y) {
        m_offsetY = y;
        updateContentItemGeometry();
        Q_EMIT offsetYChanged();
    }
}

qreal ExpoCell::naturalX() const
{
    return m_naturalX;
}

void ExpoCell::setNaturalX(qreal x)
{
    if (m_naturalX != x) {
        m_naturalX = x;
        updateLayout();
        Q_EMIT naturalXChanged();
    }
}

qreal ExpoCell::naturalY() const
{
    return m_naturalY;
}

void ExpoCell::setNaturalY(qreal y)
{
    if (m_naturalY != y) {
        m_naturalY = y;
        updateLayout();
        Q_EMIT naturalYChanged();
    }
}

qreal ExpoCell::naturalWidth() const
{
    return m_naturalWidth;
}

void ExpoCell::setNaturalWidth(qreal width)
{
    if (m_naturalWidth != width) {
        m_naturalWidth = width;
        updateLayout();
        Q_EMIT naturalWidthChanged();
    }
}

qreal ExpoCell::naturalHeight() const
{
    return m_naturalHeight;
}

void ExpoCell::setNaturalHeight(qreal height)
{
    if (m_naturalHeight != height) {
        m_naturalHeight = height;
        updateLayout();
        Q_EMIT naturalHeightChanged();
    }
}

RectF ExpoCell::naturalRect() const
{
    return RectF(m_naturalX, m_naturalY, m_naturalWidth, m_naturalHeight);
}

QMarginsF ExpoCell::margins() const
{
    return m_margins;
}

QString ExpoCell::persistentKey() const
{
    return m_persistentKey;
}

void ExpoCell::setPersistentKey(const QString &key)
{
    if (m_persistentKey != key) {
        m_persistentKey = key;
        updateLayout();
        Q_EMIT persistentKeyChanged();
    }
}

qreal ExpoCell::bottomMargin() const
{
    return m_margins.bottom();
}

void ExpoCell::setBottomMargin(qreal margin)
{
    if (m_margins.bottom() != margin) {
        m_margins.setBottom(margin);
        update();
        Q_EMIT bottomMarginChanged();
    }
}

void ExpoCell::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    updateContentItemGeometry();
    QQuickItem::geometryChange(newGeometry, oldGeometry);
}

void ExpoCell::updateContentItemGeometry()
{
    if (!m_contentItem) {
        return;
    }

    RectF rect = mapRectToItem(m_contentItem->parentItem(), boundingRect());

    rect = Facet::facet_expo_move(rect, naturalRect(), m_offsetX, m_offsetY, m_partialActivationFactor);

    m_contentItem->setX(rect.x());
    m_contentItem->setY(rect.y());
    m_contentItem->setSize(rect.size());
}

ExpoLayout::ExpoLayout(QQuickItem *parent)
    : QQuickItem(parent)
{
}

ExpoLayout::PlacementMode ExpoLayout::placementMode() const
{
    return m_placementMode;
}

void ExpoLayout::setPlacementMode(PlacementMode mode)
{
    if (m_placementMode != mode) {
        m_placementMode = mode;
        polish();
        Q_EMIT placementModeChanged();
    }
}

bool ExpoLayout::isReady() const
{
    return m_ready;
}

void ExpoLayout::setReady()
{
    if (!m_ready) {
        m_ready = true;
        Q_EMIT readyChanged();
    }
}

void ExpoLayout::forceLayout()
{
    updatePolish();
}

void ExpoLayout::updateCellsMapping()
{
    for (ExpoCell *cell : m_cells) {
        cell->polish();
    }
}

void ExpoLayout::addCell(ExpoCell *cell)
{
    Q_ASSERT(!m_cells.contains(cell));
    m_cells.append(cell);
    polish();
}

void ExpoLayout::removeCell(ExpoCell *cell)
{
    m_cells.removeOne(cell);
    polish();
}

void ExpoLayout::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    if (newGeometry.size() != oldGeometry.size()) {
        polish();
    }
    QQuickItem::geometryChange(newGeometry, oldGeometry);
}

void ExpoLayout::updatePolish()
{
    if (m_cells.isEmpty()) {
        setReady();
        return;
    }

    std::sort(m_cells.begin(), m_cells.end(), [](const ExpoCell *a, const ExpoCell *b) {
        return a->persistentKey() < b->persistentKey();
    });

    QList<Facet::Cell> cells;
    cells.reserve(m_cells.size());
    for (const ExpoCell *cell : std::as_const(m_cells)) {
        const QMarginsF m = cell->margins();
        cells.append({cell->naturalRect(), {m.left(), m.top(), m.right(), m.bottom()}});
    }
    const Facet::Layout layout{
        width(), height(), {m_relativeMarginLeft, m_relativeMarginTop, m_relativeMarginRight, m_relativeMarginBottom},
        m_relativeMinLength, m_maxGapRatio, m_maxScale, m_idealWidthRatio, m_searchTolerance, placementMode() != Rows,
    };
    Facet::facet_expo(layout, cells.data(), cells.size());
    for (qsizetype i = 0; i < cells.size(); ++i) {
        ExpoCell *cell = m_cells[i];
        const RectF &rect = cells[i].frame;
        if (m_ready) {
            // Use setProperty so the QML side can animate with Behavior
            cell->setProperty("x", rect.x());
            cell->setProperty("y", rect.y());
            cell->setProperty("width", rect.width());
            cell->setProperty("height", rect.height());
        } else {
            cell->setX(rect.x());
            cell->setY(rect.y());
            cell->setWidth(rect.width());
            cell->setHeight(rect.height());
        }
    }
    setReady();
}

}

#include "moc_expolayout.cpp"
