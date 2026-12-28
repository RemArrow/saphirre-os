// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// KDE's service for shortcuts without a compositor, for tests. In the session, KWin has it. At /test, somebody can press
// keys, and ask what Qt calls them.
#include <KLocalizedString>
#include <QDBusConnection>
#include <QGuiApplication>
#include <QKeySequence>
#include <kglobalacceld.h>

class Test : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.example.Keys")

public:
    explicit Test(KGlobalAccelD *service) : m_service(service) {}

public Q_SLOTS:
    // 0 is down, 1 is still down, and 2 is up.
    Q_SCRIPTABLE bool press(int key, int how) { return m_service->keyEvent(key, ShortcutKeyState(how)); }

    Q_SCRIPTABLE QStringList names(const QList<int> &keys) const
    {
        QStringList all;
        for (int i = 0; i + 3 < keys.size(); i += 4)
            all += QKeySequence(keys[i], keys[i + 1], keys[i + 2], keys[i + 3]).toString(QKeySequence::NativeText);
        return all;
    }

private:
    KGlobalAccelD *m_service;
};

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    // This also brings Qt's own translations.
    KLocalizedString::setApplicationDomain("kglobalacceld");
    KGlobalAccelD service;
    if (!service.init())
        return 1;
    Test test(&service);
    auto bus = QDBusConnection::sessionBus();
    return bus.registerObject(QStringLiteral("/test"), &test, QDBusConnection::ExportScriptableSlots) ? app.exec() : 1;
}

#include "shortcuts.moc"
