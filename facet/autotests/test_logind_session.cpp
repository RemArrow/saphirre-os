/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusVariant>
#include <QDBusVirtualObject>
#include <QProcess>
#include <QSignalSpy>
#include <QTest>
#include <QThread>

#include "core/session.h"

using namespace KWin;

static const QString s_manager = QStringLiteral("/org/freedesktop/login1");
static const QString s_session = s_manager + QStringLiteral("/session/_31");

// Knows one session, in which somebody sits. KWin waits for the answers, so it has to live in another thread.
class PretendLogind : public QDBusVirtualObject
{
public:
    QString introspect(const QString &) const override
    {
        return QString();
    }

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
    {
        const QString what = message.member() == QLatin1StringView("Get") ? message.arguments().value(1).toString() : message.member();
        QVariant answer;
        if (what == QLatin1StringView("GetSession")) {
            return connection.send(message.createReply(QVariant::fromValue(QDBusObjectPath(s_session))));
        } else if (what == QLatin1StringView("Active")) {
            answer = true;
        } else if (what == QLatin1StringView("VTNr")) {
            answer = 1u;
        } else if (what == QLatin1StringView("Seat")) {
            QDBusArgument seat;
            seat.beginStructure();
            seat << QStringLiteral("seat0") << QDBusObjectPath(s_manager + QStringLiteral("/seat/seat0"));
            seat.endStructure();
            answer = QVariant::fromValue(seat);
        } else {
            return connection.send(message.createReply());
        }
        return connection.send(message.createReply(QVariant::fromValue(QDBusVariant(answer))));
    }
};

class LogindSessionTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void testRemoved();
    void cleanupTestCase();

private:
    QProcess m_bus;
    QThread m_thread;
    PretendLogind m_logind;
};

void LogindSessionTest::initTestCase()
{
    // a system bus of our own. Nothing here may talk to the real one
    m_bus.start(QStringLiteral("dbus-daemon"), {QStringLiteral("--session"), QStringLiteral("--nofork"), QStringLiteral("--print-address")});
    QVERIFY(m_bus.waitForReadyRead(5000));
    const QByteArray address = m_bus.readLine().trimmed();
    QVERIFY(!address.isEmpty());
    qputenv("DBUS_SYSTEM_BUS_ADDRESS", address);

    auto connection = QDBusConnection::connectToBus(QString::fromLatin1(address), QStringLiteral("logind"));
    QVERIFY(connection.registerVirtualObject(s_manager, &m_logind, QDBusConnection::SubPath));
    QVERIFY(connection.registerService(QStringLiteral("org.freedesktop.login1")));
    m_logind.moveToThread(&m_thread);
    m_thread.start();
}

void LogindSessionTest::testRemoved()
{
    // when logind ends the session, nobody says that it isn't active anymore, but no device can be opened anymore either
    const auto session = Session::create(Session::Type::Logind);
    QVERIFY(session);
    QVERIFY(session->isActive());
    QCOMPARE(session->seat(), QStringLiteral("seat0"));
    QCOMPARE(session->terminal(), 1);

    QSignalSpy spy(session.get(), &Session::activeChanged);
    const auto remove = [](const QString &id, const QString &path) {
        auto message = QDBusMessage::createSignal(s_manager, QStringLiteral("org.freedesktop.login1.Manager"), QStringLiteral("SessionRemoved"));
        message << id << QVariant::fromValue(QDBusObjectPath(path));
        return QDBusConnection(QStringLiteral("logind")).send(message);
    };
    QVERIFY(remove(QStringLiteral("2"), s_manager + QStringLiteral("/session/_32")));
    QVERIFY(!spy.wait(200));
    QVERIFY(session->isActive());
    QVERIFY(remove(QStringLiteral("1"), s_session));
    QVERIFY(spy.wait());
    QCOMPARE(spy.count(), 1);
    QVERIFY(!session->isActive());
}

void LogindSessionTest::cleanupTestCase()
{
    m_thread.quit();
    m_thread.wait();
    QDBusConnection::disconnectFromBus(QStringLiteral("logind"));
    m_bus.terminate();
    m_bus.waitForFinished(5000);
}

QTEST_GUILESS_MAIN(LogindSessionTest)

#include "test_logind_session.moc"
