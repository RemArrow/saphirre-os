// What the comparisons of whole pages have in common: a home folder that nobody lives in, and what has to be the same twice.
#pragma once
#include <KLocalizedString>
#include <QtCore>
#include <QtGui>

#include "compare.h"
#include "pages-read.h"

// Each side gets the same new names for groups in a file.
inline int uuids = 0;
QUuid QUuid::createUuid() { return QUuid(QStringLiteral("00000000-0000-4000-8000-%1").arg(++uuids, 12, 16, QLatin1Char('0'))); }

// Icons that only have a name
struct NamedIcon : QIconEngine
{
    explicit NamedIcon(const QString &name) : name(name) { }
    void paint(QPainter *, const QRect &, QIcon::Mode, QIcon::State) override { }
    QIconEngine *clone() const override { return new NamedIcon(name); }
    QString iconName() override { return name; }
    QString name;
};
QIcon QIcon::fromTheme(const QString &name) { return QIcon(new NamedIcon(name)); }

struct Home
{
    QTemporaryDir folder;
    Home()
    {
        const auto made = [&](const char *variable, const char *name) {
            QDir(folder.path()).mkpath(QString::fromLatin1(name));
            qputenv(variable, folder.filePath(QString::fromLatin1(name)).toUtf8());
        };
        qputenv("HOME", folder.path().toUtf8());
        made("XDG_CONFIG_HOME", "config"), made("XDG_DATA_HOME", "data"), made("XDG_CACHE_HOME", "cache"), made("XDG_RUNTIME_DIR", "run");
        // The translations are there if somebody has run "facet.sh stage".
        qputenv("XDG_DATA_DIRS", "/work/facet-root/usr/share:/usr/share");
        qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere");
        QFile::setPermissions(folder.filePath("run"), QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        // There are many files here that can't be read, and nobody is on the bus.
        qInstallMessageHandler([](QtMsgType type, const QMessageLogContext &, const QString &text) {
            if (type == QtFatalMsg || qEnvironmentVariableIsSet("LOUD")) {
                fprintf(stderr, "%s\n", qPrintable(text));
            }
        });
    }
    QString config(const QString &name) const { return folder.filePath("config/" + name); }
};

inline void write(const QString &path, const QByteArray &text)
{
    QFile file(path);
    if (!file.open(QIODevice::WriteOnly | QIODevice::Truncate) || file.write(text) != text.size()) {
        qFatal("can't write %s", qPrintable(path));
    }
}

// Two lists of what happened on a page.
inline bool same(const QStringList &original, const QStringList &ours)
{
    if (original == ours) {
        return true;
    }
    if (++differences <= 6) {
        int line = 0;
        while (line < std::min(original.size(), ours.size()) && original[line] == ours[line]) {
            ++line;
        }
        int step = line;
        while (step > 0 && !original.value(step).startsWith(QLatin1Char('#'))) {
            --step;
        }
        printf("they differ after %s, line %d\n  original: %s\n  ours:     %s\n", qPrintable(original.value(step)), line, qPrintable(original.value(line).left(400)), qPrintable(ours.value(line).left(400)));
    }
    return false;
}
