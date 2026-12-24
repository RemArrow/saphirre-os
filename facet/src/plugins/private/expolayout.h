/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2024 Yifan Zhu <fanzhuyifan@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#pragma once

#include "core/rect.h"

#include <QList>
#include <QObject>
#include <QQuickItem>

namespace KWin
{

class ExpoCell;

/**
 * @brief Adapts the algorithm from [0] to layout the windows intelligently.
 *
 * Design goals:
 * - use screen space efficiently, given diverse geometries of windows
 * - be aesthetically pleasing
 * - and minimize movement of windows from initial positions
 *
 * More concretely, the algorithm produces a layered layout, where each layer,
 * or strip, is a row or column. The algorithm tries to ensure that different
 * strips have similar widths, and uses binary search to find a packing with
 * similar aspect ratio to the layout area. Within each strip, the algorithm
 * tries to minimize horizontal movement (for rows) or vertical movement (for
 * columns) of the windows.
 *
 * [0] Hirschberg, Daniel S., and Lawrence L. Larmore. "The least weight
 * subsequence problem." SIAM Journal on Computing 16.4 (1987): 628-638.
 */
class ExpoLayout : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT

    // Place windows in rows or columns.
    Q_PROPERTY(PlacementMode placementMode READ placementMode WRITE setPlacementMode NOTIFY placementModeChanged)
    Q_PROPERTY(bool ready READ isReady NOTIFY readyChanged)
    /**
     * Stop binary search when the two candidate strip widths are within tol (as a fraction of the larger strip width).
     * Default is 0.2.
     */
    Q_PROPERTY(qreal searchTolerance MEMBER m_searchTolerance NOTIFY searchToleranceChanged)
    /**
     * The ideal sum of window widths in a strip (including added margins), as a fraction of the strip width. *MUST* be strictly less than 1.
     * Default is 0.8.
     */
    Q_PROPERTY(qreal idealWidthRatio MEMBER m_idealWidthRatio NOTIFY idealWidthRatioChanged)
    /**
     * Left margin size, as a ratio of the short side of layout area. Default is 0.07.
     * The margins are added to each window before layout.
     */
    Q_PROPERTY(qreal relativeMarginLeft MEMBER m_relativeMarginLeft NOTIFY relativeMarginLeftChanged)
    /**
     * Right margin size, as a ratio of the short side of layout area. Default is 0.07.
     * The margins are added to each window before layout.
     */
    Q_PROPERTY(qreal relativeMarginRight MEMBER m_relativeMarginRight NOTIFY relativeMarginRightChanged)
    /**
     * Top margin size, as a ratio of the short side of layout area. Default is 0.07.
     * The margins are added to each window before layout.
     */
    Q_PROPERTY(qreal relativeMarginTop MEMBER m_relativeMarginTop NOTIFY relativeMarginTopChanged)
    /**
     * Bottom margin size, as a ratio of the short side of layout area. Default is 0.07.
     * The margins are added to each window before layout.
     */
    Q_PROPERTY(qreal relativeMarginBottom MEMBER m_relativeMarginBottom NOTIFY relativeMarginBottomChanged)
    /**
     * Minimal length of windows, as a ratio of the short side of layout area.
     * Smaller windows will be resized to this. Default is 0.15.
     */
    Q_PROPERTY(qreal relativeMinLength MEMBER m_relativeMinLength NOTIFY relativeMinLengthChanged)
    /**
     * Maximum additional gap between windows, as a ratio of normal spacing (2*margin). Default is 1.5.
     */
    Q_PROPERTY(qreal maxGapRatio MEMBER m_maxGapRatio NOTIFY maxGapRatioChanged)
    /**
     * Maximum scale applied to windows, *after* the minimum length is enforced. Default is 1.0.
     */
    Q_PROPERTY(qreal maxScale MEMBER m_maxScale NOTIFY maxScaleChanged)

public:
    enum PlacementMode : uint {
        Rows,
        Columns,
    };
    Q_ENUM(PlacementMode)

    explicit ExpoLayout(QQuickItem *parent = nullptr);

    PlacementMode placementMode() const;
    void setPlacementMode(PlacementMode mode);

    void addCell(ExpoCell *cell);
    void removeCell(ExpoCell *cell);

    bool isReady() const;
    void setReady();

