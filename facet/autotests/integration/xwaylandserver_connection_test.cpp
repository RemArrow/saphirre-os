/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "kwin_wayland_test.h"

#include "main.h"
#include "utils/filedescriptor.h"
#include "wayland_server.h"
#include "xwayland/xwayland.h"
#include "xwayland/xwaylandlauncher.h"

#include <csignal>
#include <sys/pidfd.h>
#include <sys/socket.h>
#include <thread>

namespace KWin
{

class XwaylandServerConnectionTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void testCrash();
};

void XwaylandServerConnectionTest::initTestCase()
{
    QVERIFY(waylandServer()->init(qAppName()));

    KSharedConfig::Ptr config = KSharedConfig::openConfig(QString(), KConfig::SimpleConfig);
    KConfigGroup xwaylandGroup = config->group(QStringLiteral("Xwayland"));
    xwaylandGroup.writeEntry(QStringLiteral("XwaylandCrashPolicy"), QStringLiteral("Restart"));
    xwaylandGroup.sync();
    kwinApp()->setConfig(config);

    kwinApp()->start();
    Test::setOutputConfig({Rect(0, 0, 1280, 1024)});
}

void XwaylandServerConnectionTest::testCrash()
{
    // When Xwayland crashes, its connection may break before we hear that the process is gone. It is a crash all the same.

    Xwl::Xwayland *xwayland = static_cast<Xwl::Xwayland *>(kwinApp()->xwayland());

    QSignalSpy startedSpy(xwayland, &Xwl::Xwayland::started);
    QSignalSpy stoppedSpy(xwayland, &Xwl::Xwayland::errorOccurred);

    Test::createX11Connection(); // trigger an X11 start
    QTRY_COMPARE(startedSpy.count(), 1);

    const FileDescriptor process(pidfd_open(xwayland->xwaylandLauncher()->process()->processId(), 0));
    QVERIFY(process.isValid());
    QCOMPARE(shutdown(xcb_get_file_descriptor(kwinApp()->x11Connection()), SHUT_RDWR), 0);
    const std::jthread killer([&process] {
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        pidfd_send_signal(process.get(), SIGKILL, nullptr, 0);
    });
    QTRY_COMPARE(stoppedSpy.count(), 1);

    // It starts again for the next X11 client.
    Test::XcbConnectionPtr c = Test::createX11Connection();
    QVERIFY(!xcb_connection_has_error(c.get()));
    QTRY_COMPARE(startedSpy.count(), 2);
}

} // namespace KWin

WAYLANDTEST_MAIN(KWin::XwaylandServerConnectionTest)
#include "xwaylandserver_connection_test.moc"
