// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Loaded only into the two test daemons. No DNS or sockets, even if the address changes.
#include <QFile>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QTimer>

class Reply : public QNetworkReply
{
    QByteArray bytes;
public:
    Reply(QObject *parent, const QNetworkRequest &request, QByteArray data) : QNetworkReply(parent), bytes(data)
    {
        setRequest(request);
        setUrl(request.url());
        open(ReadOnly);
        QTimer::singleShot(1, this, [this] {
            setFinished(true);
            Q_EMIT readyRead();
            Q_EMIT finished();
        });
    }
    void abort() override {}
    qint64 bytesAvailable() const override { return bytes.size() + QNetworkReply::bytesAvailable(); }
    qint64 readData(char *to, qint64 count) override
    {
        if (bytes.isEmpty())
            return -1;
        count = qMin(count, qint64(bytes.size()));
        memcpy(to, bytes.constData(), count);
        bytes.remove(0, count);
        return count;
    }
};

QNetworkReply *QNetworkAccessManager::get(const QNetworkRequest &request)
{
    const auto folder = qgetenv("HOME");
    QFile requests(folder + "/requests");
    if (!requests.open(QIODevice::Append))
        qFatal("no request log");
    requests.write(request.url().toEncoded() + ' ' + request.rawHeader("User-Agent") + '\n');
    QFile data(folder + "/reply");
    if (!data.open(QIODevice::ReadOnly))
        qFatal("no test reply");
    return new Reply(this, request, data.readAll());
}
