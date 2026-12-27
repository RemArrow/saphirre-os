// What devices.cpp and its two sides share.
#pragma once
#include <QtCore>
#include <QtGui>
#include <libinput.h>

struct Setting
{
    QStringList path;
    QString key, value;
};
using Settings = std::vector<Setting>;

inline libinput_event *theQueue = nullptr;
inline int refusals = 0; // how often libinput can't open the devices again

struct Side
{
    virtual ~Side() = default;
    virtual void begin(const Settings &settings) = 0;
    virtual void event(libinput_event *event) = 0;
    virtual void process() = 0;
    virtual void screens() = 0;
    virtual void globalChange(int type, int arg, const Settings &settings) = 0;
    virtual void suspend(bool twice) = 0;
    // Whether the devices work after the session was away for a moment, at most this long after it is back
    virtual bool comeBack(int milliseconds) = 0;
    virtual void set(int device, int property, const QVariant &value) = 0;
    virtual void setUuid(int device, const QString &uuid) = 0;
    virtual void setLeds(int device, uint leds) = 0;
    virtual const QMetaObject *meta() const = 0;
    virtual std::vector<QVariant> look(int device) = 0;
    virtual QString file() const = 0;
    virtual void end() = 0;
};
std::unique_ptr<Side> makeBefore();
std::unique_ptr<Side> makeAfter();
