// What the filters in accesskeys.cpp use of KWin, once for the original and once for ours. It writes down what they do.
struct Xkb
{
    enum Modifier { NoModifier = 0, Shift = 1, Lock = 2, Control = 4, Mod1 = 8, Num = 16, Mod3 = 32, Mod4 = 64, Mod5 = 128 };
    void setModifierLatched(Modifier modifier, bool on) { latched = on ? latched | modifier : latched & ~modifier; }
    void setModifierLocked(Modifier modifier, bool on) { locked = on ? locked | modifier : locked & ~modifier; }
    void forwardModifiers() { ++forwarded; }
    void modifierStateChanged() { ++changed; }
    int latched = 0, locked = 0, forwarded = 0, changed = 0;
};
struct Input
{
    void installInputEventFilter(void *) { installed = true; }
    void uninstallInputEventFilter(void *) { installed = false; }
    void addInputDevice(void *) { ++devices; }
    void removeInputDevice(void *) { --devices; }
    Input *keyboard() { return this; }
    Xkb *xkb() { return &keys; }
    bool installed = false;
    int devices = 0;
    Xkb keys;
};
static Input theInput;
static Input *input() { return &theInput; }

static int bells = 0;
struct Effect
{
    enum Feature { SystemBell };
    Effect *provides(Feature) { return this; }
    void perform(Feature, const QVariantList &) { ++bells; }
};
static Effect theEffect;
static Effect *effects = &theEffect;

static QStringList notifications;
struct KNotification
{
    KNotification(const char *) { }
    void setComponentName(const char *) { }
    void setText(const QString &text) { notifications << text; }
    void sendEvent() { delete this; }
};

// Only one update after a click matters, however many are asked for.
struct QTimer
{
    template<typename F>
    static void singleShot(int, void *, F) { later = true; }
    void start() { running = true; ++starts; }
    void stop() { running = false; }
    void setInterval(int msec) { interval = msec; }
    static inline bool later = false;
    bool running = false;
    int starts = 0, interval = 0;
};

struct MouseKeysInputDevice
{
    void pointerMotion(QPointF delta, QPointF, std::chrono::microseconds, void *) { moves << delta; }
    void pointerFrame(void *) { ++frames; }
    void pointerButtonChanged(quint32 button, PointerButtonState state, std::chrono::microseconds, void *) { clicks << qMakePair(int(button), int(state)); }
    static inline QList<QPointF> moves;
    static inline QList<std::pair<int, int>> clicks;
    static inline int frames = 0;
};
