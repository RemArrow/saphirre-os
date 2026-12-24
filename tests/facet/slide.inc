// What a slide from one virtual desktop to another uses, for tests/facet/motion.cpp. Everything is open to the test.
struct SlideEffectScreen
{
    enum class State {
        Inactive,
        ActiveAnimation,
        ActiveGesture,
    };
    void startAnimation(const QPointF &oldPos, VirtualDesktop *current, EffectWindow *movingWindow = nullptr);
    void desktopChanged(VirtualDesktop *old, VirtualDesktop *current, EffectWindow *with);
    void desktopChanging(VirtualDesktop *old, QPointF desktopOffset, EffectWindow *with);
    void desktopChangingCancelled();
    void prepareSwitching() { }
    QPointF moveInsideDesktopGrid(QPointF p);
    QPointF forcePositivePosition(QPointF p) const;
    void optimizePath();

    State m_state = State::Inactive;
    SpringMotion m_motionX;
    SpringMotion m_motionY;
    QPointF m_startPos;
    QPointF m_endPos;
    QPointF m_gesturePos;
    EffectWindow *m_movingWindow = nullptr;
    FakeClock m_clock;
    const Output *m_screen = nullptr;

    // QPointF would call almost the same places equal.
    auto state() const
    {
        return std::tuple(int(m_state), m_startPos.x(), m_startPos.y(), m_endPos.x(), m_endPos.y(), m_gesturePos.x(), m_gesturePos.y(), m_motionX.position(), m_motionX.velocity(),
                          m_motionY.position(), m_motionY.velocity(), m_motionX.anchor(), m_motionY.anchor(), m_motionX.isMoving(), m_motionY.isMoving());
    }
};
