// Everything around Night Light, for tests/facet/night.cpp. It's there once for each side.
enum NightLightMode { Constant, DarkLight };

// Whoever sends a signal. Only the session has two of them, and the first one takes a bool.
struct Sender
{
    std::vector<std::function<void(bool)>> slots_, others;
    void send(bool value = false)
    {
        // Whoever listens may delete the sender.
        for (const auto calls = slots_; const auto &call : calls) {
            call(value);
        }
    }
};

struct QTimer : Sender
{
    bool once = false, running = false;
    int interval = -1;
    qint64 due = 0;
    void setSingleShot(bool single) { once = single; }
    void start(int time);
    void stop() { running = false; }
    void timeout() { }
};
struct QAction : Sender
{
    QAction(void *) { }
    void setProperty(auto &&...) { }
    void setObjectName(auto &&...) { }
    void setText(auto &&...) { }
    void triggered() { }
};
struct KGlobalAccel
{
    static void setGlobalShortcut(auto &&...) { }
};
struct KConfigWatcher : Sender
{
    using Ptr = QSharedPointer<KConfigWatcher>;
    static Ptr create(int);
    void configChanged() { }
};
struct KSystemClockSkewNotifier : Sender
{
    bool active = false;
    KSystemClockSkewNotifier(void *);
    void setActive(bool on) { active = on; }
    void skewed() { }
};
struct Session : Sender
{
    void activeChanged(bool) { }
    void awoke() { }
};
struct BackendOutput
{
    void setChannelFactors(const QVector3D &factors);
};
struct OutputBackend : Sender
{
    void outputAdded() { }
    QList<BackendOutput *> outputs() const;
};
struct KDarkLightScheduleProvider : Sender
{
    KDarkLightScheduleProvider(const QString &state);
    ~KDarkLightScheduleProvider();
    KDarkLightSchedule schedule() const;
    QString state() const { return QStringLiteral("as it is"); }
    void scheduleChanged() { }
};
struct NightLightState
{
    QString state() const { return {}; }
    void setState(const QString &) { }
    void save();
};

struct World
{
    qint64 clock = 0;
    Scene scene;
    BackendOutput outputs[2];
    Session theSession;
    OutputBackend backend;
    KConfigWatcher::Ptr watcher;
    KDarkLightScheduleProvider *provider = nullptr;
    KSystemClockSkewNotifier *notifier = nullptr;
    std::vector<qint64> notes;

    QDateTime now() const { return QDateTime::fromMSecsSinceEpoch(clock); }
    int config() const { return 0; }
    Session *session() { return &theSession; }
    OutputBackend *outputBackend() { return &backend; }
    QNoDebug complain()
    {
        notes.push_back(-1);
        return {};
    }
};
static World *world;
static World *kwinApp() { return world; }

void QTimer::start(int time)
{
    interval = time;
    due = world->clock + time;
    running = true;
}
KConfigWatcher::Ptr KConfigWatcher::create(int) { return world->watcher = Ptr::create(); }
KSystemClockSkewNotifier::KSystemClockSkewNotifier(void *) { world->notifier = this; }
void BackendOutput::setChannelFactors(const QVector3D &factors) { world->notes.insert(world->notes.end(), {-2, this - world->outputs, qint64(factors.x())}); }
QList<BackendOutput *> OutputBackend::outputs() const { return {&world->outputs[0], &world->outputs[1]}; }
KDarkLightScheduleProvider::KDarkLightScheduleProvider(const QString &) { world->provider = this; }
KDarkLightScheduleProvider::~KDarkLightScheduleProvider() { world->provider = nullptr; }
KDarkLightSchedule KDarkLightScheduleProvider::schedule() const { return KDarkLightSchedule(world->scene.cycles); }
void NightLightState::save() { world->notes.push_back(-3); }
[[maybe_unused]] static QVector3D sampleColorTemperature(int kelvin) { return QVector3D(kelvin, 0, 0); }
[[maybe_unused]] static QVector3D nightLightFactors(int kelvin) { return QVector3D(kelvin, 0, 0); }

struct NightLightSettings
{
    static void instance(int) { }
    static NightLightSettings *self()
    {
        static NightLightSettings settings;
        return &settings;
    }
    void load() { }
    bool active() const { return world->scene.enabled; }
    NightLightMode mode() const { return NightLightMode(world->scene.mode); }
    int dayTemperature() const { return world->scene.day; }
    int nightTemperature() const { return world->scene.night; }
};

struct QDBusMessage
{
    QVariantList arguments;
    static QDBusMessage createMethodCall(auto &&...) { return {}; }
    void setArguments(const QVariantList &list) { arguments = list; }
};
struct QDBusConnection
{
    static QDBusConnection sessionBus() { return {}; }
    void asyncCall(const QDBusMessage &message)
    {
        for (const QVariant &argument : message.arguments) {
            world->notes.push_back(qHash(argument.toString()));
        }
    }
};
static QString i18n(const char *text) { return QString::fromUtf8(text); }
static QString i18nc(const char *, const char *text) { return QString::fromUtf8(text); }

struct NightLightManager;
struct NightLightDBusInterface
{
    NightLightDBusInterface(NightLightManager *) { }
};

// What QObject would do
struct Plugin : Sender
{
    virtual ~Plugin() = default;
    template<typename From, typename Class, typename... Values, typename To, typename Call>
    void connect(From *from, void (Class::*)(Values...), To *to, Call call)
    {
        const auto slot = [to, call](bool value) {
            if constexpr (std::is_member_function_pointer_v<Call>) {
                (to->*call)();
            } else if constexpr (std::is_invocable_v<Call, bool>) {
                call(value);
            } else {
                call();
            }
        };
        const bool second = std::is_same_v<Class, Session> && sizeof...(Values) == 0;
        (second ? from->others : from->slots_).push_back(slot);
    }
};
