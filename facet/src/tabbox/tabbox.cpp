/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
    SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2009 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

// #define QT_CLEAN_NAMESPACE
//  own
#include "tabbox.h"
// tabbox
#include "tabbox/tabbox_logging.h"
#include "tabbox/tabboxconfig.h"
// kwin
#include "effect/effecthandler.h"
#include "facet/switcher.h"
#include "focuschain.h"
#include "input.h"
#include "input_event.h"
#include "keyboard_input.h"
#include "pointer_input.h"
#include "screenedge.h"
#include "virtualdesktops.h"
#include "window.h"
#include "workspace.h"
// Qt
#include <QAction>
#include <QKeyEvent>
// KDE
#include <KConfig>
#include <KConfigGroup>
#include <KGlobalAccel>
#include <KLazyLocalizedString>

namespace KWin
{

namespace TabBox
{

TabBoxHandlerImpl::TabBoxHandlerImpl(TabBox *tabBox)
    : TabBoxHandler(tabBox)
    , m_tabBox(tabBox)
{
}

TabBoxHandlerImpl::~TabBoxHandlerImpl()
{
}

QString TabBoxHandlerImpl::desktopName(Window *client) const
{
    if (!client->isOnAllDesktops()) {
        return client->desktops().last()->name();
    }
    return VirtualDesktopManager::self()->currentDesktop(client->output())->name();
}

static Window *desktopWindow()
{
    const auto &stacking = workspace()->stackingOrder();
    const auto desktop = std::ranges::find_if(stacking, [](const Window *window) {
        return !window->isDeleted() && window->isClient() && window->isDesktop() && window->isOnCurrentDesktop() && window->output() == workspace()->activeOutput();
    });
    return desktop == stacking.end() ? nullptr : *desktop;
}

QList<Window *> TabBoxHandlerImpl::windows(Window *first) const
{
    QList<Window *> order;
    const bool stacked = config().clientSwitchingMode() == TabBoxConfig::StackingOrderSwitching;
    if (stacked) {
        std::ranges::copy_if(workspace()->stackingOrder(), std::back_inserter(order), &Window::isClient);
    } else if (config().clientSwitchingMode() == TabBoxConfig::FocusChainSwitching) {
        const FocusChain *chain = workspace()->focusChain();
        Window *start = chain->contains(first) || !chain->firstMostRecentlyUsed() ? first : chain->firstMostRecentlyUsed();
        for (Window *window = start; window && (order.isEmpty() || window != start); window = chain->nextMostRecentlyUsed(window)) {
            order.append(window);
        }
    }
    std::vector<Facet::SwitcherWindow> windows;
    for (Window *window : std::as_const(order)) {
        if (window->isDeleted()) {
            continue;
        }
        Window *modal = window->findModal();
        windows.push_back(Facet::SwitcherWindow{
            .window = window,
            .modal = modal,
            .modalMinimized = modal && modal->isMinimized(),
            .minimized = window->isMinimized(),
            .onDesktop = window->isOnCurrentDesktop(),
            .onActivity = window->isOnCurrentActivity(),
            .onScreen = window->output() == workspace()->activeOutput(),
            .offered = window->wantsTabFocus() && !window->skipSwitcher(),
        });
    }
    const Facet::SwitcherRules rules{
        .desktops = config().clientDesktopMode(),
        .activities = config().clientActivitiesMode(),
        .applications = config().clientApplicationsMode(),
        .minimized = config().clientMinimizedMode(),
        .screens = config().clientMultiScreenMode(),
        .active = workspace()->activeWindow(),
        .first = stacked ? first : nullptr,
        .desktop = config().showDesktopMode() == TabBoxConfig::ShowDesktopClient ? desktopWindow() : nullptr,
        .minimizedLast = config().orderMinimizedMode() == TabBoxConfig::GroupByMinimized,
    };
    const auto sameApplication = [](const Window *one, const Window *other) {
        return Window::belongToSameApplication(one, other, Window::SameApplicationCheck::AllowCrossProcesses);
    };
    QList<Window *> list(windows.size() + 1);
    list.resize(Facet::facet_switcher_list(windows.data(), windows.size(), rules, sameApplication, list.data()));
    return list;
}

void TabBoxHandlerImpl::activateAndClose()
{
    m_tabBox->accept();
}

void TabBoxHandlerImpl::highlightWindows(Window *window, QWindow *controller)
{
    if (!effects) {
        return;
    }
    QList<EffectWindow *> windows;
    if (window) {
        windows << window->effectWindow();
    }
    if (Window *t = workspace()->findInternal(controller)) {
        windows << t->effectWindow();
    }
    effects->highlightWindows(windows);
}

bool TabBoxHandlerImpl::noModifierGrab() const
{
    return m_tabBox->noModifierGrab();
}

/*********************************************************
 * TabBox
 *********************************************************/

TabBox::TabBox()
    : m_displayRefcount(0)
    , m_tabGrab(false)
    , m_noModifierGrab(false)
    , m_forcedGlobalMouseGrab(false)
    , m_ready(false)
{
    m_isShown = false;
    m_tabBox = new TabBoxHandlerImpl(this);
    QTimer::singleShot(0, this, &TabBox::handlerReady);

    m_tabBoxMode = TabBoxWindowsMode; // init variables
    connect(&m_delayedShowTimer, &QTimer::timeout, this, &TabBox::show);
    connect(Workspace::self(), &Workspace::configChanged, this, &TabBox::reconfigure);
    connect(Workspace::self(), &Workspace::windowAdded, this, &TabBox::handleWindowAdded);
    connect(Workspace::self(), &Workspace::windowRemoved, this, &TabBox::handleWindowRemoved);
    Workspace::self()->forEachWindow([this](Window *window) {
        watchWindow(window);
    });
}

TabBox::~TabBox() = default;

void TabBox::handlerReady()
{
    m_tabBox->setConfig(m_configs[TabBoxWindowsMode]);
    reconfigure();
    m_ready = true;
}

// Forward and backward for each mode
static constexpr KLazyLocalizedString s_actions[] = {
    kli18n("Walk Through Windows"),
    kli18n("Walk Through Windows (Reverse)"),
    kli18n("Walk Through Windows Alternative"),
    kli18n("Walk Through Windows Alternative (Reverse)"),
    kli18n("Walk Through Windows of Current Application"),
    kli18n("Walk Through Windows of Current Application (Reverse)"),
    kli18n("Walk Through Windows of Current Application Alternative"),
    kli18n("Walk Through Windows of Current Application Alternative (Reverse)"),
};

QAction *TabBox::key(int which, const QList<QKeySequence> &shortcuts)
{
    QAction *a = new QAction(this);
    a->setProperty("componentName", QStringLiteral("kwin"));
    a->setObjectName(QString::fromUtf8(s_actions[which].untranslatedText()));
    a->setText(s_actions[which].toString());
    KGlobalAccel::self()->setGlobalShortcut(a, shortcuts);
    connect(a, &QAction::triggered, this, [this, which] {
        navigatingThroughWindows(TabBoxMode(which / 2), which % 2 == 0);
    });
    globalShortcutChanged(a, KGlobalAccel::self()->shortcut(a));
    return a;
}

void TabBox::initShortcuts()
{
    const auto keys = [this](TabBoxMode mode, const QList<QKeySequence> &forward = {}, const QList<QKeySequence> &backward = {}) {
        QAction *action = key(2 * mode, forward);
        KGlobalAccel::setInverseShortcutActions(action, key(2 * mode + 1, backward));
    };
    keys(TabBoxWindowsMode, {Qt::MetaModifier | Qt::Key_Tab, Qt::AltModifier | Qt::Key_Tab}, {Qt::MetaModifier | Qt::ShiftModifier | Qt::Key_Tab, Qt::AltModifier | Qt::ShiftModifier | Qt::Key_Tab});
    keys(TabBoxCurrentAppWindowsMode, {Qt::MetaModifier | Qt::Key_QuoteLeft, Qt::AltModifier | Qt::Key_QuoteLeft}, {Qt::MetaModifier | Qt::Key_AsciiTilde, Qt::AltModifier | Qt::Key_AsciiTilde});
    keys(TabBoxWindowsAlternativeMode);
    keys(TabBoxCurrentAppWindowsAlternativeMode);

    connect(KGlobalAccel::self(), &KGlobalAccel::globalShortcutChanged, this, [this](QAction *action) {
        globalShortcutChanged(action, KGlobalAccel::self()->shortcut(action));
    });
}

void TabBox::globalShortcutChanged(QAction *action, const QList<QKeySequence> &seq)
{
    for (size_t i = 0; i < m_shortcuts.size(); ++i) {
        if (action->objectName() == QLatin1StringView(s_actions[i].untranslatedText())) {
            m_shortcuts[i] = Shortcut(seq);
        }
    }
}

TabBox::Shortcut::Shortcut(const QList<QKeySequence> &sequences)
{
    for (const QKeySequence &sequence : sequences) {
        for (int i = 0; i < sequence.count(); ++i) {
            keys.append(sequence[i].toCombined());
        }
        if (!sequence.isEmpty()) {
            held |= sequence[sequence.count() - 1].keyboardModifiers() & (Qt::ShiftModifier | Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier);
        }
    }
}

bool TabBox::Shortcut::isHeld() const
{
    return bool(input()->modifiersRelevantForGlobalShortcuts() & held);
}

void TabBox::setMode(TabBoxMode mode)
{
    m_tabBoxMode = mode;
    m_tabBox->setConfig(m_configs[mode]);
}

void TabBox::reset(bool partial_reset)
{
    m_tabBox->createModel(partial_reset);
    if (!partial_reset) {
        const QModelIndex activeIndex = m_tabBox->index(workspace()->activeWindow());
        if (activeIndex.isValid()) {
            setCurrentIndex(activeIndex);
        } else {
            setCurrentIndex(m_tabBox->first());
        }
    } else {
        if (!m_tabBox->currentIndex().isValid() || !m_tabBox->client(m_tabBox->currentIndex())) {
            setCurrentIndex(m_tabBox->first());
        }
    }

    Q_EMIT tabBoxUpdated();
}

void TabBox::watchWindow(Window *window)
{
    connect(window, &Window::closed, this, [this, window]() {
        handleWindowClosed(window);
    });
}

void TabBox::handleWindowAdded(Window *window)
{
    if (window->skipSwitcher()) {
        return;
    }
    watchWindow(window);
    reset(true);
}

void TabBox::handleWindowRemoved(Window *)
{
    reset(true);
}

void TabBox::handleWindowClosed(Window *window)
{
    if (isDisplayed() && currentClient() == window) {
        nextPrev(true);
    }
}

void TabBox::nextPrev(bool next)
{
    setCurrentIndex(m_tabBox->nextPrev(next), false);
    Q_EMIT tabBoxUpdated();
}

Window *TabBox::currentClient()
{
    if (Window *client = m_tabBox->client(m_tabBox->currentIndex())) {
        if (!Workspace::self()->hasWindow(client)) {
            return nullptr;
        }
        return client;
    } else {
        return nullptr;
    }
}

QList<Window *> TabBox::currentClientList()
{
    return m_tabBox->clientList();
}

void TabBox::setCurrentClient(Window *newClient)
{
    setCurrentIndex(m_tabBox->index(newClient));
}

void TabBox::setCurrentIndex(QModelIndex index, bool notifyEffects)
{
    if (!index.isValid()) {
        return;
    }
    m_tabBox->setCurrentIndex(index);
    if (notifyEffects) {
        Q_EMIT tabBoxUpdated();
    }
}

bool TabBox::haveActiveClient()
{
    return m_tabBox->index(workspace()->activeWindow()).isValid();
}

void TabBox::show()
{
    m_scrollAccumulator.reset();
    Q_EMIT tabBoxAdded(m_tabBoxMode);
    if (isDisplayed()) {
        m_isShown = false;
        return;
    }
    workspace()->setShowingDesktop(false);
    reference();
    m_isShown = true;
    m_tabBox->show();
}

void TabBox::hide(bool abort)
{
    m_delayedShowTimer.stop();
    if (m_isShown) {
        m_isShown = false;
        unreference();
    }
    Q_EMIT tabBoxClosed();
    if (isDisplayed()) {
        qCDebug(KWIN_TABBOX) << "Tab box was not properly closed by an effect";
    }
    m_tabBox->hide(abort);
}

void TabBox::reconfigure()
{
    KSharedConfigPtr c = kwinApp()->config();
    KConfigGroup config = c->group(QStringLiteral("TabBox"));

    loadConfig(c->group(QStringLiteral("TabBox")), m_configs[TabBoxWindowsMode]);
    loadConfig(c->group(QStringLiteral("TabBoxAlternative")), m_configs[TabBoxWindowsAlternativeMode]);

    m_configs[TabBoxCurrentAppWindowsMode] = m_configs[TabBoxWindowsMode];
    m_configs[TabBoxCurrentAppWindowsMode].setClientApplicationsMode(TabBoxConfig::AllWindowsCurrentApplication);
    m_configs[TabBoxCurrentAppWindowsAlternativeMode] = m_configs[TabBoxWindowsAlternativeMode];
    m_configs[TabBoxCurrentAppWindowsAlternativeMode].setClientApplicationsMode(TabBoxConfig::AllWindowsCurrentApplication);

    m_tabBox->setConfig(m_configs[TabBoxWindowsMode]);

    m_delayShowTime = config.readEntry<int>("DelayTime", 90);

    QList<ElectricBorder> *borders = &m_borderActivate;
    QString borderConfig = QStringLiteral("BorderActivate");
    for (int i = 0; i < 2; ++i) {
        for (ElectricBorder border : std::as_const(*borders)) {
            workspace()->screenEdges()->unreserve(border, this);
        }
        borders->clear();
        QStringList list = config.readEntry(borderConfig, QStringList());
        for (const QString &s : std::as_const(list)) {
            bool ok;
            const int i = s.toInt(&ok);
            if (!ok) {
                continue;
            }
            borders->append(ElectricBorder(i));
            workspace()->screenEdges()->reserve(ElectricBorder(i), this, "toggle");
        }
        borders = &m_borderAlternativeActivate;
        borderConfig = QStringLiteral("BorderAlternativeActivate");
    }

    auto touchConfig = [this, config](const QString &key, QHash<ElectricBorder, QAction *> &actions, TabBoxMode mode, const QStringList &defaults = QStringList{}) {
        // fist erase old config
        for (auto it = actions.begin(); it != actions.end();) {
            delete it.value();
            it = actions.erase(it);
        }
        // now new config
        const QStringList list = config.readEntry(key, defaults);
        for (const auto &s : list) {
            bool ok;
            const int i = s.toInt(&ok);
            if (!ok) {
                continue;
            }
            QAction *a = new QAction(this);
            connect(a, &QAction::triggered, this, std::bind(&TabBox::toggleMode, this, mode));
            workspace()->screenEdges()->reserveTouch(ElectricBorder(i), a);
            actions.insert(ElectricBorder(i), a);
        }
    };
    touchConfig(QStringLiteral("TouchBorderActivate"), m_touchActivate, TabBoxWindowsMode);
    touchConfig(QStringLiteral("TouchBorderAlternativeActivate"), m_touchAlternativeActivate, TabBoxWindowsAlternativeMode);
}

void TabBox::loadConfig(const KConfigGroup &config, TabBoxConfig &tabBoxConfig)
{
    tabBoxConfig.setClientDesktopMode(TabBoxConfig::ClientDesktopMode(
        config.readEntry<int>("DesktopMode", TabBoxConfig::defaultDesktopMode())));
    tabBoxConfig.setClientActivitiesMode(TabBoxConfig::ClientActivitiesMode(
        config.readEntry<int>("ActivitiesMode", TabBoxConfig::defaultActivitiesMode())));
    tabBoxConfig.setClientApplicationsMode(TabBoxConfig::ClientApplicationsMode(
        config.readEntry<int>("ApplicationsMode", TabBoxConfig::defaultApplicationsMode())));
    tabBoxConfig.setOrderMinimizedMode(TabBoxConfig::OrderMinimizedMode(
        config.readEntry<int>("OrderMinimizedMode", TabBoxConfig::defaultOrderMinimizedMode())));
    tabBoxConfig.setClientMinimizedMode(TabBoxConfig::ClientMinimizedMode(
        config.readEntry<int>("MinimizedMode", TabBoxConfig::defaultMinimizedMode())));
    tabBoxConfig.setShowDesktopMode(TabBoxConfig::ShowDesktopMode(
        config.readEntry<int>("ShowDesktopMode", TabBoxConfig::defaultShowDesktopMode())));
    tabBoxConfig.setClientMultiScreenMode(TabBoxConfig::ClientMultiScreenMode(
        config.readEntry<int>("MultiScreenMode", TabBoxConfig::defaultMultiScreenMode())));
    tabBoxConfig.setClientSwitchingMode(TabBoxConfig::ClientSwitchingMode(
        config.readEntry<int>("SwitchingMode", TabBoxConfig::defaultSwitchingMode())));
    tabBoxConfig.setShowScreenMode(TabBoxConfig::ShowScreenMode(
        config.readEntry<int>("ShowScreenMode", TabBoxConfig::defaultShowScreenMode())));

    tabBoxConfig.setShowTabBox(config.readEntry<bool>("ShowTabBox",
                                                      TabBoxConfig::defaultShowTabBox()));
    tabBoxConfig.setHighlightWindows(config.readEntry<bool>("HighlightWindows",
                                                            TabBoxConfig::defaultHighlightWindow()));

    tabBoxConfig.setLayoutName(config.readEntry<QString>("LayoutName", TabBoxConfig::defaultLayoutName()));
}

void TabBox::delayedShow()
{
    if (isDisplayed() || m_delayedShowTimer.isActive()) {
        // already called show - no need to call it twice
        return;
    }

    if (!m_delayShowTime) {
        show();
        return;
    }

    m_delayedShowTimer.setSingleShot(true);
    m_delayedShowTimer.start(m_delayShowTime);
}

bool TabBox::pointerMotion(PointerMotionEvent *event)
{
    if (!m_isShown && isDisplayed()) {
        // tabbox has been replaced, check effects
        if (effects && effects->pointerMotion(event)) {
            return true;
        }
    }

    if (!m_tabBox->containsPos(event->position.toPoint())) {
        // filter out all events which are not on the TabBox window.
        // We don't want windows to react on the mouse events
        return true;
    }
    return false;
}

bool TabBox::pointerButton(PointerButtonEvent *event)
{
    if (!m_isShown && isDisplayed()) {
        // tabbox has been replaced, check effects
        if (effects && effects->pointerButton(event)) {
            return true;
        }
    }

    if (event->state == PointerButtonState::Pressed && !m_tabBox->containsPos(event->position.toPoint())) {
        close(); // click outside closes tab
        return true;
    }

    // we do not filter it out, the internal filter takes care
    return false;
}

bool TabBox::pointerAxis(PointerAxisEvent *event)
{
    if (!m_isShown && isDisplayed()) {
        // tabbox has been replaced, check effects
        if (effects && effects->pointerAxis(event)) {
            return true;
        }
    }

    if (event->delta || event->deltaV120) {
        const qreal scrollSteps = m_scrollAccumulator.accumulate(event);
        if (scrollSteps != 0) {
            const bool forward = ((event->inverted ? -1 : 1) * scrollSteps) > 0;
            const int steps = qAbs(static_cast<int>(scrollSteps));
            for (int i = 0; i < steps; ++i) {
                const QModelIndex index = m_tabBox->nextPrev(forward);
                if (index.isValid()) {
                    setCurrentIndex(index);
                }
            }
        }
    }

    return true;
}

void TabBox::grabbedKeyEvent(QKeyEvent *event)
{
    Q_EMIT tabBoxKeyEvent(event);
    if (!m_isShown && isDisplayed()) {
        // tabbox has been replaced, check effects
        return;
    }
    if (m_noModifierGrab) {
        if (event->key() == Qt::Key_Enter || event->key() == Qt::Key_Return || event->key() == Qt::Key_Space) {
            accept();
            return;
        }
    }
    m_tabBox->grabbedKeyEvent(event);
}

void TabBox::navigatingThroughWindows(TabBoxMode mode, bool forward)
{
    if (!m_ready || isGrabbed() || effects->hasActiveFullScreenEffect()) {
        return;
    }
    if (!options->focusPolicyIsReasonable()) {
        // ungrabXKeyboard(); // need that because of accelerator raw mode
        //  CDE style raise / lower
        CDEWalkThroughWindows(forward);
    } else {
        if (m_shortcuts[2 * mode + !forward].isHeld()) {
            startKDEWalkThroughWindows(forward, mode);
        } else {
            // if the shortcut has no modifiers, don't show the tabbox,
            // don't grab, but simply go to the next window
            KDEOneStepThroughWindows(forward, mode);
        }
    }
}

bool TabBox::toggle(ElectricBorder eb)
{
    if (m_borderAlternativeActivate.contains(eb)) {
        return toggleMode(TabBoxWindowsAlternativeMode);
    } else {
        return toggleMode(TabBoxWindowsMode);
    }
}

bool TabBox::toggleMode(TabBoxMode mode)
{
    if (!options->focusPolicyIsReasonable()) {
        return false; // not supported.
    }
    if (isDisplayed()) {
        accept();
        return true;
    }
    if (!establishTabBoxGrab()) {
        return false;
    }
    m_noModifierGrab = m_tabGrab = true;

    input()->keyboard()->update();
    input()->pointer()->setEnableConstraints(false);

    setMode(mode);
    reset();
    show();
    return true;
}

bool TabBox::startKDEWalkThroughWindows(bool forward, TabBoxMode mode)
{
    if (!establishTabBoxGrab()) {
        return false;
    }
    m_tabGrab = true;
    m_noModifierGrab = false;

    input()->keyboard()->update();
    input()->pointer()->setEnableConstraints(false);

    setMode(mode);
    reset();

    if (haveActiveClient()) {
        nextPrev(forward);
    }

    delayedShow();

    return true;
}

void TabBox::CDEWalkThroughWindows(bool forward)
{
    // this function find the first suitable client for unreasonable focus
    // policies - the topmost one, with some exceptions (can't be keepabove/below,
    // otherwise it gets stuck on them)
    const auto &stacking = workspace()->stackingOrder();
    const auto top = std::find_if(stacking.rbegin(), stacking.rend(), [](const Window *window) {
        return !window->isDeleted() && window->isClient() && window->isOnCurrentActivity() && window->isOnCurrentDesktop() && !window->isSpecialWindow()
            && window->isShown() && window->wantsTabFocus() && !window->keepAbove() && !window->keepBelow();
    });
    if (top == stacking.rend()) {
        return;
    }
    Window *const current = *top;
    const bool everyDesktop = KConfigGroup(kwinApp()->config(), QStringLiteral("TabBox")).readEntry("TraverseAll", false);
    const auto &windows = workspace()->windows();
    std::vector<Facet::SwitcherTurn> turns;
    for (const Window *window : windows) {
        const bool ready = (everyDesktop || window->isOnCurrentDesktop()) && !window->isMinimized() && window->wantsTabFocus() && !window->keepAbove() && !window->keepBelow() && window->isOnCurrentActivity();
        turns.push_back({window->isClient(), ready});
    }
    const auto next = Facet::facet_switcher_beside(turns.data(), turns.size(), windows.indexOf(current), forward);
    if (next < 0) {
        return;
    }
    Window *const window = windows[next];
    if (window != current) {
        workspace()->lowerWindow(current);
    }
    if (!window->isOnCurrentDesktop()) {
        VirtualDesktopManager::self()->setCurrent(window->desktops().constLast(), window->output());
    }
    workspace()->raiseWindow(window);
}

void TabBox::KDEOneStepThroughWindows(bool forward, TabBoxMode mode)
{
    setMode(mode);
    reset();

    if (haveActiveClient()) {
        nextPrev(forward);
    }

    if (Window *c = currentClient()) {
        Workspace::self()->activateWindow(c);
    }
}

void TabBox::keyPress(const KeyboardKeyEvent &keyEvent)
{
    if (!m_tabGrab) {
        return;
    }

    std::array<Facet::SwitcherKeys, 2 * TABBOX_MODE_COUNT> shortcuts;
    std::ranges::transform(m_shortcuts, shortcuts.begin(), [](const Shortcut &shortcut) {
        return Facet::SwitcherKeys(shortcut.keys.constData(), shortcut.keys.size());
    });
    const Facet::SwitcherPress press{
        .key = uint32_t((keyEvent.modifiers | keyEvent.key).toCombined()),
        .mode = uint32_t(mode()),
        .row = m_tabBox->currentIndex().row(),
        .rows = int(m_tabBox->clientList().count()),
        .repeated = keyEvent.state == KeyboardKeyState::Repeated,
    };
    const auto answer = Facet::facet_switcher_press(press, shortcuts.data(), shortcuts.size());
    switch (answer.deed) {
    case Facet::SwitcherDeed::Nothing:
        break;
    case Facet::SwitcherDeed::Cancel:
        close(true);
        break;
    case Facet::SwitcherDeed::Pass: {
        QKeyEvent event(QEvent::KeyPress, keyEvent.key, Qt::NoModifier);
        grabbedKeyEvent(&event);
        break;
    }
    case Facet::SwitcherDeed::Change:
        accept(false);
        setMode(TabBoxMode(answer.mode));
        // Whoever closes the list before that, or changes it again, doesn't want this step any more.
        m_change = std::make_unique<QObject>();
        QTimer::singleShot(50, m_change.get(), [this, forward = answer.forward] {
            reset();
            nextPrev(forward);
        });
        break;
    case Facet::SwitcherDeed::Step:
        nextPrev(answer.forward);
        break;
    }
}

void TabBox::close(bool abort)
{
    if (isGrabbed()) {
        removeTabBoxGrab();
    }
    hide(abort);
    m_change.reset();
    m_tabGrab = false;
    m_noModifierGrab = false;

    input()->keyboard()->update();
    input()->pointer()->setEnableConstraints(true);
}

void TabBox::accept(bool closeTabBox)
{
    Window *c = currentClient();
    if (closeTabBox) {
        close();
    }
    if (c) {
        Workspace::self()->activateWindow(c);
        if (c->isDesktop()) {
            Workspace::self()->setShowingDesktop(!Workspace::self()->showingDesktop(), !m_configs[TabBoxWindowsMode].isHighlightWindows());
        }
    }
}

void TabBox::modifiersReleased()
{
    if (m_noModifierGrab) {
        return;
    }
    // Close the switcher as soon as the modifier keys that activated it are no
    // longer held, even if a non-modifier key (e.g. Tab) is still pressed or
    // the keys are released out of order.
    if (m_tabGrab && !m_shortcuts[2 * mode()].isHeld()) {
        accept();
    }
}

bool TabBox::establishTabBoxGrab()
{
    m_forcedGlobalMouseGrab = true;
    return true;
}

void TabBox::removeTabBoxGrab()
{
    m_forcedGlobalMouseGrab = false;
}

} // namespace TabBox
} // namespace

#include "moc_tabbox.cpp"
