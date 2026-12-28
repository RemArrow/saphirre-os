// SPDX-FileCopyrightText: 2016 Red Hat Inc
// SPDX-FileCopyrightText: 2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later
// The things that only KDE's C++ libraries can do so far.
#pragma once
#include <KEMailClientLauncherJob>
#include <KApplicationTrader>
#include <KGlobalAccel>
#include <KGlobalShortcutInfo>
#include <KIconLoader>
#include <KStandardShortcut>
#include <KSycoca>
#include <KWaylandExtras>
#include <KWindowSystem>
#include <QCoreApplication>
#include <QFutureWatcher>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeySequence>
#include <QMimeDatabase>
#include <QProcess>
#include <QStandardPaths>
#include <QTimer>
#include <QUrl>
#include <QVariant>
#include <QWindow>

/// The window belongs to that of the program that asks, and stays above it.
inline void belongTo(QObject *window, const QString &parent)
{
    const auto w = qobject_cast<QWindow *>(window);
    const auto handle = parent.section(u':', 1);
    if (w && parent.startsWith(QLatin1String("wayland:"))) {
        KWindowSystem::setMainWindow(w, handle);
    } else if (w && parent.startsWith(QLatin1String("x11:"))) {
        KWindowSystem::setMainWindow(w, handle.toULongLong(nullptr, 16));
    }
}

inline QString iconFile(const QString &name, int size) { return KIconLoader::global()->iconPath(name, -size, false); }

/// All programs, as JSON: those that open this kind of file, or that are among these choices, are marked.
inline QString findPrograms(const QString &kind, const QString &wanted)
{
    const auto isValid = [](const KService::Ptr &p) { return p->isValid(); };
    const QMimeDatabase kinds;
    QJsonArray programs;
    QHash<QString, QString> others;
    QSet<QString> known, fitting;
    for (const auto &w : QJsonDocument::fromJson(wanted.toUtf8()).array())
        fitting += w.toString();
    if (fitting.isEmpty() && !kind.isEmpty()) {
        for (const auto &p : KApplicationTrader::queryByMimeType(kind, isValid))
            fitting += p->desktopEntryName();
    }
    const auto all = KApplicationTrader::query(isValid);
    // Some are only there for a kind of file, and stand for another one that people see.
    for (const auto &p : all) {
        if (p->noDisplay() && !p->aliasFor().isEmpty())
            others.insert(p->desktopEntryName(), p->aliasFor());
    }
    for (const auto &[from, to] : others.asKeyValueRange()) {
        if (fitting.remove(from))
            fitting += to;
    }
    for (const auto &p : all) {
        const auto id = p->desktopEntryName();
        if (others.contains(id) || known.contains(id))
            continue;
        known += id;
        const auto name = p->property<QString>(QStringLiteral("X-GNOME-FullName"));
        QStringList words{name.isEmpty() ? p->name() : name, p->genericName(), p->untranslatedGenericName()}, endings;
        const auto opens = p->mimeTypes();
        for (const auto &o : opens) {
            if (const auto k = kinds.mimeTypeForName(o); k.isValid()) {
                words += k.name();
                words += k.aliases();
                endings += k.suffixes();
            }
        }
        programs += QJsonObject{{"id", id}, {"name", words.first()}, {"icon", p->icon()}, {"fits", fitting.contains(id)}, {"words", QJsonArray::fromStringList(words)}, {"endings", QJsonArray::fromStringList(endings)}};
    }
    const auto usual = kind.isEmpty() ? KService::Ptr() : KApplicationTrader::preferredService(kind);
    const QJsonObject found{{"programs", programs}, {"usual", usual && usual->isValid() ? usual->desktopEntryName() : QString()}, {"about", kinds.mimeTypeForName(kind).comment()},
                            {"hasStore", !QStandardPaths::findExecutable(QStringLiteral("plasma-discover")).isEmpty()}};
    return QString::fromUtf8(QJsonDocument(found).toJson(QJsonDocument::Compact));
}

/// Says "offered" there when there are other programs.
inline void watchPrograms(QObject *talk)
{
    QObject::connect(KSycoca::self(), &KSycoca::databaseChanged, talk, [talk] { QMetaObject::invokeMethod(talk, "offered", Q_ARG(QString, QString())); });
}

inline void findMorePrograms(const QString &kind)
{
    QProcess::startDetached(QStringLiteral("plasma-discover"), kind.isEmpty() ? QStringList{} : QStringList{QStringLiteral("--mime"), kind});
}

