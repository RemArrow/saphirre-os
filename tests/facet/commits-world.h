// Stand-ins for everything around DrmCommitThread. commits.cpp includes this twice, once around KWin's original code and
// once around ours. The thread runs on the only real one there is: whenever it waits or sleeps, the made-up clock moves on
// and the main thread does what is planned until then.
struct World;
static World *world = nullptr;

struct Thread
{
    std::function<void()> work;
    bool interrupted = false;
    static Thread *create(auto &&work) { return new Thread{work}; }
    static Thread *currentThread();
    bool isInterruptionRequested() const;
    void requestInterruption() { interrupted = true; }
    void setObjectName(const QString &) { }
    void start() { }
    void wait() { }
};
struct Mutex
{
    void lock() { held = true; }
    void unlock() { held = false; }
    bool held = false;
};
static void sleepUntil(TimePoint until, const std::function<bool()> &stopped = [] { return false; });
struct Condition
{
    void notify_all() { woken = true; }
    void notify_one() { woken = true; }
    void wait(std::unique_lock<Mutex> &lock);
    std::cv_status wait_until(std::unique_lock<Mutex> &lock, TimePoint until);
    bool wait_until(std::unique_lock<Mutex> &lock, TimePoint until, const auto &stopped)
    {
        lock.unlock();
        if (!stopped()) {
            sleepUntil(until, stopped);
        }
        lock.lock();
        return stopped();
    }
    std::cv_status wait_for(std::unique_lock<Mutex> &lock, std::chrono::nanoseconds time) { return wait_until(lock, now + time); }
    bool woken = false;
};
static void gainRealTime() { }
template<typename T> static void later(T *object, void (T::*function)(), Qt::ConnectionType);

struct DrmDevice
{
    QByteArray driverName() const { return {}; }
    bool isAmdgpu() const { return false; }
    bool isNvidia() const { return false; }
    bool isI915() const { return false; }
    bool isIntelXE() const { return false; }
};
class DrmCommit;
class DrmGpu
{
public:
    static constexpr std::chrono::milliseconds s_pageflipTimeout = 5s;
    bool atomicModeSetting() const { return true; }
    const DrmDevice *drmDevice() const { return &device; }
    DrmDevice device;
    void dispatchEvents();
    void addDefunctCommit(std::unique_ptr<DrmCommit> &&);
    void startOver();
    void lookAgain() { note("looks again", {}); }
    bool needsModeset() const { return false; }
    void maybeModeset(std::nullptr_t, std::nullptr_t) { }
};
struct DrmPlane
{
    int number;
};
struct DrmProperty;
struct DrmBlob;
struct DrmPipeline;
struct DrmCrtc;
template<typename T> struct DrmEnumProperty;
struct DrmFramebuffer
{
    TimePoint ready;
    bool isReadable() const { return now >= ready; }
    void setDeadline(TimePoint deadline) { note("deadline", {number(deadline)}); }
};
struct OutputFrame
{
    ~OutputFrame()
    {
        if (!mainThread) {
            ++droppedByThread;
        }
    }
};

#include "commits-commit.inc"

DrmCommit::DrmCommit(DrmGpu *gpu) : m_gpu(gpu) { }
DrmCommit::DrmCommit(const DrmCommit &other) : DrmCommit(other.m_gpu) { m_defunct = other.m_defunct; }
DrmCommit::~DrmCommit() = default;
void DrmCommit::setDefunct() { m_defunct = true; }
DrmAtomicCommit::DrmAtomicCommit(DrmGpu *gpu, const QList<DrmPipeline *> &pipelines) : DrmCommit(gpu), m_pipelines(pipelines) { }
void DrmAtomicCommit::pageFlipped(std::chrono::nanoseconds) { }
void DrmAtomicCommit::failed(const std::unordered_set<DrmPlane *> &planes) { failures += mainThread && !planes.empty() ? 1 : 1000; }
std::vector<std::shared_ptr<DrmFramebuffer>> DrmAtomicCommit::lost() { return {}; }
static std::vector<int64_t> contents(const DrmAtomicCommit &commit)
{
    std::map<std::pair<uint32_t, uint32_t>, uint64_t> all;
    for (const auto &[object, properties] : commit.m_properties) {
        for (const auto &[property, value] : properties) {
            all[{object, property}] = value;
        }
    }
    std::vector<int64_t> list{commit.m_targetPageflipTime ? number(*commit.m_targetPageflipTime) : -1, commit.m_allowedVrrDelay ? commit.m_allowedVrrDelay->count() : -1, commit.m_vrr ? *commit.m_vrr : -1, commit.isTearing(), int64_t(commit.m_planes.size())};
    for (const auto &[what, value] : all) {
        list.insert(list.end(), {what.first, what.second, int64_t(value)});
    }
    return list;
}
std::expected<void, OutputError> DrmAtomicCommit::test()
{
    note("test", contents(*this));
    return driver.refuses() ? std::unexpected(OutputError{}) : std::expected<void, OutputError>();
}

