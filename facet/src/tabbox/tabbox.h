/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include "input_event.h"
#include "tabbox/tabboxconfig.h"
#include "tabbox/tabboxhandler.h"

#include <QKeySequence>
#include <QModelIndex>
#include <QTimer>

#include <memory>

class KConfigGroup;
class KLazyLocalizedString;
class QAction;
class QMouseEvent;
class QKeyEvent;
class QWheelEvent;

namespace KWin
{

struct PointerAxisEvent;
struct PointerButtonEvent;
struct PointerMotionEvent;
class Workspace;
class Window;

namespace TabBox
{

struct TabBoxConfig;
class TabBox;

constexpr int TABBOX_MODE_COUNT = 4;

class TabBoxHandlerImpl : public TabBoxHandler
{
public:
    explicit TabBoxHandlerImpl(TabBox *tabBox);
    ~TabBoxHandlerImpl() override;

    QString desktopName(Window *client) const override;
    QList<Window *> windows(Window *first) const override;
    void activateAndClose() override;
    void highlightWindows(Window *window = nullptr, QWindow *controller = nullptr) override;
    bool noModifierGrab() const override;

private:
    TabBox *m_tabBox;
};

class KWIN_EXPORT TabBox : public QObject
{
    Q_OBJECT

public:
    explicit TabBox();
    ~TabBox();

    /**
     * Returns the currently displayed client ( only works in TabBoxWindowsMode ).
     * Returns 0 if no client is displayed.
     */
    Window *currentClient();

    /**
     * Returns the list of clients potentially displayed ( only works in
     * TabBoxWindowsMode ).
     * Returns an empty list if no clients are available.
     */
    QList<Window *> currentClientList();

    /**
     * Change the currently selected client, and notify the effects.
     */
    void setCurrentClient(Window *newClient);

    /**
     * Return whether the active client is present in the client list.
     */
    bool haveActiveClient();

    void setMode(TabBoxMode mode);
    TabBoxMode mode() const
    {
        return m_tabBoxMode;
    }

    /**
     * Resets the tab box to display the active client in TabBoxWindowsMode
     */
    void reset(bool partial_reset = false);

    /**
     * Shows the next or previous item, depending on \a next
     */
    void nextPrev(bool next = true);

    /**
     * Shows the tab box after some delay.
     *
     * If the 'DelayTime' setting is 0, show() is simply called.
     *
     * Otherwise, we start a timer for the delay given in the settings and only
     * do a show() when it times out.
     *
     * This means that you can alt-tab between windows and you don't see the
     * tab box immediately. Not only does this make alt-tabbing faster, it gives
     * less 'flicker' to the eyes. You don't need to see the tab box if you're
     * just quickly switching between 2 or 3 windows. It seems to work quite
     * nicely.
     */
    void delayedShow();

    /**
     * Notify effects that the tab box is being hidden.
     */
    void hide(bool abort = false);

    /**
     * Increases the reference count, preventing the default tabbox from showing.
     *
     * @see unreference
     * @see isDisplayed
     */
    void reference()
    {
        ++m_displayRefcount;
    }

    /**
     * Decreases the reference count. Only when the reference count is 0 will
     * the default tab box be shown.
     */
    void unreference()
    {
        --m_displayRefcount;
    }

    /**
     * Returns whether the tab box is being displayed, either natively or by an
     * effect.
     *
     * @see reference
     * @see unreference
     */
    bool isDisplayed() const
    {
        return m_displayRefcount > 0;
    }

    /**
     * @returns @c true if TabBox is shown, @c false if replaced by Effect
     */
    bool isShown() const
    {
        return m_isShown;
    }

    bool pointerMotion(PointerMotionEvent *event);
    bool pointerButton(PointerButtonEvent *event);
    bool pointerAxis(PointerAxisEvent *event);

    bool handleWheelEvent(QWheelEvent *event);
    void grabbedKeyEvent(QKeyEvent *event);

    bool isGrabbed() const
    {
        return m_tabGrab;
    }

    void initShortcuts();

    void keyPress(const KeyboardKeyEvent &keyEvent);
    void modifiersReleased();

    bool forcedGlobalMouseGrab() const
    {
        return m_forcedGlobalMouseGrab;
    }

    bool noModifierGrab() const
    {
        return m_noModifierGrab;
    }
    void setCurrentIndex(QModelIndex index, bool notifyEffects = true);

public Q_SLOTS:
    /**
     * Notify effects that the tab box is being shown, and only display the
     * default tab box QFrame if no effect has referenced the tab box.
     */
    void show();
    void close(bool abort = false);
    void accept(bool closeTabBox = true);
    void handlerReady();

    bool toggle(ElectricBorder eb);

Q_SIGNALS:
    void tabBoxAdded(int);
    void tabBoxClosed();
    void tabBoxUpdated();
    void tabBoxKeyEvent(QKeyEvent *);

private:
    explicit TabBox(QObject *parent);
    void loadConfig(const KConfigGroup &config, TabBoxConfig &tabBoxConfig);
    void watchWindow(Window *window);
    void handleWindowAdded(Window *window);
    void handleWindowRemoved(Window *window);
    void handleWindowClosed(Window *window);

    bool startKDEWalkThroughWindows(bool forward, TabBoxMode mode); // TabBoxWindowsMode | TabBoxWindowsAlternativeMode
    void navigatingThroughWindows(TabBoxMode mode, bool forward); // TabBoxWindowsMode | TabBoxWindowsAlternativeMode
    void CDEWalkThroughWindows(bool forward);
    void KDEOneStepThroughWindows(bool forward, TabBoxMode mode); // TabBoxWindowsMode | TabBoxWindowsAlternativeMode
    bool establishTabBoxGrab();
    void removeTabBoxGrab();
    QAction *key(int which, const QList<QKeySequence> &shortcuts);

    bool toggleMode(TabBoxMode mode);

private Q_SLOTS:
    void reconfigure();
    void globalShortcutChanged(QAction *action, const QList<QKeySequence> &seq);

private:
    TabBoxMode m_tabBoxMode;
    TabBoxHandlerImpl *m_tabBox;
    int m_delayShowTime;

    QTimer m_delayedShowTimer;
    std::unique_ptr<QObject> m_change; // a step that waits for the list of another mode
    int m_displayRefcount;

    std::array<TabBoxConfig, TABBOX_MODE_COUNT> m_configs;
    // false if an effect has referenced the tabbox
    // true if tabbox is active (independent on showTabbox setting)
    bool m_isShown;
    bool m_tabGrab;
    // true if tabbox is in modal mode which does not require holding a modifier
    bool m_noModifierGrab;
    struct Shortcut
    {
        Shortcut() = default;
        explicit Shortcut(const QList<QKeySequence> &sequences);
        // Whether one of the modifiers that belong to it is pressed
        bool isHeld() const;

        QList<uint32_t> keys;
        Qt::KeyboardModifiers held;
    };
    std::array<Shortcut, 2 * TABBOX_MODE_COUNT> m_shortcuts; // forward and backward for each mode
    bool m_forcedGlobalMouseGrab;
    bool m_ready; // indicates whether the config is completely loaded
    QList<ElectricBorder> m_borderActivate, m_borderAlternativeActivate;
    QList<QAction *> m_touchActivate, m_touchAlternativeActivate;
    MouseWheelAccumulator m_scrollAccumulator;
};

} // namespace TabBox
} // namespace
