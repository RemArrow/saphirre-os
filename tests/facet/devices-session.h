// The session, for devices.cpp. Nobody is asked for a device here.
#pragma once
#include <QObject>

namespace KWin
{

class Session : public QObject
{
    Q_OBJECT
Q_SIGNALS:
    void activeChanged(bool active);
};

}
