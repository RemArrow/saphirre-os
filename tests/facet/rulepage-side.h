// The page for window rules in one of the two namespaces, see pages.sh, and somebody who uses it.
#include "facet/rules.h"
#include "rulepage.h"

namespace KWin
{

static QString shown(const QVariant &value)
{
    QString text;
    QDebug(&text).nospace() << value;
    return text;
}

struct Page
{
    KCMKWinRules page{nullptr, KPluginMetaData(), {}};
    RuleBookModel *book = page.m_ruleBookModel;
    RulesModel *rules = page.m_rulesModel;
    QStringList log;
    QString folder;

    explicit Page(const QString &folder)
        : folder(folder)
    {
        QObject::connect(rules, &RulesModel::descriptionChanged, &page, [this] { log << "description"; });
        QObject::connect(rules, &RulesModel::warningMessagesChanged, &page, [this] { log << "warnings"; });
        QObject::connect(rules, &RulesModel::modelReset, &page, [this] { log << "reset"; });
        QObject::connect(rules, &RulesModel::showErrorMessage, &page, [this](const QString &title, const QString &text) { log << title + text; });
        QObject::connect(rules, &RulesModel::dataChanged, &page, [this](const QModelIndex &from, const QModelIndex &to, const QList<int> &roles) {
            log << QStringLiteral("changed %1 %2 %3").arg(from.row()).arg(to.row()).arg(roles.value(0));
        });
    }

    void list(const QVariant &model)
    {
        if (const auto options = model.value<OptionsModel *>()) {
            for (int row = 0; row < options->rowCount(); ++row) {
                const auto get = [&](int role) { return options->data(options->index(row), role); };
                log << QStringLiteral("  %1 %2 %3 %4 %5 %6").arg(shown(get(OptionsModel::ValueRole)), get(Qt::DisplayRole).toString(), get(Qt::ToolTipRole).toString(), get(OptionsModel::IconNameRole).toString()).arg(get(OptionsModel::OptionTypeRole).toInt()).arg(get(OptionsModel::BitMaskRole).toUInt());
            }
            log << QStringLiteral("  %1 %2").arg(options->allOptionsMask()).arg(options->useFlags());
        }
    }

    // What never changes about the properties
    void words()
    {
        for (int row = 0; row < rules->rowCount(); ++row) {
            const auto get = [&](int role) { return rules->data(rules->index(row), role); };
            log << QStringList{get(RulesModel::KeyRole).toString(), get(RulesModel::NameRole).toString(), get(RulesModel::SectionRole).toString(), get(RulesModel::IconNameRole).toString(),
                               get(RulesModel::DescriptionRole).toString(), QString::number(get(RulesModel::DescriptionRole).toString().isNull()), QString::number(get(RulesModel::TypeRole).toInt()),
                               rules->m_ruleList[row]->policyKey(), QString::number(rules->m_ruleList[row]->policyType())}.join(" | ");
            list(get(RulesModel::PolicyModelRole)), list(get(RulesModel::OptionsModelRole));
        }
    }

    void state()
    {
        log << QStringLiteral("editing %1, save %2").arg(page.editIndex()).arg(page.needsSave());
        for (int row = 0; row < book->rowCount(); ++row) {
            log << QStringLiteral("rule %1 %2").arg(book->descriptionAt(row)).arg(book->data(book->index(row), RuleBookModel::EnabledRole).toBool());
        }
        if (page.editIndex() < 0) {
            return;
        }
        log << rules->description() << rules->warningMessages();
        for (int row = 0; row < rules->rowCount(); ++row) {
            const auto get = [&](int role) { return rules->data(rules->index(row), role); };
            const auto options = get(RulesModel::OptionsModelRole).value<OptionsModel *>();
            log << QStringLiteral("%1 %2 %3 %4 %5 %6 %7").arg(get(RulesModel::KeyRole).toString()).arg(get(RulesModel::EnabledRole).toBool()).arg(get(RulesModel::SelectableRole).toBool()).arg(shown(get(RulesModel::ValueRole))).arg(get(RulesModel::PolicyRole).toInt()).arg(shown(get(RulesModel::SuggestedValueRole))).arg(options && get(RulesModel::TypeRole).toInt() == RuleItem::Option ? options->selectedIndex() : 0);
        }
    }

