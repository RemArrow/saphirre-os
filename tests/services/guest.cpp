// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// A module for KDE's kded6 like those that other packages have, only for a test. guest.json says when it runs.
#include <KDEDModule>
#include <KPluginFactory>
#include <QDBusConnection>
#include <QDBusContext>
#include <QRect>
#include <QVariantMap>
#include <cstdlib>

class More : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.example.More")
    Q_PROPERTY(QString word MEMBER m_word)
public:
    using QObject::QObject;
    QString m_word = QStringLiteral("inside");
};

class Guest : public KDEDModule, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.example.Guest")
public:
    explicit Guest(QObject *parent, const QList<QVariant> &) : KDEDModule(parent)
    {
        QDBusConnection::sessionBus().registerObject(QStringLiteral("/modules/" NAME "/more"), new More(this), QDBusConnection::ExportAllProperties);
    }

public Q_SLOTS:
    Q_SCRIPTABLE QVariantMap echo(const QVariantMap &all, const QStringList &more, qlonglong number)
    {
        auto back = all;
        back[QStringLiteral("more")] = more;
        back[QStringLiteral("number")] = number;
        return back;
    }
    Q_SCRIPTABLE int calls() { return ++m_calls; }
    Q_SCRIPTABLE void nothing() {}
    Q_SCRIPTABLE void fail() { sendErrorReply(QStringLiteral("org.example.No"), QStringLiteral("not today ü")); }
    Q_SCRIPTABLE void say(const QString &word)
    {
        Q_EMIT said(word, m_calls);
        Q_EMIT silent();
    }
    // Each of these is one thing with parts, which isn't the same as several things.
    Q_SCRIPTABLE QPoint middle(const QRect &place)
    {
        Q_EMIT moved(place.topLeft());
        return place.center();
    }
    Q_SCRIPTABLE void crash() { std::abort(); }

Q_SIGNALS:
    Q_SCRIPTABLE void said(const QString &word, int calls);
    Q_SCRIPTABLE void silent();
    Q_SCRIPTABLE void moved(const QPoint &to);

private:
    int m_calls = 0;
};

K_PLUGIN_CLASS_WITH_JSON(Guest, "guest.json")
#include "guest.moc"
