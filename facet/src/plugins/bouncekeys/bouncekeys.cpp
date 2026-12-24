/*
    SPDX-FileCopyrightText: 2023 Nicolas Fella <nicolas.fella@gmx.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "bouncekeys.h"
#include "facet/keys.h"
#include "keyboard_input.h"

BounceKeysFilter::BounceKeysFilter()
    : KWin::InputEventFilter(KWin::InputFilterOrder::BounceKeys)
    , m_configWatcher(KConfigWatcher::create(KSharedConfig::openConfig("kaccessrc")))
    , m_keys(KWin::Facet::facet_bounce_new())
{
    const QLatin1StringView groupName("Keyboard");
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this, groupName](const KConfigGroup &group) {
        if (group.name() == groupName) {
            loadConfig(group);
        }
    });
    loadConfig(m_configWatcher->config()->group(groupName));
}

BounceKeysFilter::~BounceKeysFilter()
{
    KWin::Facet::facet_bounce_free(m_keys);
}

void BounceKeysFilter::loadConfig(const KConfigGroup &group)
{
    KWin::input()->uninstallInputEventFilter(this);

    if (group.readEntry<bool>("BounceKeys", false)) {
        KWin::input()->installInputEventFilter(this);

        m_delay = group.readEntry<int>("BounceKeysDelay", 500);
    } else {
        KWin::Facet::facet_bounce_clear(m_keys);
    }
}

bool BounceKeysFilter::keyboardKey(KWin::KeyboardKeyEvent *event)
{
    return KWin::Facet::facet_bounce_filter(m_keys, event->key, event->state, event->timestamp.count(), m_delay);
}

#include "moc_bouncekeys.cpp"
