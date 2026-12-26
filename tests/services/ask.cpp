// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Loaded into KDE's daemon in a test: writes down what a password dialog asks, and answers it with what the file says.
#include <KPasswordDialog>
#include <QApplication>
#include <QCheckBox>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTimer>

static void look()
{
    const QString home = qEnvironmentVariable("HOME");
    for (QWidget *w : QApplication::topLevelWidgets()) {
        auto dialog = qobject_cast<KPasswordDialog *>(w);
        if (!dialog || !dialog->isVisible())
            continue;
        if (!dialog->property("seen").toBool()) {
            dialog->setProperty("seen", true);
            const auto keep = dialog->findChild<QCheckBox *>(QStringLiteral("keepCheckBox"));
            const QJsonObject all{{"title", dialog->windowTitle()}, {"text", dialog->prompt()},
                                  {"password", dialog->password()}, {"keep", keep->text().remove(u'&')}, {"kept", keep->isChecked()}};
            QFile asked(home + "/asked");
            if (asked.open(QIODevice::Append))
                asked.write(QJsonDocument(all).toJson(QJsonDocument::Compact) + '\n');
            continue;
        }
        QFile say(home + "/say");
        if (!say.open(QIODevice::ReadOnly))
            continue;
        const auto reply = QJsonDocument::fromJson(say.readAll()).object();
        say.remove();
        if (reply.isEmpty()) {
            dialog->reject();
        } else {
            dialog->setPassword(reply["password"].toString());
            dialog->setKeepPassword(reply["kept"].toBool());
            QMetaObject::invokeMethod(dialog, "accept");
        }
        return;
    }
}

static void begin()
{
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, look);
    timer->start(10);
}
Q_COREAPP_STARTUP_FUNCTION(begin)