    // Entries that the page doesn't know are looked at in judge().
    void file(const QString &path)
    {
        QFile file(path);
        const QString text = file.open(QIODevice::ReadOnly) ? QString::fromUtf8(file.readAll()) : QStringLiteral("(no file)");
        for (const QString &line : text.split('\n')) {
            if (!line.startsWith(QLatin1StringView("later"))) {
                log << line;
            }
        }
    }

    void value(const Step &step)
    {
        const QModelIndex index = rules->index(step.a % rules->rowCount());
        const auto options = rules->data(index, RulesModel::OptionsModelRole).value<OptionsModel *>();
        const auto option = [&](uint number) { return options->data(options->index(number % options->rowCount()), OptionsModel::ValueRole); };
        QVariant value;
        switch (rules->data(index, RulesModel::TypeRole).toInt()) {
        case RuleItem::Boolean:
            value = bool(step.b & 1);
            break;
        case RuleItem::Integer:
            value = int(step.b % 9) - 2;
            break;
        case RuleItem::Option:
            if (options->rowCount() == 0) {
                return;
            }
            value = option(step.b);
            break;
        case RuleItem::NetTypes:
            value = step.b % 8 ? step.c & options->allOptionsMask() : step.b % 16 ? 0 : options->allOptionsMask();
            break;
        case RuleItem::Percentage:
            value = int(step.b % 101);
            break;
        case RuleItem::Point:
            value = QPoint(int(step.b % 4000) - 500, int(step.c % 3000) - 500);
            break;
        case RuleItem::Size:
            value = QSize(step.b % 4000, step.c % 3000);
            break;
        case RuleItem::OptionList:
            value = QStringList{option(step.b).toString(), option(step.c).toString()}.mid(0, step.c % 3);
            break;
        default:
            value = step.text;
        }
        log << QString::number(rules->setData(index, value, RulesModel::ValueRole));
    }