class DrmLegacyCommit : public DrmCommit
{
public:
    void pageFlipped(std::chrono::nanoseconds) override { }
    std::vector<std::shared_ptr<DrmFramebuffer>> lost() override { return {}; }
};

#ifdef ORIGINAL
#include "commits-old.inc"
#else
#include "commits-new.inc"
#endif

struct World
{
    DrmGpu gpu;
    std::vector<std::unique_ptr<DrmPlane>> planes;
    std::unique_ptr<DrmCommitThread> thread;
    std::vector<Event> events; // the last one comes first
    std::deque<std::function<void()>> queue;
    std::vector<std::pair<TimePoint, TimePoint>> flips; // when they are told, and what for
    int64_t interval;
    End end = End::Never;
    bool ending = false;
    std::optional<std::set<int64_t>> arriving; // the only commits that get to the screen

    explicit World(const Plan &plan)
        : events(plan.events)
        , interval(plan.interval)
    {
        now = TimePoint(1000s), mainThread = true;
        world = this;
        driver = {plan.seed, plan.moody};
        for (int i = 0; i < 6; ++i) {
            planes.push_back(std::make_unique<DrmPlane>(i));
        }
        thread = std::make_unique<DrmCommitThread>(&gpu, QString());
        if (!plan.unknownMode) {
            note("margin", {thread->setModeInfo(plan.refresh, std::chrono::nanoseconds(plan.vblank)).count()});
        }
    }
    ~World()
    {
        mainThread = true;
        thread.reset();
        queue.clear();
        world = nullptr;
    }
    void run()
    {
        mainThread = false;
        thread->m_thread->work();
        mainThread = true;
    }

    std::unique_ptr<DrmAtomicCommit> commit(const Commit &from)
    {
        auto commit = std::make_unique<DrmAtomicCommit>(&gpu);
        for (int i = 0; i < 6; ++i) {
            if (from.planes >> i & 1) {
                DrmPlane *const plane = planes[i].get();
                commit->m_properties[i][1] = from.number;
                commit->m_properties[i][2 + from.number % 2] = from.number;
                commit->m_planes.emplace(plane);
                commit->m_buffers[plane] = from.empty ? nullptr : std::make_shared<DrmFramebuffer>(now + std::chrono::nanoseconds(from.ready));
                commit->m_frames[plane] = std::make_shared<OutputFrame>();
            }
        }
        if (from.target) {
            commit->m_targetPageflipTime = now + std::chrono::nanoseconds(*from.target);
        }
        if (from.vrr) {
            commit->m_vrr = from.vrr;
            commit->m_properties[100][1] = *from.vrr;
        }
        commit->m_mode = from.tearing ? PresentationMode::Async : PresentationMode::VSync;
        commit->setAllowedVrrDelay(from.delay ? std::optional(std::chrono::nanoseconds(*from.delay)) : std::nullopt);
        return commit;
    }
    void state()
    {
#ifdef ORIGINAL
        note("state", {number(now), number(thread->m_targetPageflipTime), number(thread->m_lastPageflip), thread->m_safetyMargin.count(), thread->m_baseSafetyMargin.count(), thread->m_additionalSafetyMargin.count(), thread->m_vrr, thread->m_tearing, int64_t(thread->m_commits.size()), thread->m_committed != nullptr});
#else
        const Facet::Pace &pace = thread->m_pace;
        note("state", {number(now), pace.target, pace.lastFlip, pace.margin, pace.fixedMargin, pace.extraMargin, pace.vrr, pace.tearing, int64_t(thread->m_commits.size()), thread->m_committed != nullptr});
#endif
        for (const auto &commit : thread->m_commits) {
            note("waits", contents(*commit));
        }
    }
    void flip(TimePoint at)
    {
        note("page flip", {number(at), thread->pageFlipped(at.time_since_epoch()).count()});
    }
    // What the main thread does next, if that's before the end. Its own queue comes first.
    bool step(TimePoint end)
    {
        const bool before = std::exchange(mainThread, true);
        bool done = true;
        const auto next = std::ranges::min_element(flips);
        const bool flipIsNext = next != flips.end() && (events.empty() || next->first <= events.back().at);
        if (!queue.empty()) {
            const auto work = std::move(queue.front());
            queue.pop_front();
            work();
        } else if (flipIsNext && next->first <= end) {
            now = std::max(now, next->first);
            const TimePoint at = next->second;
            flips.erase(next);
            flip(at);
            state();
        } else if (!flipIsNext && !events.empty() && events.back().at <= end) {
            const Event event = events.back();
            events.pop_back();
            now = std::max(now, event.at);
            if (event.refresh) {
                note("margin", {thread->setModeInfo(event.refresh, std::chrono::nanoseconds(event.vblank)).count()});
            } else {
                thread->addCommit(commit(event.commit));
            }
            note("pending", {thread->pageflipsPending()});
            state();
        } else {
            done = false;
        }
        mainThread = before;
        return done;
    }
    // What the destructor does before it waits for the thread, if it gets the lock
    void finish()
    {
        if (!ending && !thread->m_mutex.held) {
            ending = true;
            thread->m_thread->requestInterruption();
            thread->m_commitPending.notify_all();
            thread->m_ping = true;
            thread->m_pong.notify_all();
        }
    }
    // Nobody sends anything more, and everything that is still there has had its chance.
    bool over()
    {
        while (!queue.empty()) {
            step(now);
        }
        return events.empty() && flips.empty();
    }
};

