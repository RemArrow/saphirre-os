// A D-Bus where nobody else is, for desktopspage.cpp: it writes down every call, and the comparison plays the window
// manager. The names are Qt's, so that KWin's files find these classes instead.
#pragma once
#include <QtCore>

struct QDBusMessage
{
    QString method;
    QVariantList list;
    static QDBusMessage createMethodCall(const QString &, const QString &, const QString &interface, const QString &method) { return {interface.section('.', -1) + ' ' + method, {}}; }
    void setArguments(const QVariantList &arguments) { list = arguments; }
    QVariantList arguments() const { return list; }
};
struct QDBusVariant
{
    QVariant value;
    explicit QDBusVariant(const QVariant &value = {}) : value(value) { }
};
struct QDBusArgument
{
    QVariant value;
};
template<typename T>
T qdbus_cast(const QDBusArgument &argument) { return argument.value.value<T>(); }
template<typename T>
void qDBusRegisterMetaType() { }

struct QDBusPendingCall
{
    int number = 0;
};
class QDBusPendingCallWatcher : public QObject
{
    Q_OBJECT
public:
    QDBusPendingCallWatcher(const QDBusPendingCall &call, QObject *parent) : QObject(parent), number(call.number) { waiting.append(this); }
    ~QDBusPendingCallWatcher() override { waiting.removeAll(this); }
    bool isError() const { return failed; }
    int number;
    bool failed = false;
    static inline QList<QPointer<QDBusPendingCallWatcher>> waiting;
Q_SIGNALS:
    void finished(QDBusPendingCallWatcher *self);
};
template<typename T>
struct QDBusPendingReply
{
    bool failed;
    QDBusPendingReply(const QDBusPendingCallWatcher &call) : failed(call.failed) { }
    bool isError() const { return failed; }
};
class QDBusServiceWatcher : public QObject
{
    Q_OBJECT
public:
    enum Mode { WatchForOwnerChange };
    template<typename C>
    QDBusServiceWatcher(const QString &, const C &, Mode) { }
Q_SIGNALS:
    void serviceRegistered(const QString &name);
    void serviceUnregistered(const QString &name);
};
struct QDBusConnection
{
    static inline QList<QDBusMessage> calls;
    static inline QStringList slots_;
    // Both sides have their own namespace.
    static QString slotName(const char *slot) { return QString::fromLatin1(QMetaObject::normalizedSignature(slot)).remove("Original::").remove("KWin::"); }
    static inline int refused = -1; // the signal that nobody can connect to
    static inline QSet<QString> heard; // the signals that the page is connected to
    static QDBusConnection sessionBus() { return {}; }
    QDBusPendingCall asyncCall(const QDBusMessage &message)
    {
        calls << message;
        return {int(calls.size())};
    }
    void callWithCallback(const QDBusMessage &message, QObject *, const char *back, const char *error) { slots_ << message.method << back << error; }
    bool connect(const QString &, const QString &, const QString &, const QString &signal, QObject *, const char *slot)
    {
        slots_ << signal + ' ' + slotName(slot);
        if (slots_.size() % 7 == refused) {
            return false;
        }
        heard << signal;
        return true;
    }
    void disconnect(const QString &, const QString &, const QString &, const QString &signal, QObject *, const char *slot) { slots_ << "not " + signal + ' ' + slotName(slot), heard.remove(signal); }
};

inline QString i18n(const char *text) { return QString::fromUtf8(text); }
inline QString i18ncp(const char *, const char *text, const char *, int number) { return QString::fromUtf8(text).arg(number); }
