/*
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "xwaylandsocket.h"
#include "facet/bridge.h"
#include "xwayland_logging.h"

#include <QCoreApplication>
#include <QFile>
#include <QScopeGuard>

#include <errno.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

namespace KWin
{

static QString lockFileNameForDisplay(int display)
{
    return QStringLiteral("/tmp/.X%1-lock").arg(display);
}

static QString socketFileNameForDisplay(int display)
{
    return QStringLiteral("/tmp/.X11-unix/X%1").arg(display);
}

static bool tryLockFile(const QString &lockFileName)
{
    for (int attempt = 0; attempt < 3; ++attempt) {
        QFile lockFile(lockFileName);
        if (lockFile.open(QFile::WriteOnly | QFile::NewOnly)) {
            char buffer[11];
            Facet::facet_xwayland_lock_text(QCoreApplication::applicationPid(), buffer);
            // The number is only in the file after the flush, and an empty lock file is one that nobody ever takes away.
            if (lockFile.write(buffer, sizeof(buffer)) != sizeof(buffer) || !lockFile.flush()) {
                qCWarning(KWIN_XWL) << "Failed to write pid to lock file:" << lockFile.errorString();
                lockFile.close(); // which fails too, and remove() gives up if it is what closes the file
                lockFile.remove();
                return false;
            }
            return true;
        } else if (lockFile.open(QFile::ReadOnly)) {
            const int lockPid = lockFile.readLine().trimmed().toInt();
            if (!lockPid) {
                return false;
            }
            if (kill(lockPid, 0) < 0 && errno == ESRCH) {
                lockFile.remove(); // Try to grab the lock file in the next loop iteration.
            } else {
                return false;
            }
        }
    }
    return false;
}

static int listen_helper(const QString &filePath, bool abstract, XwaylandSocket::OperationMode mode)
{
    // The name of an abstract socket begins with a zero, and that of a file ends with one.
    const QByteArray name = QFile::encodeName(filePath);
    sockaddr_un address{.sun_family = AF_UNIX, .sun_path = {}};
    const qsizetype size = offsetof(sockaddr_un, sun_path) + name.size() + 1;
    if (size > qsizetype(sizeof(address))) {
        return -1;
    }
    memcpy(address.sun_path + abstract, name.constData(), name.size());

    const int fileDescriptor = socket(AF_UNIX, SOCK_STREAM | (mode == XwaylandSocket::OperationMode::CloseFdsOnExec ? SOCK_CLOEXEC : 0), 0);
    if (fileDescriptor == -1) {
        return -1;
    }
    if (bind(fileDescriptor, reinterpret_cast<const sockaddr *>(&address), size) == -1 || listen(fileDescriptor, 1) == -1) {
        close(fileDescriptor);
        return -1;
    }
    return fileDescriptor;
}

static bool checkSocketsDirectory()
{
    struct stat info;
    const char *path = "/tmp/.X11-unix";

    if (lstat(path, &info) != 0) {
        if (errno == ENOENT) {
            qCWarning(KWIN_XWL) << path << "does not exist. Please check your installation";
            return false;
        }

        qCWarning(KWIN_XWL, "Failed to stat %s: %s", path, strerror(errno));
        return false;
    }

    switch (Facet::facet_xwayland_directory(info.st_mode, info.st_uid, getuid())) {
    case Facet::SocketDirectory::Fine:
        return true;
    case Facet::SocketDirectory::NoDirectory:
        qCWarning(KWIN_XWL) << path << "is not a directory. Broken system?";
        break;
    case Facet::SocketDirectory::Foreign:
        qCWarning(KWIN_XWL) << path << "is not owned by root or us";
        break;
    case Facet::SocketDirectory::NotSticky:
        qCWarning(KWIN_XWL) << path << "has no sticky bit on. Your system might be compromised!";
        break;
    }
    return false;
}

XwaylandSocket::XwaylandSocket(OperationMode mode)
{
    if (!checkSocketsDirectory()) {
        return;
    }

    for (int display = 0; display < 100; ++display) {
        const QString socketFilePath = socketFileNameForDisplay(display);
        const QString lockFilePath = lockFileNameForDisplay(display);

        if (!tryLockFile(lockFilePath)) {
            continue;
        }

        QList<int> fileDescriptors;
        auto socketCleanup = qScopeGuard([&fileDescriptors]() {
            for (const int &fileDescriptor : std::as_const(fileDescriptors)) {
                close(fileDescriptor);
            }
        });

        QFile::remove(socketFilePath);
        const int unixFileDescriptor = listen_helper(socketFilePath, false, mode);
        if (unixFileDescriptor == -1) {
            QFile::remove(lockFilePath);
            continue;
        }
        fileDescriptors << unixFileDescriptor;

#if defined(Q_OS_LINUX)
        const int abstractFileDescriptor = listen_helper(socketFilePath, true, mode);
        if (abstractFileDescriptor == -1) {
            QFile::remove(lockFilePath);
            QFile::remove(socketFilePath);
            continue;
        }
        fileDescriptors << abstractFileDescriptor;
#endif

        m_fileDescriptors = fileDescriptors;
        socketCleanup.dismiss();

        m_socketFilePath = socketFilePath;
        m_lockFilePath = lockFilePath;
        m_display = display;
        return;
    }

    qCWarning(KWIN_XWL) << "Failed to find free X11 connection socket";
}

XwaylandSocket::~XwaylandSocket()
{
    for (const int &fileDescriptor : std::as_const(m_fileDescriptors)) {
        close(fileDescriptor);
    }
    if (!m_socketFilePath.isEmpty()) {
        QFile::remove(m_socketFilePath);
    }
    if (!m_lockFilePath.isEmpty()) {
        QFile::remove(m_lockFilePath);
    }
}

bool XwaylandSocket::isValid() const
{
    return m_display != -1;
}

QList<int> XwaylandSocket::fileDescriptors() const
{
    return m_fileDescriptors;
}

int XwaylandSocket::display() const
{
    return m_display;
}

QString XwaylandSocket::name() const
{
    return ":" + QString::number(m_display);
}

} // namespace KWin