Thread *Thread::currentThread() { return world->thread->m_thread.get(); }
bool Thread::isInterruptionRequested() const
{
    const bool answer = interrupted;
    if (world->end == End::WhenAsked) {
        world->finish(); // right after the thread has looked
    }
    return answer;
}
void Condition::wait(std::unique_lock<Mutex> &lock)
{
    if (world->ending) {
        throw Hangs(); // the main thread waits for this one, and nobody else is there to wake it up
    }
    lock.unlock();
    if (world->end == End::WhenAsked) {
        world->finish();
    } else if (!world->step(TimePoint::max())) {
        world->thread->m_thread->interrupted = true;
    }
    lock.lock();
}
std::cv_status Condition::wait_until(std::unique_lock<Mutex> &lock, TimePoint until)
{
    lock.unlock();
    if (world->end == End::Never && world->over() && (world->thread->m_committed || world->thread->m_commits.empty())) {
        world->thread->m_thread->interrupted = true;
    }
    woken = false;
    while (!woken && world->step(until)) {
    }
    if (!woken) {
        now = std::max(now, until);
        if (world->end == End::AfterTimeout) {
            world->finish(); // before the thread has the lock again
            woken = false;
        }
    }
    lock.lock();
    return woken ? std::cv_status::no_timeout : std::cv_status::timeout;
}
static void sleepUntil(TimePoint until, const std::function<bool()> &stopped)
{
    while (world->step(until)) {
    }
    if (world->end == End::Asleep) {
        world->finish();
        if (stopped()) {
            return;
        }
    }
    // Nobody wakes up exactly on time.
    now = std::max(now, until) + std::chrono::nanoseconds(driver.next() % 200'000);
}
template<typename T> static void later(T *object, void (T::*function)(), Qt::ConnectionType)
{
    world->queue.push_back([object, function] { (object->*function)(); });
}
void DrmGpu::dispatchEvents()
{
    // The main thread was busy, and the page flip has been waiting for a while.
    if (!world->flips.empty() && driver.next() % 2) {
        const TimePoint at = world->flips.front().second;
        world->flips.erase(world->flips.begin());
        world->flip(at);
    }
}
void DrmGpu::startOver()
{
    note("starts over", {number(now)});
    world->flip(now); // the modeset works
}
void DrmGpu::addDefunctCommit(std::unique_ptr<DrmCommit> &&) { note("defunct", {}); }
std::expected<void, OutputError> DrmAtomicCommit::commit()
{
    std::vector<int64_t> all = contents(*this);
    all.push_back(number(now));
    note("commit", all);
    now += std::chrono::nanoseconds(20'000 + driver.next() % (driver.next() % 20 ? 300'000 : 6'000'000));
    if (driver.refuses()) {
        return std::unexpected(OutputError{});
    }
    if (world->arriving && !world->arriving->contains(m_properties.begin()->second.at(1))) {
        return {};
    }
    // The next picture, or right now if the screen waits for that. Sometimes nobody ever says so.
    const int64_t since = number(now) - number(TimePoint(1000s));
    const bool soon = isTearing() || (m_vrr && *m_vrr);
    const TimePoint at = soon ? now + 100us : TimePoint(1000s) + std::chrono::nanoseconds((since / world->interval + 1) * world->interval);
    switch (driver.next() % 40) {
    case 0: break;
    case 1: world->flips.emplace_back(at + 6s, at); break;
    case 2: world->flips.emplace_back(at, at + 300us); break; // the time is that of the end of the picture
    default: world->flips.emplace_back(at + std::chrono::nanoseconds(driver.next() % 500'000), at);
    }
    return {};
}
