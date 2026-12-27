// SPDX-FileCopyrightText: 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2020 David Edmundson <davidedmundson@kde.org>
// SPDX-FileCopyrightText: 2023 Janet Blackquill <uhhadd@gmail.com>
// SPDX-FileCopyrightText: 2026 Harald Sitter <sitter@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QQuickView>
#include <QSocketNotifier>

// The names, flag types and signal arguments are part of Plasma's QML interface.
// These are the last values shown. They are never consulted to decide whether to unlock.
class PamAuthenticator : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool ready MEMBER ready NOTIFY readyChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool inPasswordDelay READ inPasswordDelay NOTIFY inPasswordDelayChanged)
    Q_PROPERTY(bool available READ available NOTIFY availableChanged)
    Q_PROPERTY(NoninteractiveAuthenticatorTypes authenticatorType READ type CONSTANT)
    Q_PROPERTY(QString prompt READ getPrompt NOTIFY prompt)
    Q_PROPERTY(QString promptForSecret READ getSecret NOTIFY promptForSecret)
    Q_PROPERTY(QString infoMessage READ getInfo NOTIFY infoMessage)
    Q_PROPERTY(QString errorMessage READ getError NOTIFY errorMessage)
    Q_PROPERTY(bool unlocked READ unlocked NOTIFY succeeded)
public:
    enum NoninteractiveAuthenticatorType { None, Fingerprint, Smartcard, Face, Universal2Factor };
    Q_DECLARE_FLAGS(NoninteractiveAuthenticatorTypes, NoninteractiveAuthenticatorType)
    Q_FLAG(NoninteractiveAuthenticatorTypes)
    NoninteractiveAuthenticatorTypes kind;
    QSocketNotifier *reader = nullptr;
    bool ready = false, working = false, delay = false, functional = true, success = false;
    QString question, secret, info, error;
    NoninteractiveAuthenticatorTypes type() const { return kind; }
    bool busy() const { return working; }
    bool inPasswordDelay() const { return delay; }
    bool available() const { return functional; }
    bool unlocked() const { return success; }
    QString getPrompt() const { return question; }
    QString getSecret() const { return secret; }
    QString getInfo() const { return info; }
    QString getError() const { return error; }
public Q_SLOTS:
    void tryUnlock();
    void respond(const QByteArray &response);
    void cancel();
    void Ping(const QString &) {}
    QString Prompt(const QString &msg) { Q_EMIT prompt(question = msg); return {}; }
    QString MaskedPrompt(const QString &msg) { Q_EMIT promptForSecret(secret = msg); return {}; }
    void StartFailedDelay(uint useconds) { Q_EMIT loginFailedDelayStarted(useconds); }
    void InfoMessage(const QString &msg) { Q_EMIT infoMessage(info = msg); }
    void ErrorMessage(const QString &msg) { Q_EMIT errorMessage(error = msg); }
Q_SIGNALS:
    void readyChanged();
    void busyChanged();
    void promptForSecret(const QString &msg);
    void prompt(const QString &msg);
    void infoMessage(const QString &msg);
    void errorMessage(const QString &msg);
    void succeeded();
    void failed();
    void availableChanged();
    void loginFailedDelayStarted(uint uSecDelay);
    void inPasswordDelayChanged();
};

class PamAuthenticators : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool inPasswordDelay READ inPasswordDelay NOTIFY inPasswordDelayChanged)
    Q_PROPERTY(QString prompt READ prompt NOTIFY promptChanged)
    Q_PROPERTY(QString promptForSecret READ promptForSecret NOTIFY promptForSecretChanged)
    Q_PROPERTY(QString infoMessage READ infoMessage NOTIFY infoMessageChanged)
    Q_PROPERTY(QString errorMessage READ errorMessage NOTIFY errorMessageChanged)
    Q_PROPERTY(bool unlocked READ unlocked NOTIFY succeeded)
    Q_PROPERTY(PamAuthenticator::NoninteractiveAuthenticatorTypes authenticatorTypes READ types NOTIFY authenticatorTypesChanged)
    Q_PROPERTY(AuthenticatorsState state READ state NOTIFY stateChanged)
    Q_PROPERTY(bool hadPrompt READ hadPrompt NOTIFY hadPromptChanged)
    Q_PROPERTY(Authenticator authenticator READ authenticator WRITE choose NOTIFY authenticatorChanged)
