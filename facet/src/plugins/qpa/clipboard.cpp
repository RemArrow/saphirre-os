/*
    SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "plugins/qpa/clipboard.h"
#include "utils/filedescriptor.h"
#include "utils/pipe.h"
#include "facet/clipboard.h"
#include "wayland/display.h"
#include "wayland/seat.h"
#include "wayland_server.h"

#include <QElapsedTimer>
#include <QThreadPool>

#include <climits>
#include <fcntl.h>
#include <poll.h>

namespace KWin::QPA
{

ClipboardDataSource::ClipboardDataSource(QMimeData *mimeData, QObject *parent)
    : AbstractDataSource(parent)
    , m_mimeData(mimeData)
{
}

QMimeData *ClipboardDataSource::mimeData() const
{
    return m_mimeData;
}

static void writeData(FileDescriptor fd, const QByteArray &buffer)
{
    pollfd pfd{.fd = fd.get(), .events = POLLOUT, .revents = 0};
    for (qsizetype written = 0; written < buffer.size();) {
        const int ready = poll(&pfd, 1, 5000);
        if (ready < 0 && errno == EINTR) {
            continue;
        }
        if (ready <= 0 || !(pfd.revents & POLLOUT)) {
            return;
        }
        // There is room for this much. With more, a program that doesn't read would hold the thread for good.
        const ssize_t n = write(fd.get(), buffer.constData() + written, std::min<qsizetype>(buffer.size() - written, PIPE_BUF));
        if (n <= 0) {
            return;
        }
        written += n;
    }
}

void ClipboardDataSource::requestData(const QString &mimeType, FileDescriptor fd)
{
    const QByteArray data = m_mimeData->data(mimeType);
    QThreadPool::globalInstance()->start([data, pipe = std::move(fd)]() mutable {
        writeData(std::move(pipe), data);
    });
}

void ClipboardDataSource::cancel()
{
}

QStringList ClipboardDataSource::mimeTypes() const
{
    return m_mimeData->formats();
}

ClipboardMimeData::ClipboardMimeData(AbstractDataSource *dataSource)
    : m_dataSource(dataSource)
{
}

static QVariant readData(FileDescriptor fd)
{
    pollfd pfd{.fd = fd.get(), .events = POLLIN, .revents = 0};
    QByteArray buffer;
    QElapsedTimer timer;
    timer.start();
    // Everything stands still meanwhile, so that no program may take as long as it likes.
    while (const int patience = Facet::facet_paste_patience(buffer.size(), timer.elapsed())) {
        const int ready = poll(&pfd, 1, patience);
        if (ready < 0 && errno == EINTR) {
            continue;
        }
        char chunk[4096];
        const ssize_t n = ready > 0 ? read(fd.get(), chunk, sizeof chunk) : -1;
        if (n <= 0) {
            return n == 0 ? QVariant(buffer) : QVariant();
        }
        buffer.append(chunk, n);
    }
    return QVariant();
}

QVariant ClipboardMimeData::retrieveData(const QString &mimeType, QMetaType preferredType) const
{
    std::optional<Pipe> pipe = Pipe::create(O_CLOEXEC);
    if (!pipe) {
        return QVariant();
    }

    m_dataSource->requestData(mimeType, std::move(pipe->writeEndpoint));

    waylandServer()->display()->flush();
    return readData(std::move(pipe->readEndpoint));
}

Clipboard::Clipboard()
{
}

void Clipboard::initialize()
{
    connect(waylandServer()->seat(), &SeatInterface::selectionChanged, this, [this](AbstractDataSource *selection) {
        if (selection && m_ownSelection.get() != selection) {
            m_externalMimeData = std::make_unique<ClipboardMimeData>(selection);
        } else {
            m_externalMimeData.reset();
        }
        emitChanged(QClipboard::Clipboard);
    });
}

QMimeData *Clipboard::mimeData(QClipboard::Mode mode)
{
    if (ownsMode(mode)) {
        return m_ownSelection->mimeData();
    }
    return supportsMode(mode) && m_externalMimeData ? m_externalMimeData.get() : &m_emptyData;
}

void Clipboard::setMimeData(QMimeData *data, QClipboard::Mode mode)
{
    static const QString plain = QStringLiteral("text/plain");
    static const QString utf8 = QStringLiteral("text/plain;charset=utf-8");

    if (data && data->hasFormat(plain) && !data->hasFormat(utf8)) {
        data->setData(utf8, data->data(plain));
    }

    if (!supportsMode(mode)) {
        return;
    }
    if (data) {
        auto oldSelection = std::move(m_ownSelection);
        m_ownSelection = std::make_unique<ClipboardDataSource>(data);
        waylandServer()->seat()->setSelection(m_ownSelection.get(), waylandServer()->display()->nextSerial());
    } else {
        if (waylandServer()->seat()->selection() == m_ownSelection.get()) {
            waylandServer()->seat()->setSelection(nullptr, waylandServer()->display()->nextSerial());
        }
        m_ownSelection.reset();
    }
}

bool Clipboard::supportsMode(QClipboard::Mode mode) const
{
    return mode == QClipboard::Clipboard;
}

bool Clipboard::ownsMode(QClipboard::Mode mode) const
{
    return supportsMode(mode) && m_ownSelection && waylandServer()->seat()->selection() == m_ownSelection.get();
}

}
