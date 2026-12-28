/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2013 Antonis Tsiapaliokas <kok3rs@gmail.com>
    SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/
#include "effectsmodel.h"

#include "config-kwin.h"
#include "facet/effectspage.h"

#include <kwin_effects_interface.h>

#include <KAboutApplicationDialog>
#include <KAboutData>
#include <KCMultiDialog>
#include <KConfigGroup>
#include <KLocalizedString>
#include <KPackage/PackageLoader>
#include <KPluginMetaData>

#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDialog>
#include <QDirIterator>
#include <QJsonObject>
#include <QMetaEnum>
#include <QQuickRenderControl>
#include <QStandardPaths>
#include <QWindow>

#include <algorithm>
#include <tuple>

namespace KWin
{

static QString translatedCategory(const QString &category)
{
    static const QHash<QString, QString> categories = {
        {QStringLiteral("Accessibility"), i18nc("Category of Desktop Effects, used as section header", "Accessibility")},
        {QStringLiteral("Appearance"), i18nc("Category of Desktop Effects, used as section header", "Appearance")},
        {QStringLiteral("Focus"), i18nc("Category of Desktop Effects, used as section header", "Focus")},
        {QStringLiteral("Show Desktop Animation"), i18nc("Category of Desktop Effects, used as section header", "Peek at Desktop Animation")},
        {QStringLiteral("Tools"), i18nc("Category of Desktop Effects, used as section header", "Tools")},
        {QStringLiteral("Virtual Desktop Switching Animation"), i18nc("Category of Desktop Effects, used as section header", "Virtual Desktop Switching Animation")},
        {QStringLiteral("Window Management"), i18nc("Category of Desktop Effects, used as section header", "Window Management")},
        {QStringLiteral("Window Open/Close Animation"), i18nc("Category of Desktop Effects, used as section header", "Window Open/Close Animation")},
    };
    return categories.value(category, category);
}

// What the files of the system say about an entry, for all users: yes, no or -1 for nothing
static int whatSystemSays(KConfigGroup config, const QString &key)
{
    if (!config.hasDefault(key)) {
        return -1;
    }
    config.config()->setReadDefaults(true);
    const bool enabled = config.readEntry(key, false);
    config.config()->setReadDefaults(false);
    return enabled;
}

static QString enabledKey(const QString &effect)
{
    return effect + QLatin1StringView("Enabled");
}

EffectsModel::EffectsModel(QObject *parent)
    : QAbstractItemModel(parent)
    , m_states(Facet::facet_effectspage_new())
    , m_config(KSharedConfig::openConfig("kwinrc"))
{
}

EffectsModel::~EffectsModel() = default;

void EffectsModel::Free::operator()(Facet::Effects *effects) const
{
    Facet::facet_effectspage_free(effects);
}

QHash<int, QByteArray> EffectsModel::roleNames() const
{
    QHash<int, QByteArray> roleNames;
    const auto roles = QMetaEnum::fromType<AdditionalRoles>();
    for (int i = 0; i < roles.keyCount(); ++i) {
        roleNames[roles.value(i)] = roles.key(i);
    }
    roleNames.remove(InternalRole);
    return roleNames;
}

QModelIndex EffectsModel::index(int row, int column, const QModelIndex &parent) const
{
    if (parent.isValid() || column > 0 || column < 0 || row < 0 || row >= m_effects.count()) {
        return {};
    }

    return createIndex(row, column);
}

QModelIndex EffectsModel::parent(const QModelIndex &child) const
{
    return {};
}

int EffectsModel::columnCount(const QModelIndex &parent) const
{
    return 1;
}

int EffectsModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid()) {
        return 0;
    }
    return m_effects.count();
}

