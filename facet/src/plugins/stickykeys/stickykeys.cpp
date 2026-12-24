/*
    SPDX-FileCopyrightText: 2022 Nicolas Fella <nicolas.fella@gmx.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "stickykeys.h"
#include "effect/effecthandler.h"
#include "keyboard_input.h"
#include "xkb.h"

#include <QTimer>

#include <KLazyLocalizedString>
#if KWIN_BUILD_NOTIFICATIONS
#include <KNotification>
#endif

namespace KWin
{

struct Modifier
{
    Qt::Key key;
    Xkb::Modifier modifier;
    KLazyLocalizedString lockedText;
};

static const std::array<Modifier, 5> modifiers = {
    Modifier{Qt::Key_Shift, Xkb::Shift, kli18n("The Shift key has been locked and is now active for all of the following keypresses.")},
    Modifier{Qt::Key_Control, Xkb::Control, kli18n("The Control key has been locked and is now active for all of the following keypresses.")},
    Modifier{Qt::Key_Alt, Xkb::Mod1, kli18n("The Alt key has been locked and is now active for all of the following keypresses.")},
    Modifier{Qt::Key_Meta, Xkb::Mod4, kli18n("The Meta key has been locked and is now active for all of the following keypresses.")},
    Modifier{Qt::Key_AltGr, Xkb::Mod5, kli18n("The AltGr key has been locked and is now active for all of the following keypresses.")},
};

StickyKeysFilter::StickyKeysFilter()
    : InputEventFilter(InputFilterOrder::StickyKeys)
    , m_configWatcher(KConfigWatcher::create(KSharedConfig::openConfig("kaccessrc")))
{
    const QLatin1StringView groupName("Keyboard");
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this, groupName](const KConfigGroup &group) {
        if (group.name() == groupName) {
            loadConfig(group);
        }
    });
    loadConfig(m_configWatcher->config()->group(groupName));
}

void StickyKeysFilter::loadConfig(const KConfigGroup &group)
{
    input()->uninstallInputEventFilter(this);

    const Facet::StickyConfig config{
        .lock = group.readEntry<bool>("StickyKeysLatch", true),
        .notify = group.readEntry<bool>("kNotifyModifiers", false),
        .autoOff = group.readEntry<bool>("StickyKeysAutoOff", false),
        .bell = group.readEntry<bool>("StickyKeysBeep", false),
    };
    const bool enabled = group.readEntry<bool>("StickyKeys", false);
    const auto changes = Facet::facet_sticky_configure(m_keys, config, enabled);
    if (enabled) {
        input()->installInputEventFilter(this);
    }
    apply(changes);
    if (changes.unlatch || changes.unlock) {
        input()->keyboard()->xkb()->forwardModifiers();
        Q_EMIT input()->keyboard()->xkb()->modifierStateChanged();
    }
}

void StickyKeysFilter::apply(const Facet::StickyChanges &changes)
{
    Xkb *xkb = input()->keyboard()->xkb();
    for (const auto &[key, modifier, lockedText] : modifiers) {
        if ((changes.latch | changes.unlatch) & modifier) {
            xkb->setModifierLatched(modifier, changes.latch & modifier);
        }
        if ((changes.lock | changes.unlock) & modifier) {
            xkb->setModifierLocked(modifier, changes.lock & modifier);
        }
#if KWIN_BUILD_NOTIFICATIONS
        if (changes.notify && (changes.lock & modifier)) {
            auto notification = new KNotification("modifierkey-locked");
            notification->setComponentName("kaccess");
            notification->setText(lockedText.toString());
            notification->sendEvent();
        }
#endif
    }
}

bool StickyKeysFilter::keyboardKey(KeyboardKeyEvent *event)
{
    const auto it = std::ranges::find(modifiers, event->key, &Modifier::key);
    const auto changes = Facet::facet_sticky_key(m_keys, it == modifiers.end() ? Xkb::NoModifier : it->modifier, event->state);
    if (changes.bell) {
        if (auto effect = effects->provides(Effect::SystemBell)) {
            effect->perform(Effect::SystemBell, {});
        }
    }
    apply(changes);
    if (changes.disable) {
        input()->uninstallInputEventFilter(this);
    }
    if (changes.latch || changes.unlatch || changes.lock || changes.unlock) {
        Q_EMIT input()->keyboard()->xkb()->modifierStateChanged();
    }
    return false;
}

bool StickyKeysFilter::pointerButton(PointerButtonEvent *event)
{
    if (event->state != PointerButtonState::Released) {
        return false;
    }
    if (const uint32_t unlatch = Facet::facet_sticky_unlatch(m_keys)) {
        apply({.unlatch = unlatch});
        // We need to delay the modifier update until the client received the mouse event, otherwise
        // the updated modifiers arrive before the mouse event and e.g. Ctrl+Click won't work
        QTimer::singleShot(0, this, [] {
            input()->keyboard()->xkb()->forwardModifiers();
        });
    }
    return false;
}

}

#include "moc_stickykeys.cpp"
