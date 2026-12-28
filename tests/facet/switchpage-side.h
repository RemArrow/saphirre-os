// The two forms of the page for the window switcher in one of the two namespaces, see pages.sh, and somebody who uses them.
#include "pages-read.h"
#include "switchpage.h"

namespace KWin
{

struct Page
{
    TabBox::KWinTabboxData data{nullptr};
    KWinTabBoxConfigForm main{KWinTabBoxConfigForm::TabboxType::Main, data.tabBoxConfig(), data.shortcutConfig()};
    KWinTabBoxConfigForm alternative{KWinTabBoxConfigForm::TabboxType::Alternative, data.tabBoxAlternativeConfig(), data.shortcutConfig()};
    KWinTabBoxConfigForm *forms[2] = {&main, &alternative};
    std::unique_ptr<QStandardItemModel> layouts;
    QStringList log;
    QString file;

    explicit Page(const QString &file)
        : file(file)
    {
        for (int i = 0; i < 2; ++i) {
            QObject::connect(forms[i], &KWinTabBoxConfigForm::configChanged, forms[i], [this, i] { log << QStringLiteral("changed %1").arg(i); });
            QObject::connect(forms[i], &KWinTabBoxConfigForm::effectPreviewClicked, forms[i], [this, i] { log << QStringLiteral("preview %1").arg(i); });
        }
        offer(4);
    }

    void offer(int count)
    {
        auto model = std::make_unique<QStandardItemModel>();
        for (const char *name : {"big_icons", "compact", "thumbnail_grid", "coverswitch"}) {
            if (count-- > 0) {
                auto item = new QStandardItem(QString(name).toUpper());
                item->setData(QString(name), Qt::UserRole);
                item->setData("/somewhere/" + QString(name), KWinTabBoxConfigForm::LayoutPath);
                model->appendRow(item);
            }
        }
        for (KWinTabBoxConfigForm *form : forms) {
            form->setEffectComboModel(model.get());
        }
        layouts = std::move(model);
    }

    static QList<QAbstractButton *> buttons(KWinTabBoxConfigForm *form)
    {
        const auto ui = form->ui;
        return {ui->filterScreens, ui->currentScreen, ui->otherScreens, ui->filterDesktops, ui->currentDesktop, ui->otherDesktops, ui->filterActivities, ui->currentActivity, ui->otherActivities, ui->filterMinimization, ui->visibleWindows, ui->hiddenWindows, ui->oneAppWindow, ui->orderMinimized, ui->showDesktop, ui->kcfg_HighlightWindows, ui->kcfg_ShowTabBox, ui->effectPreviewButton};
    }
    static QList<QComboBox *> lists(KWinTabBoxConfigForm *form) { return {form->ui->switchingModeCombo, form->ui->showScreenCombo, form->ui->effectCombo}; }

    void state()
    {
        for (KWinTabBoxConfigForm *form : forms) {
            QString line;
            const auto add = [&line](const QWidget *widget, const QString &value) { line += QStringLiteral("%1 %2 %3 %4, ").arg(widget->objectName(), value).arg(widget->isEnabledTo(nullptr)).arg(widget->property("_kde_highlight_neutral").toBool()); };
            for (const QAbstractButton *button : buttons(form)) {
                add(button, QString::number(button->isChecked()));
            }
            for (const QComboBox *list : lists(form)) {
                add(list, QString::number(list->currentIndex()));
            }
            for (const KKeySequenceWidget *keys : form->findChildren<KKeySequenceWidget *>()) {
                add(keys, keys->keySequence().toString() + ' ' + keys->property("shortcutAction").toString());
            }
            log << line;
            log << form->effectComboCurrentData().toString() + ' ' + form->effectComboCurrentData(KWinTabBoxConfigForm::LayoutPath).toString();
            QString items;
            for (const KConfigSkeletonItem *item : form->config()->items()) {
                items += item->name() + ' ' + item->property().toString() + ' ' + QString::number(item->isImmutable()) + ' ' + QString::number(item->isDefault()) + ", ";
            }
            log << items + QString::number(form->config()->isSaveNeeded()) + QString::number(form->config()->isDefaults());
        }
        log << QStringLiteral("shortcuts %1 %2").arg(data.shortcutConfig()->isSaveNeeded()).arg(data.shortcutConfig()->isDefaults());
    }

    void load()
    {
        data.tabBoxConfig()->load(), data.tabBoxAlternativeConfig()->load(), data.shortcutConfig()->load();
        for (KWinTabBoxConfigForm *form : forms) {
            form->updateUiFromConfig();
        }
    }

    void step(const Step &step, int number)
    {
        log << QStringLiteral("# %1: %2 %3 %4 %5").arg(number).arg(int(step.deed)).arg(step.form).arg(step.a).arg(step.b);
        KWinTabBoxConfigForm *form = forms[step.form];
        switch (step.deed) {
        case Deed::Click:
            buttons(form)[step.a % 18]->click();
            break;
        case Deed::Choose: {
            QComboBox *list = lists(form)[step.a % 3];
            if (list->count() > 0) {
                list->setCurrentIndex(step.b % list->count());
                Q_EMIT list->activated(list->currentIndex());
            }
            break;
        }
        case Deed::Shortcut: {
            const auto keys = form->findChildren<KKeySequenceWidget *>();
            keys[step.a % keys.size()]->setKeySequence(step.b % 4 ? QKeySequence(Qt::META | Qt::Key(Qt::Key_A + step.b % 26)) : QKeySequence());
            break;
        }
        case Deed::Load:
            load();
            break;
        case Deed::Save:
            data.tabBoxConfig()->save(), data.tabBoxAlternativeConfig()->save();
            log << QString::fromUtf8(read(file));
            break;
        case Deed::Defaults:
            data.tabBoxConfig()->setDefaults(), data.tabBoxAlternativeConfig()->setDefaults(), data.shortcutConfig()->setDefaults();
            for (KWinTabBoxConfigForm *one : forms) {
                one->updateUiFromConfig();
            }
            break;
        case Deed::Indicators:
            form->setDefaultIndicatorVisible(step.a % 2);
            break;
        case Deed::Layouts:
            offer(step.a % 5);
            break;
        case Deed::Count:
            break;
        }
        state();
    }
};

QStringList use(const QString &file, const Script &script)
{
    KSharedConfig::openConfig("kwinrc")->reparseConfiguration();
    Page page(file);
    page.state();
    for (int i = 0; i < script.size(); ++i) {
        page.step(script[i], i);
    }
    return page.log;
}

void quick(const QString &file, int count)
{
    static Page page(file);
    for (int i = 0; i < count; ++i) {
        page.load();
    }
}

}