    void step(const Step &step, int number)
    {
        const int rows = book->rowCount();
        const int rule = int(step.a % (rows + 2)) - (step.a % 7 == 0);
        const bool editing = page.editIndex() >= 0;
        const QModelIndex property = rules->index(step.a % rules->rowCount());
        log << QStringLiteral("# %1: %2, rule %3").arg(number).arg(int(step.deed)).arg(rule);
        switch (step.deed) {
        case Deed::Load:
            page.load();
            break;
        case Deed::Save:
            page.save();
            file(folder + "/kwinrulesrc");
            break;
        case Deed::Edit:
            page.editRule(rule);
            break;
        case Deed::Create:
            page.createRule();
            break;
        case Deed::Remove:
            page.removeRule(rule);
            break;
        case Deed::Move:
            page.moveRule(rule, int(step.b % (rows + 2)) - 1);
            break;
        case Deed::Duplicate:
            page.duplicateRule(rule);
            break;
        case Deed::Rename:
            page.setRuleDescription(rule, step.text);
            break;
        case Deed::Toggle:
            log << QString::number(book->setData(book->index(rule), bool(step.b & 1), RuleBookModel::EnabledRole));
            break;
        case Deed::Point:
            rules->setSuggestedProperties(step.window);
            break;
        case Deed::Configure:
            page.m_winProperties = step.window, page.m_wholeApp = step.a & 1;
            page.createRuleFromProperties();
            break;
        case Deed::Accept:
            if (const QVariant suggested = rules->data(property, RulesModel::SuggestedValueRole); editing && suggested.isValid()) {
                rules->setData(property, suggested, RulesModel::ValueRole);
            }
            break;
        case Deed::SetValue:
            if (editing) {
                value(step);
            }
            break;
        case Deed::SetPolicy:
            if (const auto policies = rules->data(property, RulesModel::PolicyModelRole).value<OptionsModel *>(); editing && policies->rowCount()) {
                rules->setData(property, policies->data(policies->index(step.b % policies->rowCount()), OptionsModel::ValueRole), RulesModel::PolicyRole);
            }
            break;
        case Deed::SetEnabled:
            if (editing) {
                rules->setData(property, bool(step.b & 1), RulesModel::EnabledRole);
            }
            break;
        case Deed::Export: {
            QList<int> which;
            QSet<QString> names{QString()};
            for (int row = -1; row < rows + 2; ++row) {
                // Rules without a name or with that of another one are for judge().
                const QString name = row >= 0 && row < rows ? book->descriptionAt(row) : QString::number(row);
                if (step.a >> (row + 1) & 1 && !names.contains(name)) {
                    which << row, names << name;
                }
            }
            const QString path = folder + QStringLiteral("/export-%1").arg(number);
            page.exportToFile(QUrl::fromLocalFile(path), which);
            file(path);
            break;
        }
        case Deed::Import: {
            QFile file(folder + QStringLiteral("/import-%1").arg(number));
            (void)file.open(QIODevice::WriteOnly);
            file.write(step.text.toUtf8());
            file.close();
            page.importFromFile(QUrl::fromLocalFile(file.fileName()));
            break;
        }
        case Deed::Count:
            break;
        }
        state();
    }
};

QStringList use(const QString &folder, const Script &script, bool words)
{
    Page page(folder);
    if (words) {
        page.words();
    }
    for (int i = 0; i < script.size(); ++i) {
        page.step(script[i], i);
    }
    return page.log;
}

// A group inside of another one has both names.
using Entries = QMap<QString, QMap<QString, QString>>;
static void collect(Entries &entries, const QString &name, const KConfigGroup &group)
{
    entries[name] = group.entryMap();
    for (const QString &inside : group.groupList()) {
        collect(entries, name + "][" + inside, group.group(inside));
    }
}
static Entries entries(const QString &path)
{
    const KConfig config(path, KConfig::SimpleConfig);
    Entries entries;
    for (const QString &group : config.groupList()) {
        collect(entries, group, config.group(group));
    }
    return entries;
}
static int rules(const Entries &entries)
{
    const QStringList groups = entries.keys();
    return std::ranges::count_if(groups, [](const QString &group) { return !group.contains("][") && group != "General" && group != "$Version" && group != "Feature"; });
}
static QStringList later(const Entries &entries)
{
    QStringList values;
    for (const auto &group : entries) {
        if (group.contains("later")) {
            values << group.value("later");
        }
    }
    values.sort();
    return values;
}

// How often the page says something else than what the window manager makes of a rule, and what gets lost that
// somebody has written into the file.
QPair<int, QStringList> judge(const QString &folder)
{
    int wrong = 0;
    QStringList lost;
    const auto check = [&lost](bool fine, const QString &what) {
        if (!fine) {
            lost << what;
        }
    };
    const QString path = folder + "/kwinrulesrc";
    const Entries before = entries(path);
    const QUrl exported = QUrl::fromLocalFile(folder + "/export");
    int count = 0;
    {
        Page page(folder);
        page.page.load();
        count = page.book->rowCount();
        check(count == rules(before), QStringLiteral("%1 rules shown of %2").arg(count).arg(rules(before)));
        QMap<QString, QStringList> touched;
        QList<int> all;
        for (int row = 0; row < count; ++row) {
            page.page.editRule(row), all << row;
            RuleSettings *settings = page.rules->settings();
            std::array<int, 33> strengths;
            for (int i = 0; i < 33; ++i) {
                strengths[i] = settings->findItem(theSubjects[i] + "rule")->property().toInt();
            }
            Facet::facet_rule_tidy(strengths.data(), false, false);
            for (int i = 0; i < 33; ++i) {
                const RuleItem *item = page.rules->ruleItem(theSubjects[i]);
                wrong += (item->isEnabled() ? item->policy() : 0) != strengths[i];
                wrong += item->isEnabled() && item->type() == RuleItem::Option && item->value() != settings->findItem(theSubjects[i])->property();
            }
            const RuleItem *types = page.rules->ruleItem("types");
            wrong += types->value().toUInt() != settings->types();
            // Change something else about what the page doesn't know.
            QStringList &keys = touched[settings->currentGroup()];
            keys << "Description" << "description" << "noborder" << "noborderrule" << "above" << "aboverule" << "decorationpolicy" << "decorationpolicyrule";
            for (const RuleItem *item : std::as_const(page.rules->m_ruleList)) {
                if (item->isEnabled() && item->type() == RuleItem::Option) {
                    page.rules->setData(page.rules->indexOf(item->key()), Rules::DontAffect, RulesModel::PolicyRole);
                    keys << item->policyKey();
                }
            }
            page.rules->setData(page.rules->indexOf("above"), true, RulesModel::EnabledRole);
            page.rules->setData(page.rules->indexOf("types"), types->value().toUInt() & types->options().value<OptionsModel *>()->allOptionsMask(), RulesModel::ValueRole);
        }
        page.page.exportToFile(exported, all);
        page.page.save();
        const Entries after = entries(path);
        for (auto group = before.begin(); group != before.end(); ++group) {
            for (auto entry = group->begin(); group.key() != "General" && entry != group->end(); ++entry) {
                check(touched[group.key()].contains(entry.key()) || after[group.key()].value(entry.key()) == entry.value(), QStringLiteral("%1 %2: %3 is now %4").arg(group.key(), entry.key(), entry.value(), after[group.key()].value(entry.key())));
            }
        }
        // Then pick another kind of window next to those that the page doesn't offer.
        QMap<QString, uint> kinds;
        for (int row = 0; row < count; ++row) {
            page.page.editRule(row);
            const QString group = page.rules->settings()->currentGroup();
            const uint offered = page.rules->ruleItem("types")->options().value<OptionsModel *>()->allOptionsMask(), was = before[group].value("types").toUInt(), picked = (was ^ 1) & offered;
            if (was != UINT_MAX && was & ~offered && picked != offered) {
                page.rules->setData(page.rules->indexOf("types"), picked, RulesModel::ValueRole);
                kinds[group] = was ^ 1;
            }
        }
        page.page.save();
        const Entries last = entries(path);
        for (auto kind = kinds.begin(); kind != kinds.end(); ++kind) {
            check(last[kind.key()].value("types").toUInt() == *kind, QStringLiteral("%1 kinds %2, not %3").arg(kind.key(), last[kind.key()].value("types")).arg(*kind));
        }
    }
    const QStringList all = later(before);
    const Entries out = entries(exported.toLocalFile());
    check(rules(out) == count && later(out) == all, QStringLiteral("%1 rules exported of %2, groups %3").arg(rules(out)).arg(count).arg(out.keys().join(" | ")));
    // Another computer, where there are no rules yet.
    QFile::remove(path);
    Page page(folder);
    page.page.load();
    page.page.importFromFile(exported);
    check(page.book->rowCount() == count, QStringLiteral("%1 rules imported of %2").arg(page.book->rowCount()).arg(count));
    for (int row = 0; row < count; ++row) {
        page.page.duplicateRule(2 * row);
    }
    page.page.save();
    check(later(entries(path)) == [&] { QStringList twice = all + all; twice.sort(); return twice; }(), "copies: " + later(entries(path)).join(' ') + " of " + all.join(' '));
    return {wrong, lost};
}

// Which rules the page finds for windows
QStringList found(const QString &folder, const QList<QVariantMap> &windows)
{
    Page page(folder);
    page.page.load();
    QStringList rows;
    for (const QVariantMap &window : windows) {
        for (const bool whole : {false, true}) {
            rows << QStringLiteral("rule %1").arg(page.page.findRuleWithProperties(window, whole).row());
        }
    }
    return rows;
}

// To see how long things take
struct Clock
{
    Page page;
    explicit Clock(const QString &folder)
        : page(folder)
    {
        page.page.load();
    }
};
Clock *clock(const QString &folder) { return new Clock(folder); }
void open(Clock *clock, int rule)
{
    clock->page.page.editRule(rule % clock->page.book->rowCount());
    clock->page.log.clear();
}
void find(Clock *clock, const QVariantMap &window) { (void)clock->page.page.findRuleWithProperties(window, false); }
void warn(Clock *clock) { (void)clock->page.rules->warningMessages(); }

}
