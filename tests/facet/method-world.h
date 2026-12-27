// Included once per side, before what method.sh cuts out. The windows do what KWin's do when they are asked to show, hide
// or close themselves, and tell the input method about it at once, as the signals would.
struct InputMethod;
struct InputPanelV1Window
{
    using Mode = Modes::Mode;
    Mode m_mode = Mode::None;
    bool m_allowed = false, m_requestedToBeShown = false, m_wasEverMapped = false;
    bool mapped = false, deleted = false, ready = false, hidden = false;
    RectF frame, place;
    InputMethod *listener = nullptr; // from setPanel on
    Mode mode() const { return m_mode; }
    auto surface() const { return this; }
    bool isMapped() const { return mapped; }
    bool isDeleted() const { return deleted; }
    bool readyForPainting() const { return ready; }
    bool isShown() const { return !deleted && !hidden; }
    RectF frameGeometry() const { return frame; }
    void settle(Mode mode);
    void destroyWindow();
    void setHidden(bool hide);
    void resetPosition();
    void markAsMapped();
    void allow();
    void show();
    void hide();
    void handleMapped();
    void handleUnmapped();
    void maybeShow();
    bool wasUnmapped() const;
};

struct TabletModeManager
{
    using ConfiguredMode = Modes::ConfiguredMode;
    ConfiguredMode m_configuredMode = ConfiguredMode::Auto;
    bool m_isTabletMode = false, m_detecting = false;
    void tabletModeAvailableChanged(bool on) { record("available", on); }
    void tabletModeChanged(bool on) { record("tablet", on, effectiveTabletMode()); }
    void refreshSettings();
    void setIsTablet(bool);
    void setTabletModeAvailable(bool);
    bool isTabletModeAvailable() const;
    bool effectiveTabletMode() const;
};

struct IdleInhibition
{
    void inhibit(Window *) { record("inhibit"); }
    void uninhibit(Window *) { record("uninhibit"); }
    void update(Window *);
};
struct IdleDetector
{
    using OperatingMode = Modes::OperatingMode;
    OperatingMode m_mode = OperatingMode::FollowsInhibitors;
    bool m_isInhibited = false, m_isIdle = false;
    Timer m_timer;
    int m_timeout = 37000;
    void idle() { record("idle"); }
    void resumed() { record("resumed"); }
    void setInhibited(bool);
    void activity();
    void markAsIdle();
    void markAsResumed();
};
