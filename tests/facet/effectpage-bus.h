// The window manager for effectpage.cpp: which effects can it show?
#pragma once
#include <QtDBus>

struct OrgKdeKwinEffectsInterface
{
    enum Bus { Nobody, Answers, Fails, Short }; // how it is right now
    static inline int bus = Nobody;
    static inline QStringList asked;
    OrgKdeKwinEffectsInterface(const QString &, const QString &, const QDBusConnection &) { }
    bool isValid() const { return bus != Nobody; }
    QDBusPendingCall areEffectsSupported(const QStringList &names)
    {
        asked = names;
        const QDBusMessage call = QDBusMessage::createMethodCall("org.kde.KWin", "/Effects", "org.kde.kwin.Effects", "areEffectsSupported");
        if (bus == Fails) {
            return QDBusPendingCall::fromCompletedCall(call.createErrorReply(QDBusError::NoReply, "no"));
        }
        QList<bool> answer;
        for (const QString &name : names) {
            answer << (qHash(name, 7) % 3 != 0);
        }
        if (bus == Short && !answer.isEmpty()) {
            answer.removeLast();
        }
        return QDBusPendingCall::fromCompletedCall(call.createReply(QVariant::fromValue(answer)));
    }
};
