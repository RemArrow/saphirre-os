// The models of effects in one of the two namespaces, see pages.sh, and somebody who uses them.
#include "effectpage.h"
#include "pages-read.h"

namespace KWin
{

struct Page
{
    EffectsModel model;
    AnimationsModel animations;
    QStringList log;
    QString file;

    explicit Page(const QString &file)
        : file(file)
    {
        // As the page for effects does it
        model.setExcludeExclusiveGroups({"maximize"});
        model.setExcludeEffects({"builtin3", "script2"});
        for (EffectsModel *one : {&model, static_cast<EffectsModel *>(&animations)}) {
            const QString who = one == &model ? "" : "animations ";
            QObject::connect(one, &EffectsModel::loaded, one, [this, who] { log << who + "loaded"; });
            QObject::connect(one, &QAbstractItemModel::modelReset, one, [this, who] { log << who + "reset"; });
            // Whoever listens sees the others of a group go off one after the other.
            QObject::connect(one, &QAbstractItemModel::dataChanged, one, [this, who, one](const QModelIndex &from, const QModelIndex &to) { log << who + QStringLiteral("changed %1 %2, now %3").arg(from.row()).arg(to.row()).arg(statuses(*one)); });
        }
        QObject::connect(&animations, &AnimationsModel::animationEnabledChanged, &model, [this] { log << "animation enabled"; });
        QObject::connect(&animations, &AnimationsModel::animationIndexChanged, &model, [this] { log << "animation index"; });
        QObject::connect(&animations, &AnimationsModel::currentConfigurableChanged, &model, [this] { log << "animation configurable"; });
    }

    static QString statuses(const EffectsModel &model)
    {
        QString text;
        for (int row = 0; row < model.rowCount(); ++row) {
            text += model.data(model.index(row, 0), EffectsModel::StatusRole).toString();
        }
        return text;
    }

    void words()
    {
        for (EffectsModel *one : {&model, static_cast<EffectsModel *>(&animations)}) {
            QList<int> roles = one->roleNames().keys();
            std::ranges::sort(roles);
            for (int row = 0; row < one->rowCount(); ++row) {
                QStringList line;
                for (int role : roles + QList<int>{EffectsModel::InternalRole, Qt::DisplayRole, Qt::DecorationRole}) {
                    line << QString::fromLatin1(one->roleNames().value(role)) + '=' + one->data(one->index(row, 0), role).toString();
                }
                log << "  " + line.join(" | ");
                log << "  arguments " + QDebug::toString(one->m_effects.at(row).configArgs);
            }
        }
    }

    void state()
    {
        QString defaults;
        for (int row = 0; row < model.rowCount(); ++row) {
            defaults += QString::number(model.isDefaults(model.index(row, 0)));
        }
        log << QStringLiteral("%1 defaults %2 %3, save %4").arg(statuses(model), defaults).arg(model.isDefaults()).arg(model.needsSave());
        log << QStringLiteral("animations %1: %2 %3, %4, defaults %5 %6 %7, save %8").arg(statuses(animations)).arg(animations.animationEnabled()).arg(animations.animationIndex()).arg(animations.currentConfigurable()).arg(animations.defaultAnimationEnabled()).arg(animations.defaultAnimationIndex()).arg(animations.isDefaults()).arg(animations.needsSave());
        log << OrgKdeKwinEffectsInterface::asked;
        OrgKdeKwinEffectsInterface::asked.clear();
    }

    void about(int row)
    {
        model.requestAbout(model.index(row, 0), nullptr);
        for (QWidget *window : QApplication::topLevelWidgets()) {
            if (auto dialog = qobject_cast<QDialog *>(window)) {
                QStringList texts{dialog->windowTitle(), QString::number(dialog->testAttribute(Qt::WA_DeleteOnClose))};
                for (const QLabel *label : dialog->findChildren<QLabel *>()) {
                    texts << label->text();
                }
                log << "about " + texts.join(" | ");
                delete dialog;
            }
        }
    }

    void step(const Step &step)
    {
        log << QStringLiteral("# %1 %2 %3 %4").arg(int(step.deed)).arg(step.a).arg(step.b).arg(step.bus);
        OrgKdeKwinEffectsInterface::bus = step.bus;
        const QModelIndex row = model.index(step.a % std::max(1, model.rowCount()), 0);
        switch (step.deed) {
        case Deed::Set:
            log << QString::number(model.setData(row, step.b % 16 == 0 ? step.b : step.b % 3, step.b % 7 ? int(EffectsModel::StatusRole) : int(EffectsModel::NameRole)));
            break;
        case Deed::Default:
            if (row.isValid()) {
                model.defaults(row);
            }
            break;
        case Deed::Defaults:
            model.defaults();
            break;
        case Deed::Save:
            model.save();
            log << read(file);
            break;
        case Deed::Load:
        case Deed::Again:
            model.load(step.deed == Deed::Load ? EffectsModel::LoadOptions::None : EffectsModel::LoadOptions::KeepDirty);
            if (step.b % 5 == 0) {
                model.load(); // before the answer to the first is there
            }
            QCoreApplication::processEvents();
            words();
            break;
        case Deed::Files:
            install(step.a);
            break;
        case Deed::Settings: {
            QFile to(file);
            if (to.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
                to.write(step.text);
            }
            to.close();
            model.m_config->reparseConfiguration();
            break;
        }
        case Deed::About:
            if (step.b % 4 == 0) {
                about(step.a % std::max(1, model.rowCount()));
            }
            log << QString::number(model.findByPluginId(QStringLiteral("builtin%1").arg(step.a % 8)).row());
            break;
        case Deed::Animation:
            animations.setAnimationEnabled(true);
            animations.setAnimationIndex(step.a % (animations.rowCount() + 1));
            break;
        case Deed::NoAnimation:
            animations.setAnimationEnabled(false);
            break;
        case Deed::AnimationDefaults:
            animations.defaults();
            break;
        case Deed::AnimationSave:
            animations.save();
            log << read(file);
            break;
        case Deed::AnimationLoad:
            animations.load();
            QCoreApplication::processEvents();
            break;
        case Deed::Count:
            break;
        }
        state();
    }
};

QStringList use(const QString &file, const Script &script)
{
    Page page(file);
    for (const Step &step : script) {
        page.step(step);
    }
    return page.log;
}

// Turns one effect after the other on.
void quick(const QString &file, int count)
{
    static Page page(file);
    if (page.model.rowCount() == 0) {
        OrgKdeKwinEffectsInterface::bus = OrgKdeKwinEffectsInterface::Nobody;
        page.model.load();
    }
    page.model.blockSignals(true);
    for (int i = 0; i < count; ++i) {
        page.model.setData(page.model.index(i % page.model.rowCount(), 0), 2, EffectsModel::StatusRole);
    }
}

}
