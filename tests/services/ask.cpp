// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Loaded into KDE's daemon in a test: writes down what a dialog asks, and answers it with what the file says.
#include <KMessageDialog>
#include <KPasswordDialog>
#include <QApplication>
#include <QCheckBox>
#include <QDialog>
#include <QDialogButtonBox>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QRadioButton>
#include <QTimer>
#include <algorithm>

static QPoint place(const QWidget *w, const QDialog *dialog) { return w->mapTo(dialog, QPoint(0, w->height() / 2)); }

// Those that somebody can type in, from top to bottom
static QList<QLineEdit *> fields(const QDialog *dialog)
{
    auto all = dialog->findChildren<QLineEdit *>();
    const bool isPassword = qobject_cast<const KPasswordDialog *>(dialog);
    all.removeIf([isPassword](QLineEdit *e) { return !e->isVisible() || (!isPassword && (e->isReadOnly() || !e->isEnabled())); });
    std::ranges::sort(all, {}, [dialog](QLineEdit *e) { return place(e, dialog).y(); });
    return all;
}

// The text to the left of a field
static QString label(const QLineEdit *field, const QDialog *dialog)
{
    const QPoint here = place(field, dialog);
    const QLabel *best = nullptr;
    for (const QLabel *l : dialog->findChildren<QLabel *>()) {
        const QPoint there = place(l, dialog);
        if (l->isVisible() && !l->text().isEmpty() && there.x() < here.x() && std::abs(there.y() - here.y()) < field->height() / 2 && (!best || there.x() > place(best, dialog).x()))
            best = l;
    }
    return best ? best->text().remove(u'&').trimmed() : QString();
}

static QString text(const QDialog *dialog)
{
    if (auto password = qobject_cast<const KPasswordDialog *>(dialog))
        return password->prompt();
    for (const char *name : {"descLabel", "labelText", "prompt"}) {
        if (auto l = dialog->findChild<QLabel *>(QLatin1String(name)))
            return l->text();
    }
    const auto all = dialog->findChildren<QLabel *>();
    const auto longest = std::ranges::max_element(all, {}, [](QLabel *l) { return l->text().size(); });
    return longest == all.end() ? QString() : (*longest)->text();
}

static void ask(const QDialog *dialog, const QString &home)
{
    QJsonArray all;
    for (const QLineEdit *f : fields(dialog))
        all.append(QJsonObject{{"label", label(f, dialog)}, {"text", f->text()}, {"open", f->echoMode() == QLineEdit::Normal}, {"fixed", f->isReadOnly()}});
    auto keep = dialog->findChild<QCheckBox *>(QStringLiteral("keepCheckBox"));
    if (keep && !keep->isVisible())
        keep = nullptr;
    const auto without = dialog->findChild<QRadioButton *>(QStringLiteral("anonymousRadioButton"));
    const QJsonObject asked{{"title", dialog->windowTitle()}, {"text", text(dialog)}, {"fields", all},
                            {"keep", keep ? keep->text().remove(u'&') : QString()}, {"kept", keep && keep->isChecked()}, {"is_without", without && without->isVisible() && without->isChecked()},
                            // Only our wallet asks like this.
                            {"other", ""}, {"careful", false}};
    QFile file(home + "/asked");
    if (file.open(QIODevice::Append))
        file.write(QJsonDocument(asked).toJson(QJsonDocument::Compact) + '\n');
}

static void reply(QDialog *dialog, const QJsonObject &says)
{
    auto all = fields(dialog);
    all.removeIf([](QLineEdit *e) { return e->isReadOnly(); });
    const auto texts = says["texts"].toArray();
    // As if somebody types it, so that a field can refuse some of it.
    for (qsizetype i = 0; i < all.size() && i < texts.size(); i++) {
        all[i]->clear();
        all[i]->insert(texts[i].toString());
    }
    const auto password = qobject_cast<KPasswordDialog *>(dialog);
    if (password && !says.isEmpty()) {
        const auto keep = dialog->findChild<QCheckBox *>(QStringLiteral("keepCheckBox"));
        if (keep && keep->isVisible())
            password->setKeepPassword(says["kept"].toBool());
        const auto without = dialog->findChild<QRadioButton *>(QStringLiteral("anonymousRadioButton"));
        if (without && without->isVisible())
            dialog->findChild<QRadioButton *>(says["without"].toBool() ? QStringLiteral("anonymousRadioButton") : QStringLiteral("usePasswordButton"))->setChecked(true);
    }
    const auto buttons = dialog->findChild<QDialogButtonBox *>();
    const auto yes = buttons ? buttons->button(QDialogButtonBox::Yes) : nullptr;
    const auto button = yes || !buttons ? yes : buttons->button(QDialogButtonBox::Ok);
    const bool can = !says.isEmpty() && button && button->isEnabled();
    if (can)
        button->click();
    // It may not like the texts. A password dialog takes them, but closes a bit later.
    if (dialog->isVisible() && !(can && password))
        dialog->reject();
}

static void look()
{
    const QString home = qEnvironmentVariable("HOME");
    for (QWidget *w : QApplication::topLevelWidgets()) {
        auto dialog = qobject_cast<QDialog *>(w);
        if (!dialog || !dialog->isVisible())
            continue;
        // Some come back with another text after a wrong password.
        const auto password = qobject_cast<const KPasswordDialog *>(dialog);
        const QString seen = u'x' + (password ? password->prompt() : QString());
        if (dialog->property("seen").toString() != seen) {
            dialog->setProperty("seen", seen);
            ask(dialog, home);
            // KDE's asks whether it should ask again, or it's something that people can only read. Uploads are a question.
            const auto buttons = dialog->findChild<QDialogButtonBox *>();
            if (auto message = qobject_cast<KMessageDialog *>(dialog))
                message->done(KMessageDialog::PrimaryAction);
            else if (fields(dialog).isEmpty() && !(buttons && buttons->button(QDialogButtonBox::Yes)))
                dialog->accept();
            continue;
        }
        QFile say(home + "/say");
        if (!say.open(QIODevice::ReadOnly))
            continue;
        const auto says = QJsonDocument::fromJson(say.readAll()).object();
        say.remove();
        reply(dialog, says);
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