QVariant EffectsModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_effects.count()) {
        return {};
    }

    const EffectData &effect = m_effects.at(index.row());
    switch (role) {
    case Qt::DisplayRole:
    case NameRole:
        return effect.name;
    case DescriptionRole:
        return effect.description;
    case AuthorNameRole:
        return effect.authorName;
    case AuthorEmailRole:
        return effect.authorEmail;
    case LicenseRole:
        return effect.license;
    case VersionRole:
        return effect.version;
    case CategoryRole:
        return effect.category;
    case ServiceNameRole:
        return effect.serviceName;
    case IconNameRole:
        return effect.iconName;
    case StatusRole:
        return Facet::facet_effectspage_status(m_states.get(), index.row());
    case WebsiteRole:
        return effect.website;
    case SupportedRole:
        return effect.supported;
    case ExclusiveRole:
        return effect.exclusiveGroup;
    case InternalRole:
        return effect.internal;
    case ConfigurableRole:
        return !effect.configModule.isEmpty();
    case EnabledByDefaultRole:
        return effect.enabledByDefault;
    case EnabledByDefaultFunctionRole:
        return effect.enabledByDefaultFunction;
    case ConfigModuleRole:
        return effect.configModule;
    default:
        return {};
    }
}

bool EffectsModel::setData(const QModelIndex &index, const QVariant &value, int role)
{
    if (!index.isValid() || role != StatusRole) {
        return QAbstractItemModel::setData(index, value, role);
    }

    Facet::facet_effectspage_set(m_states.get(), index.row(), value.toInt());
    Q_EMIT dataChanged(index, index);
    for (ptrdiff_t other = -1; (other = Facet::facet_effectspage_rival(m_states.get(), index.row(), other + 1)) >= 0;) {
        Q_EMIT dataChanged(this->index(other, 0), this->index(other, 0));
    }
    return true;
}

// What all kinds of effects say about themselves in the same way
EffectsModel::EffectData EffectsModel::read(const KPluginMetaData &metaData)
{
    const QJsonObject own = metaData.rawData().value("org.kde.kwin.effect").toObject();
    return EffectData{
        .name = metaData.name(),
        .description = metaData.description(),
        .license = metaData.license(),
        .version = metaData.version(),
        .untranslatedCategory = metaData.category(),
        .category = translatedCategory(metaData.category()),
        .serviceName = metaData.pluginId(),
        .iconName = metaData.iconName(),
        .enabledByDefault = metaData.isEnabledByDefault(),
        .enabledByDefaultFunction = own.value("enabledByDefaultMethod").toBool(),
        .website = QUrl(metaData.website()),
        .exclusiveGroup = own.value("exclusiveGroup").toString(),
        .configModule = metaData.value(QStringLiteral("X-KDE-ConfigModule")),
    };
}

void EffectsModel::store(const EffectData &effect)
{
    if (shouldStore(effect)) {
        m_pendingEffects << effect;
    }
}

void EffectsModel::loadBuiltInEffects()
{
    const QString rootDirectory = QStandardPaths::locate(QStandardPaths::GenericDataLocation,
                                                         QStringLiteral("kwin/builtin-effects"),
                                                         QStandardPaths::LocateDirectory);

    const QStringList nameFilters{QStringLiteral("*.json")};
    QDirIterator it(rootDirectory, nameFilters, QDir::Files);
    while (it.hasNext()) {
        it.next();

        const KPluginMetaData metaData = KPluginMetaData::fromJsonFile(it.filePath());
        if (!metaData.isValid()) {
            continue;
        }

        EffectData effect = read(metaData);
        effect.authorName = i18n("KWin development team");
        effect.internal = metaData.rawData().value("org.kde.kwin.effect").toObject().value("internal").toBool();
        store(effect);
    }
}

void EffectsModel::loadJavascriptEffects()
{
    const auto plugins = KPackage::PackageLoader::self()->listPackages(QStringLiteral("KWin/Effect"), QStringLiteral("kwin/effects"));
    for (const KPluginMetaData &plugin : plugins) {
        EffectData effect = read(plugin);
        if (const auto authors = plugin.authors(); !authors.isEmpty()) {
            effect.authorName = authors.first().name();
            effect.authorEmail = authors.first().emailAddress();
        }
        effect.enabledByDefaultFunction = false;
        effect.exclusiveGroup = plugin.value(QStringLiteral("X-KWin-Exclusive-Category"));
        effect.internal = plugin.value(QStringLiteral("X-KWin-Internal"), false);

        // One that is for all scripts needs something to show.
        if (effect.configModule == QLatin1StringView("kcm_kwin4_genericscripted")) {
            const QString contents = QLatin1StringView("kwin/effects/") + plugin.pluginId() + QLatin1StringView("/contents/");
            const auto exists = [&contents](QLatin1StringView file) {
                return QFileInfo::exists(QStandardPaths::locate(QStandardPaths::GenericDataLocation, contents + file));
            };
            if (exists(QLatin1StringView("config/main.xml")) && exists(QLatin1StringView("ui/config.ui"))) {
                effect.configArgs = QVariantList{plugin.pluginId(), QStringLiteral("KWin/Effect")};
            } else {
                effect.configModule.clear();
            }
        }
        store(effect);
    }
}