/// This program opens files of this kind from now on, if there is one. Then "chosen" there gets what the program needs to put
/// its window in front of the others.
inline void chooseProgram(QObject *talk, QObject *window, const QString &id, const QString &kind)
{
    if (const auto program = KService::serviceByDesktopName(id); program && !kind.isEmpty()) {
        KApplicationTrader::setPreferredService(kind, program);
        // Others only see this after that.
        QProcess::startDetached(QStringLiteral("kbuildsycoca6"), {});
    }
    const auto say = [talk, id](const QString &token) { QMetaObject::invokeMethod(talk, "chosen", Q_ARG(QString, id), Q_ARG(QString, token)); };
    const auto w = qobject_cast<QWindow *>(window);
    if (!w || !KWindowSystem::isPlatformWayland()) {
        say({});
        return;
    }
    auto watcher = new QFutureWatcher<QString>(talk);
    QObject::connect(watcher, &QFutureWatcher<QString>::finished, talk, [watcher, say] { say(watcher->future().resultCount() > 0 ? watcher->result() : QString()); });
    // Better without it than never.
    QTimer::singleShot(2000, talk, [say] { say({}); });
    watcher->setFuture(KWaylandExtras::xdgActivationToken(w, id));
}

/// The person's program for mail shows this letter. Then our program ends, with 0 if that has worked.
inline void showLetter(const QString &letter)
{
    const auto all = QJsonDocument::fromJson(letter.toUtf8()).object();
    const auto list = [&all](QLatin1String key) { return all[key].toVariant().toStringList(); };
    auto job = new KEMailClientLauncherJob(qApp);
    job->setTo(list(QLatin1String("to")));
    job->setCc(list(QLatin1String("cc")));
    job->setBcc(list(QLatin1String("bcc")));
    job->setSubject(all[QLatin1String("subject")].toString());
    job->setBody(all[QLatin1String("body")].toString());
    job->setStartupId(all[QLatin1String("token")].toString().toUtf8());
    QList<QUrl> files;
    for (const QString &path : list(QLatin1String("files"))) {
        // As a path, unless something in its name means something else in an address.
        const QUrl url(path);
        files << (path.startsWith(u'/') && url.path() != path ? QUrl::fromLocalFile(path) : url);
    }
    job->setAttachments(files);
    // The job would end us by itself, and always with 0.
    QCoreApplication::setQuitLockEnabled(false);
    QObject::connect(job, &KJob::result, qApp, [](const KJob *job) {
        // It doesn't say itself that the program for mail can't be started. Only the job inside knows that.
        const auto inner = job->findChild<KJob *>();
        const auto failed = job->error() || !inner ? job : inner;
        if (failed->error()) {
            qWarning() << failed->errorString();
        }
        QCoreApplication::exit(failed->error() ? 1 : 0);
    });
    QTimer::singleShot(0, job, &KJob::start);
}

/// Up to four combinations of keys, one after the other, for QML. The numbers are Qt's, as JSON.
inline QVariant keysOf(const QString &numbers)
{
    const auto n = QJsonDocument::fromJson(numbers.toUtf8()).array();
    return QKeySequence(n[0].toInt(), n[1].toInt(), n[2].toInt(), n[3].toInt());
}

inline QString numbersOf(const QVariant &keys)
{
    const auto all = keys.value<QKeySequence>();
    QJsonArray n;
    for (int i = 0; i < 4; i++)
        n += all[i].toCombined();
    return QString::fromUtf8(QJsonDocument(n).toJson(QJsonDocument::Compact));
}

/// What these keys do already, as JSON: "action" of "program" if they work everywhere, or "usual", such as Copy. Other keys
/// that begin like these count, too.
inline QString takerOf(const QString &numbers)
{
    const auto keys = keysOf(numbers).value<QKeySequence>();
    QJsonObject found;
    if (keys.isEmpty()) {
        // Everybody can have none.
    } else if (!KGlobalAccel::isGlobalShortcutAvailable(keys)) {
        found = {{"action", QString()}, {"program", QString()}};
        for (const auto type : {KGlobalAccel::MatchType::Equal, KGlobalAccel::MatchType::Shadows, KGlobalAccel::MatchType::Shadowed}) {
            if (const auto by = KGlobalAccel::globalShortcutsByKey(keys, type); !by.isEmpty()) {
                found = {{"action", by[0].friendlyName()}, {"program", by[0].componentFriendlyName()}};
                break;
            }
        }
    } else if (const auto usual = KStandardShortcut::find(keys); usual != KStandardShortcut::AccelNone) {
        found = {{"usual", KStandardShortcut::label(usual)}};
    }
    return QString::fromUtf8(QJsonDocument(found).toJson(QJsonDocument::Compact));
}
