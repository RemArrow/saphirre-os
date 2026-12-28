// Time, waiting for pipes, and chance, as bridge.cpp wants them. Every file of the comparison gets this first.
#pragma once
#ifdef __cplusplus
#include <QtCore>

class FakeNotifier : public QObject
{
    Q_OBJECT
public:
    enum Type { Read, Write };
    FakeNotifier(int fd, Type type) : fd(fd), type(type) { all.push_back(this); }
    ~FakeNotifier() override { std::erase(all, this); }
    void setEnabled(bool on) { enabled = on; }
    bool enabled = true;
    const int fd;
    const Type type;
    static inline std::vector<FakeNotifier *> all;
Q_SIGNALS:
    void activated(int fd);
};

class FakeTimer : public QObject
{
    Q_OBJECT
public:
    FakeTimer(QObject *parent = nullptr) : QObject(parent) { all.push_back(this); }
    ~FakeTimer() override { std::erase(all, this); }
    void start(std::chrono::milliseconds time) { this->time = time.count(); }
    void start(int time) { this->time = time; }
    void stop() { time = 0; }
    template<typename Function> static void singleShot(int time, QObject *context, Function function)
    {
        auto *timer = new FakeTimer(context);
        timer->time = time, timer->once = true;
        connect(timer, &FakeTimer::timeout, context, function);
    }
    int time = 0;
    bool once = false;
    static inline std::vector<FakeTimer *> all;
Q_SIGNALS:
    void timeout();
};

struct FakeRandom
{
    static FakeRandom *system()
    {
        static FakeRandom it;
        return &it;
    }
    int bounded(int most) { return (state = state * 1103515245 + 12345) / 65536 % most; }
    uint state = 1;
};

#define QSocketNotifier FakeNotifier
#define QTimer FakeTimer
#define QRandomGenerator FakeRandom
#endif