void EffectsModel::loadPluginEffects()
{
    const auto pluginEffects = KPluginMetaData::findPlugins(QStringLiteral("kwin/effects/plugins"));
    for (const KPluginMetaData &pluginEffect : pluginEffects) {
        if (!pluginEffect.isValid()) {
            continue;
        }
        EffectData effect = read(pluginEffect);
        QStringList names, emails;
        for (const KAboutPerson &author : pluginEffect.authors()) {
            names << author.name();
            emails << author.emailAddress();
        }
        effect.authorName = names.join(QLatin1StringView(", "));
        effect.authorEmail = emails.join(QLatin1StringView(", "));
        store(effect);
    }
}

void EffectsModel::load(LoadOptions options)
{
    m_pendingEffects.clear();
    loadBuiltInEffects();
    loadJavascriptEffects();
    loadPluginEffects();

    std::sort(m_pendingEffects.begin(), m_pendingEffects.end(), [](const EffectData &a, const EffectData &b) {
        return std::tie(a.category, a.exclusiveGroup, a.name) < std::tie(b.category, b.exclusiveGroup, b.name);
    });

    const KConfigGroup kwinConfig(m_config, QStringLiteral("Plugins"));
    m_pendingStates.reset(Facet::facet_effectspage_new());
    for (const EffectData &effect : std::as_const(m_pendingEffects)) {
        const QString key = enabledKey(effect.serviceName);
        const int entry = kwinConfig.hasKey(key) ? kwinConfig.readEntry(key, effect.enabledByDefault) : -1;
        Facet::facet_effectspage_add(m_pendingStates.get(), effect.serviceName, effect.exclusiveGroup, effect.enabledByDefault, effect.enabledByDefaultFunction, entry);
    }

    auto commit = [this, options] {
        if (options == LoadOptions::KeepDirty) {
            Facet::facet_effectspage_keep(m_pendingStates.get(), m_states.get());
        }

        beginResetModel();
        m_effects = std::exchange(m_pendingEffects, {});
        m_states = std::exchange(m_pendingStates, States(Facet::facet_effectspage_new()));
        endResetModel();

        Q_EMIT loaded();
    };

    OrgKdeKwinEffectsInterface interface(QStringLiteral("org.kde.KWin"),
                                         QStringLiteral("/Effects"),
                                         QDBusConnection::sessionBus());

    if (interface.isValid()) {
        QStringList effectNames;
        effectNames.reserve(m_pendingEffects.count());
        for (const EffectData &data : std::as_const(m_pendingEffects)) {
            effectNames.append(data.serviceName);
        }

        const int serial = ++m_lastSerial;

        QDBusPendingCallWatcher *watcher = new QDBusPendingCallWatcher(interface.areEffectsSupported(effectNames), this);
        connect(watcher, &QDBusPendingCallWatcher::finished, this, [=, this](QDBusPendingCallWatcher *self) {
            self->deleteLater();

            if (m_lastSerial != serial) {
                return;
            }

            const QDBusPendingReply<QList<bool>> reply = *self;
            if (reply.isError()) {
                commit();
                return;
            }

            const QList<bool> supportedValues = reply.value();
            if (supportedValues.count() != effectNames.count()) {
                return;
            }

            for (int i = 0; i < effectNames.size(); ++i) {
                const auto it = std::ranges::find(m_pendingEffects, effectNames.at(i), &EffectData::serviceName);
                if (it != m_pendingEffects.end()) {
                    it->supported = supportedValues.at(i);
                }
            }

            commit();
        });
    } else {
        commit();
    }
}

void EffectsModel::setExcludeExclusiveGroups(const QStringList &exclusiveGroups)
{
    m_excludeExclusiveGroups = exclusiveGroups;
}

void EffectsModel::setExcludeEffects(const QStringList &effects)
{
    m_excludeEffects = effects;
}

