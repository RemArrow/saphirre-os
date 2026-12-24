// What the magnifier's prePaintScreen uses, for tests/facet/motion.cpp. Everything is open to the test.
struct ZoomEffect
{
    enum MouseTrackingType {
        MouseTrackingProportional = 0,
        MouseTrackingCentered = 1,
        MouseTrackingPush = 2,
        MouseTrackingDisabled = 3,
        MouseTrackingCenteredStrict = 4,
    };
    void prePaintScreen(ScreenPrePaintData &data);
    bool screenExistsAt(const QPoint &point) const
    {
        const Output *output = effects->screenAt(point);
        return output && output->geometry().contains(point);
    }
    std::chrono::milliseconds animationTime(std::chrono::milliseconds time) const { return time * 2; }

    double m_zoom = 1.0;
    double m_targetZoom = 1.0;
    double m_sourceZoom = 1.0;
    double m_prevZoom = 1.0;
    double m_zoomFactor = 1.25;
    MouseTrackingType m_mouseTracking = MouseTrackingProportional;
    QPoint m_cursorPoint;
    QPoint m_prevPoint;
    QTime m_lastMouseEvent;
    int m_xMove = 0;
    int m_yMove = 0;
    int m_xTranslation = 0;
    int m_yTranslation = 0;
    FakeClock m_clock;
    std::optional<QPoint> m_focusPoint;
    QTime m_lastFocusEvent;
    int m_focusDelay = 350;

    auto state() const
    {
        return std::tuple(m_zoom, m_prevZoom, m_prevPoint.x(), m_prevPoint.y(), m_xMove, m_yMove, m_xTranslation, m_yTranslation, m_focusPoint);
    }
};