    Q_INVOKABLE void forceLayout();
    Q_INVOKABLE void updateCellsMapping();

protected:
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void updatePolish() override;

Q_SIGNALS:
    void placementModeChanged();
    void readyChanged();
    void searchToleranceChanged();
    void idealWidthRatioChanged();
    void relativeMarginLeftChanged();
    void relativeMarginRightChanged();
    void relativeMarginTopChanged();
    void relativeMarginBottomChanged();
    void relativeMinLengthChanged();
    void maxGapRatioChanged();
    void maxScaleChanged();

private:
    QList<ExpoCell *> m_cells;
    PlacementMode m_placementMode = Rows;
    bool m_ready = false;

    qreal m_searchTolerance = 0.2;
    qreal m_idealWidthRatio = 0.8;
    qreal m_relativeMarginLeft = 0.07;
    qreal m_relativeMarginRight = 0.07;
    qreal m_relativeMarginTop = 0.07;
    qreal m_relativeMarginBottom = 0.07;
    qreal m_relativeMinLength = 0.15;
    qreal m_maxGapRatio = 1.5;
    qreal m_maxScale = 1.0;
};

class ExpoCell : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(ExpoLayout *layout READ layout WRITE setLayout NOTIFY layoutChanged)
    Q_PROPERTY(QQuickItem *contentItem READ contentItem WRITE setContentItem NOTIFY contentItemChanged)
    Q_PROPERTY(qreal partialActivationFactor READ partialActivationFactor WRITE setPartialActivationFactor NOTIFY partialActivationFactorChanged)
    Q_PROPERTY(bool shouldLayout READ shouldLayout WRITE setShouldLayout NOTIFY shouldLayoutChanged)
    Q_PROPERTY(qreal offsetX READ offsetX WRITE setOffsetX NOTIFY offsetXChanged)
    Q_PROPERTY(qreal offsetY READ offsetY WRITE setOffsetY NOTIFY offsetYChanged)
    Q_PROPERTY(qreal naturalX READ naturalX WRITE setNaturalX NOTIFY naturalXChanged)
    Q_PROPERTY(qreal naturalY READ naturalY WRITE setNaturalY NOTIFY naturalYChanged)
    Q_PROPERTY(qreal naturalWidth READ naturalWidth WRITE setNaturalWidth NOTIFY naturalWidthChanged)
    Q_PROPERTY(qreal naturalHeight READ naturalHeight WRITE setNaturalHeight NOTIFY naturalHeightChanged)
    Q_PROPERTY(QString persistentKey READ persistentKey WRITE setPersistentKey NOTIFY persistentKeyChanged)
    Q_PROPERTY(qreal bottomMargin READ bottomMargin WRITE setBottomMargin NOTIFY bottomMarginChanged)

public:
    explicit ExpoCell(QQuickItem *parent = nullptr);
    ~ExpoCell() override;

    void componentComplete() override;

    ExpoLayout *layout() const;
    void setLayout(ExpoLayout *layout);

    bool shouldLayout() const;
    void setShouldLayout(bool layout);

    QQuickItem *contentItem() const;
    void setContentItem(QQuickItem *item);

    qreal partialActivationFactor() const;
    void setPartialActivationFactor(qreal factor);

    qreal offsetX() const;
    void setOffsetX(qreal x);

    qreal offsetY() const;
    void setOffsetY(qreal y);

    qreal naturalX() const;
    void setNaturalX(qreal x);

    qreal naturalY() const;
    void setNaturalY(qreal y);

    qreal naturalWidth() const;
    void setNaturalWidth(qreal width);

    qreal naturalHeight() const;
    void setNaturalHeight(qreal height);

    RectF naturalRect() const;
    QMarginsF margins() const;

    QString persistentKey() const;
    void setPersistentKey(const QString &key);

    qreal bottomMargin() const;
    void setBottomMargin(qreal margin);

protected:
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;

Q_SIGNALS:
    void layoutChanged();
    void shouldLayoutChanged();
    void contentItemChanged();
    void partialActivationFactorChanged();
    void offsetXChanged();
    void offsetYChanged();
    void naturalXChanged();
    void naturalYChanged();
    void naturalWidthChanged();
    void naturalHeightChanged();
    void persistentKeyChanged();
    void bottomMarginChanged();

private Q_SLOTS:
    void updateContentItemGeometry();

private:
    void updateLayout();

    QString m_persistentKey;
    qreal m_offsetX = 0;
    qreal m_offsetY = 0;
    qreal m_naturalX = 0;
    qreal m_naturalY = 0;
    qreal m_naturalWidth = 0;
    qreal m_naturalHeight = 0;
    QMarginsF m_margins;
    QPointer<ExpoLayout> m_layout;
    QPointer<QQuickItem> m_contentItem;
    qreal m_partialActivationFactor = 1.0;
    bool m_shouldLayout = true;
};

}