void EffectsModel::updateEffectStatus(const QModelIndex &rowIndex, Status effectState)
{
    setData(rowIndex, static_cast<int>(effectState), StatusRole);
}

void EffectsModel::save()
{
    KConfigGroup kwinConfig(m_config, QStringLiteral("Plugins"));

    for (int row = 0; row < rowCount(); ++row) {
        const QString key = enabledKey(m_effects.at(row).serviceName);
        const int entry = Facet::facet_effectspage_save(m_states.get(), row, whatSystemSays(kwinConfig, key));
        if (entry >= 0) {
            kwinConfig.writeEntry(key, bool(entry), KConfig::Notify);
        } else if (entry == -1) {
            kwinConfig.revertToDefault(key, KConfig::Notify);
        }
    }

    kwinConfig.sync();
}

int EffectsModel::systemWide(int row) const
{
    return whatSystemSays(KConfigGroup(m_config, QStringLiteral("Plugins")), enabledKey(m_effects.value(row).serviceName));
}

void EffectsModel::defaults(const QModelIndex &index)
{
    const int status = Facet::facet_effectspage_fallback(m_states.get(), index.row(), systemWide(index.row()));
    if (status >= 0) {
        setData(index, status, StatusRole);
    }
}

void EffectsModel::defaults()
{
    for (int row = 0; row < rowCount(); ++row) {
        defaults(index(row, 0));
    }
}

bool EffectsModel::isDefaults(const QModelIndex &index) const
{
    return Facet::facet_effectspage_is_default(m_states.get(), index.row(), systemWide(index.row()));
}

bool EffectsModel::isDefaults() const
{
    for (int row = 0; row < rowCount(); ++row) {
        if (!isDefaults(index(row, 0))) {
            return false;
        }
    }
    return true;
}

bool EffectsModel::needsSave() const
{
    return Facet::facet_effectspage_needs_save(m_states.get());
}

QModelIndex EffectsModel::findByPluginId(const QString &pluginId) const
{
    return index(std::ranges::find(m_effects, pluginId, &EffectData::serviceName) - m_effects.begin(), 0);
}

// Opens a window that belongs to the one that the page is in.
static void open(QDialog *dialog, QQuickItem *context)
{
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    if (context && context->window()) {
        dialog->winId(); // so it creates windowHandle
        dialog->windowHandle()->setTransientParent(QQuickRenderControl::renderWindowFor(context->window()));
        dialog->setWindowModality(Qt::WindowModal);
    }
    dialog->open();
}

void EffectsModel::requestConfigure(const QModelIndex &index, QQuickItem *context)
{
    if (!index.isValid()) {
        return;
    }

    const EffectData &effect = m_effects.at(index.row());
    Q_ASSERT(!effect.configModule.isEmpty());

    KCMultiDialog *dialog = new KCMultiDialog();
    dialog->addModule(KPluginMetaData(QStringLiteral("kwin/effects/configs/") + effect.configModule), effect.configArgs);
    open(dialog, context);
}

void EffectsModel::requestAbout(const QModelIndex &index, QQuickItem *context)
{
    if (!index.isValid()) {
        return;
    }

    const EffectData &effect = m_effects.at(index.row());
    KAboutData aboutData(effect.name, effect.name, effect.version, effect.description, KAboutLicense::byKeyword(effect.license).key(), QString(), QString(), effect.website.toString().toLatin1());
    aboutData.setProgramLogo(effect.iconName);

    const QStringList authors = effect.authorName.split(',');
    const QStringList emails = effect.authorEmail.split(',');

    if (authors.count() == emails.count()) {
        int i = 0;
        for (const QString &author : authors) {
            if (!author.isEmpty()) {
                aboutData.addAuthor(i18n(author.toUtf8()), QString(), emails[i]);
            }
            i++;
        }
    }

    open(new KAboutApplicationDialog(aboutData), context);
}

bool EffectsModel::shouldStore(const EffectData &data) const
{
    return !data.internal && !m_excludeExclusiveGroups.contains(data.exclusiveGroup) && !m_excludeEffects.contains(data.serviceName)
        && !std::ranges::contains(m_pendingEffects, data.serviceName, &EffectData::serviceName);
}

}

#include "moc_effectsmodel.cpp"
