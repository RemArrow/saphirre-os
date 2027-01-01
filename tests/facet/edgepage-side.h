// A page for the edges of the screen in one of the two namespaces, see pages.sh, and somebody who uses it.
#include "edgepage.h"
#include "pages-read.h"

namespace KWin
{

struct Page
{
    KWinScreenEdgesConfig page{nullptr, KPluginMetaData()};
    Monitor *monitor = page.m_form->monitor();
    QStringList log;
    QString file;

    explicit Page(const QString &file)
        : file(file)
    {
        QObject::connect(&page, &KCModule::needsSaveChanged, &page, [this] { log << "save changed"; });
        QObject::connect(&page, &KCModule::representsDefaultsChanged, &page, [this] { log << "defaults changed"; });
        // The page connects itself to its menus later.
        QCoreApplication::sendPostedEvents();
    }

    void words()
    {
        for (int edge = 0; edge < 8; ++edge) {
            log << QStringLiteral("edge %1 %2").arg(edge).arg(monitor->edgeHidden(edge));
            for (int item = 0; item < monitor->m_popupActions[edge].size(); ++item) {
                log << monitor->m_popupActions[edge][item]->text() + ' ' + QString::number(monitor->edgeItemEnabled(edge, item));
            }
        }
    }

    void state()
    {
        log << QStringLiteral("save %1, defaults %2").arg(page.needsSave()).arg(page.representsDefaults());
        QString edges;
        for (int edge = 0; edge < 8; ++edge) {
            edges += QStringLiteral("%1 %2 %3 %4, ").arg(monitor->selectedEdgeItem(edge)).arg(monitor->m_items[edge]->toolTip()).arg(monitor->m_items[edge]->active()).arg(monitor->edgeHidden(edge));
        }
        log << edges;
        for (const QSpinBox *box : page.widget()->findChildren<QSpinBox *>()) {
            log << QStringLiteral("%1 %2 %3 %4 %5").arg(box->objectName()).arg(box->value()).arg(box->minimum()).arg(box->isEnabled()).arg(box->property("_kde_highlight_neutral").toBool());
        }
        for (const QCheckBox *box : page.widget()->findChildren<QCheckBox *>()) {
            log << QStringLiteral("%1 %2 %3").arg(box->objectName()).arg(box->isChecked()).arg(box->property("_kde_highlight_neutral").toBool());
        }
    }

    void step(const Step &step, int number)
    {
        log << QStringLiteral("# %1: %2 %3 %4").arg(number).arg(int(step.deed)).arg(step.a).arg(step.b);
        switch (step.deed) {
        case Deed::Load:
            page.load();
            break;
        case Deed::Save:
            page.save();
            log << QString::fromUtf8(read(file));
            break;
        case Deed::Defaults:
            page.defaults();
            break;
        case Deed::Choose:
            if (!monitor->edgeHidden(step.a % 8)) {
                monitor->selectEdgeItem(step.a % 8, step.b % monitor->m_popupActions[0].size());
                Q_EMIT monitor->changed();
            }
            break;
        case Deed::Settings: {
            const auto spins = page.widget()->findChildren<QSpinBox *>();
            const auto checks = page.widget()->findChildren<QCheckBox *>();
            const auto lists = page.widget()->findChildren<QComboBox *>();
            const int all = spins.size() + checks.size() + lists.size(), which = all ? step.a % all : 0;
            if (which < spins.size()) {
                spins[which]->setValue(step.b % 500);
            } else if (which < spins.size() + checks.size()) {
                checks[which - spins.size()]->setChecked(step.b & 1);
            } else if (all) {
                lists[which - spins.size() - checks.size()]->setCurrentIndex(step.b % 3);
            }
            break;
        }
        case Deed::Highlight:
            page.setDefaultsIndicatorsVisible(step.a & 1);
            break;
        case Deed::Count:
            break;
        }
        state();
    }
};

QStringList use(const QString &file, const Script &script, bool words)
{
    Page page(file);
    if (words) {
        page.words();
    }
    for (int i = 0; i < script.size(); ++i) {
        page.step(script[i], i);
    }
    return page.log;
}

// How much is gone from the lists and from what the page doesn't know when somebody only looks at it and saves, and from what
// it doesn't know in the lists when somebody then gives an edge something else.
int judge(const QString &file)
{
    const auto look = [&](bool all) {
        QStringList entries;
        const KConfig config(file, KConfig::SimpleConfig);
        for (const QString &group : config.groupList()) {
            const auto map = config.group(group).entryMap();
            for (auto entry = map.begin(); entry != map.end(); ++entry) {
                const bool list = entry.key().contains("Activate");
                // Among the times, 42 is no edge.
                const bool strange = group != "Windows" && entry.value().contains("42");
                if (all && (list || entry.key() == "later" || entry.value() == "Dance" || strange)) {
                    entries << group + entry.key() + (strange && !list ? QStringLiteral("42") : entry.value());
                }
                for (const QString &edge : list && !all ? entry.value().split(',') : QStringList()) {
                    if (edge.size() > 1) {
                        entries << group + entry.key() + edge;
                    }
                }
            }
        }
        return entries;
    };
    const auto gone = [](const QStringList &before, const QStringList &after) { return std::ranges::count_if(before, [&](const QString &entry) { return !after.contains(entry); }); };
    const QStringList before = look(true), unknown = look(false);
    Page page(file);
    page.page.load();
    page.page.save();
    const QStringList after = look(true);
    for (const int edge : {0, 2}) {
        page.monitor->selectEdgeItem(edge, (page.monitor->selectedEdgeItem(edge) + 1 + before.size()) % page.monitor->m_popupActions[edge].size());
    }
    page.page.save();
    return gone(before, after) + gone(unknown, look(false));
}

struct Clock
{
    Page page;
};
Clock *clock(const QString &file) { return new Clock{Page(file)}; }
void load(Clock *clock) { clock->page.page.load(), clock->page.log.clear(); }

}
