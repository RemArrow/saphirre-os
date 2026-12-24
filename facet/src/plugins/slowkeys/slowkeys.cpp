/*
    SPDX-FileCopyrightText: 2025 Martin Riethmayer <ripper@freakmail.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#include "slowkeys.h"
#include "effect/effecthandler.h"
#include "input_event.h"

namespace KWin
{

SlowKeysFilter::SlowKeysFilter()
    : InputEventFilter(InputFilterOrder::SlowKeys)
    , m_configWatcher(KConfigWatcher::create(KSharedConfig::openConfig("kaccessrc")))
    , m_keys(Facet::facet_slow_new())
{
    const QLatin1StringView groupName("Keyboard");
    connect(m_configWatcher.get(), &KConfigWatcher::configChanged, this, [this, groupName](const KConfigGroup &group) {
        if (group.name() == groupName) {
            loadConfig(group);
        }
    });
    loadConfig(m_configWatcher->config()->group(groupName));
}

SlowKeysFilter::~SlowKeysFilter()
{
    Facet::facet_slow_free(m_keys);
}

void SlowKeysFilter::loadConfig(const KConfigGroup &group)
{
    input()->uninstallInputEventFilter(this);

    if (group.readEntry<bool>("SlowKeys", false)) {
        input()->installInputEventFilter(this);

        m_delay = group.readEntry<int>("SlowKeysDelay", 500);
        m_bells.press = group.readEntry<bool>("SlowKeysPressBeep", false);
        m_bells.accept = group.readEntry<bool>("SlowKeysAcceptBeep", false);
        m_bells.reject = group.readEntry<bool>("SlowKeysRejectBeep", false);
    } else {
        Facet::facet_slow_clear(m_keys);
    }
}

bool SlowKeysFilter::keyboardKey(KeyboardKeyEvent *event)
{
    const std::chrono::nanoseconds now = std::chrono::steady_clock::now().time_since_epoch();
    const auto result = Facet::facet_slow_filter(m_keys, event->key, event->state, now.count(), m_delay, m_bells);
    if (result.bell) {
        if (auto effect = effects->provides(Effect::SystemBell)) {
            effect->perform(Effect::SystemBell, {});
        }
    }
    // The first event that gets through was a repeated one so far
    event->state = result.state;
    return result.consumed;
}

}
#include "moc_slowkeys.cpp"