public:
    enum class Authenticator { Regular, Fingerprint, Smartcard, Face, Universal2Factor };
    Q_ENUM(Authenticator)
    enum AuthenticatorsState { Idle, Authenticating };
    Q_ENUM(AuthenticatorsState)
    PamAuthenticator methods[5];
    int selected = 0;
    bool prompted = false, running = false, finger = false;
    const PamAuthenticator &current() const { return methods[selected]; }
    bool busy() const { return current().busy(); }
    bool inPasswordDelay() const { return current().delay; }
    QString prompt() const { return current().question; }
    QString promptForSecret() const { return current().secret; }
    QString infoMessage() const { return current().info; }
    QString errorMessage() const { return current().error; }
    bool unlocked() const;
    PamAuthenticator::NoninteractiveAuthenticatorTypes types() const { return finger ? PamAuthenticator::Fingerprint : PamAuthenticator::None; }
    AuthenticatorsState state() const { return running ? Authenticating : Idle; }
    bool hadPrompt() const { return prompted; }
    Authenticator authenticator() const { return Authenticator(selected); }
    void choose(Authenticator method);
    Q_INVOKABLE void startAuthenticating();
    Q_INVOKABLE void stopAuthenticating();
    Q_INVOKABLE void respond(const QByteArray &response);
    Q_INVOKABLE void cancel();
Q_SIGNALS:
    void stateChanged();
    void busyChanged();
    void inPasswordDelayChanged();
    void promptChanged();
    void promptForSecretChanged();
    void infoMessageChanged();
    void errorMessageChanged();
    void succeeded();
    void authenticatorTypesChanged();
    void failed(PamAuthenticator::NoninteractiveAuthenticatorTypes what, PamAuthenticator *authenticator);
    void noninteractiveError(PamAuthenticator::NoninteractiveAuthenticatorTypes what, PamAuthenticator *authenticator);
    void noninteractiveInfo(PamAuthenticator::NoninteractiveAuthenticatorTypes what, PamAuthenticator *authenticator);
    void loginFailedDelayStarted(PamAuthenticator::NoninteractiveAuthenticatorTypes what, PamAuthenticator *authenticator, uint uSecDelay);
    void hadPromptChanged();
    void authenticatorChanged();
};

class Descriptor : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool enabled MEMBER enabled CONSTANT)
    Q_PROPERTY(PamAuthenticators::Authenticator type MEMBER type CONSTANT)
    Q_PROPERTY(QString iconName MEMBER icon CONSTANT)
    Q_PROPERTY(bool passwordField MEMBER field CONSTANT)
    Q_PROPERTY(bool expectingPrompt MEMBER field CONSTANT)
    Q_PROPERTY(QString tooltip MEMBER tooltip CONSTANT)
    Q_PROPERTY(bool showPrompt MEMBER show CONSTANT)
    Q_PROPERTY(bool functional MEMBER functional NOTIFY functionalChanged)
public:
    PamAuthenticators::Authenticator type = PamAuthenticators::Authenticator::Regular;
    QString icon, tooltip;
    bool enabled = true, field = false, show = true, functional = true;
Q_SIGNALS:
    void functionalChanged();
};

class LockscreenState : public QObject {
    Q_OBJECT
Q_SIGNALS:
    void entered(QQuickView *);
};

class ActiveScreenMonitor : public QObject {
    Q_OBJECT
    Q_PROPERTY(QQuickWindow *window MEMBER window REQUIRED FINAL)
    Q_PROPERTY(LockscreenState *lockscreenState READ state WRITE attach REQUIRED FINAL)
    Q_PROPERTY(bool active READ active NOTIFY activeChanged FINAL)
public:
    QQuickWindow *window = nullptr;
    LockscreenState *source = nullptr;
    bool here = false;
    bool active() const { return here; }
    LockscreenState *state() const { return source; }
    void attach(LockscreenState *value) {
        if (source) disconnect(source, nullptr, this, nullptr);
        source = value;
        if (source) connect(source, &LockscreenState::entered, this, &ActiveScreenMonitor::onScreenChange);
    }
public Q_SLOTS:
    void onScreenChange(QQuickView *view) {
        if (here != (view == window)) { here = !here; Q_EMIT activeChanged(); }
    }
Q_SIGNALS:
    void activeChanged();
};

class Windows : public QObject {
    Q_OBJECT
public:
    LockscreenState state;
    QHash<QScreen *, QQuickView *> views;
    bool testing = false, locked = false, isPlain = false;
    bool eventFilter(QObject *, QEvent *) override;
    void lock();
    void focus();
public Q_SLOTS:
    void progress(QString icon, int value, int maximum, QString text);
    void text(QString icon, QString text);
};
