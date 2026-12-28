// The page for the frames of windows in one of the two namespaces, see pages.sh, and somebody who uses it.
#include "framepage.h"
#include "pages-read.h"

namespace KWin
{

struct Page
{
    KCMKWinDecoration page{nullptr, KPluginMetaData()};
    KDecoration3::Preview::ButtonsModel *sides[2] = {page.m_leftButtonsModel, page.m_rightButtonsModel};
    QStringList log;
    QString file;

    explicit Page(const QString &file)
        : file(file)
    {
        // The page looks for its settings and themes later. Without this nothing would be read or written.
        QCoreApplication::sendPostedEvents();
        if (page.m_themesModel->rowCount() == 0) {
            qFatal("there are no themes");
        }
        QObject::connect(&page, &KCMKWinDecoration::themeChanged, &page, [this] { log << "theme"; });
        QObject::connect(&page, &KCMKWinDecoration::borderIndexChanged, &page, [this] { log << "width"; });
        QObject::connect(&page, &KCMKWinDecoration::borderSizeChanged, &page, [this] { log << "border"; });
        QObject::connect(&page, &KCMKWinDecoration::excludeFromCaptureButtonSelectedChanged, &page, [this] { log << "hidden button"; });
        for (auto side : sides) {
            QObject::connect(side, &QAbstractItemModel::rowsMoved, &page, [this](const QModelIndex &, int from, int to, const QModelIndex &, int before) { log << QStringLiteral("moved %1 %2 %3").arg(from).arg(to).arg(before); });
            QObject::connect(side, &QAbstractItemModel::rowsInserted, &page, [this](const QModelIndex &, int from, int to) { log << QStringLiteral("inserted %1 %2").arg(from).arg(to); });
            QObject::connect(side, &QAbstractItemModel::rowsRemoved, &page, [this](const QModelIndex &, int from, int to) { log << QStringLiteral("removed %1 %2").arg(from).arg(to); });
            QObject::connect(side, &QAbstractItemModel::modelReset, &page, [this] { log << "reset"; });
        }
    }

    void words()
    {
        const auto themes = page.themesModel();
        for (int row = 0; row < themes->rowCount(); ++row) {
            QStringList line;
            for (int role : page.m_themesModel->roleNames().keys()) {
                line << themes->index(row, 0).data(role).toString();
            }
            line.sort();
            log << line.join(" | ");
        }
        log << page.m_themesModel->knsProviders();
        buttons(page.m_availableButtonsModel);
    }
    void buttons(const QAbstractListModel *model)
    {
        for (int row = 0; row < model->rowCount(); ++row) {
            log << model->index(row).data(Qt::DisplayRole).toString() + ' ' + QString::number(model->index(row).data(Qt::UserRole).toInt());
        }
    }

    void state()
    {
        const KWinDecorationSettings *settings = page.settings();
        log << page.borderSizesModel();
        log << QStringLiteral("save %1, width %2 %3 %4, theme %5, hidden button %6").arg(page.needsSave()).arg(page.borderIndex()).arg(page.borderSize()).arg(page.recommendedBorderSize()).arg(page.theme()).arg(page.excludeFromCaptureButtonSelected());
        log << settings->buttonsOnLeft() << settings->buttonsOnRight() << settings->borderSize() << settings->theme() << settings->pluginName();
        for (auto side : sides) {
            log << "side", buttons(side);
        }
    }

    void step(const Step &step, int number)
    {
        const auto side = sides[step.side];
        const int count = side->rowCount();
        log << QStringLiteral("# %1: %2 %3 %4 %5").arg(number).arg(int(step.deed)).arg(step.side).arg(step.a).arg(step.b);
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
        case Deed::Theme:
            page.setTheme(step.a % (page.themesModel()->rowCount() + 2) - 1);
            break;
        case Deed::Width:
            page.setBorderIndex(step.a % 10);
            break;
        case Deed::Add:
            side->add(step.a % (count + 1), page.m_availableButtonsModel->index(step.b % page.m_availableButtonsModel->rowCount()).data(Qt::UserRole).toInt());
            break;
        case Deed::Remove:
            side->remove(step.a % (count + 2) - 1);
            break;
        case Deed::Move:
            // The page never says more than how many there are.
            if (count) {
                side->move(step.a % count, step.b % (count + 1) - 1);
            }
            break;
        case Deed::Up:
            if (count) {
                side->up(step.a % count);
            }
            break;
        case Deed::Down:
            if (count) {
                side->down(step.a % count);
            }
            break;
        case Deed::Clear:
            side->clear();
            break;
        case Deed::Settings:
            page.settings()->setProperty(step.side ? "closeOnDoubleClickOnMenu" : "showToolTips", bool(step.a & 1));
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

// The letters that are no button for the page
static QString unknown(QString letters) { return letters.remove(QRegularExpression("[MNSIAXHFBE_]")); }

// How much is gone from what the page doesn't know when somebody changes something else, and then the buttons around it.
int judge(const QString &file)
{
    const auto look = [&] {
        const KConfig config(file, KConfig::SimpleConfig);
        return config.group(QStringLiteral("org.kde.kdecoration2")).entryMap();
    };
    const auto before = look();
    Page page(file);
    page.page.load();
    // Looking is no change.
    int lost = page.page.needsSave();
    page.page.settings()->setShowToolTips(!page.page.settings()->showToolTips());
    page.page.save();
    const auto after = look();
    for (auto entry = before.begin(); entry != before.end(); ++entry) {
        // If the theme says how wide borders are, no other width is kept on purpose: nothing uses it.
        const bool unused = entry.key() == "BorderSize" && page.page.settings()->borderSizeAuto();
        lost += entry.key() != "ShowToolTips" && !unused && entry.value() != after.value(entry.key());
    }
    for (auto side : page.sides) {
        side->add(0, int(KDecoration3::DecorationButtonType::Close));
    }
    page.page.save();
    const auto changed = look();
    for (const char *key : {"ButtonsOnLeft", "ButtonsOnRight"}) {
        lost += !changed.value(key).startsWith('X') || unknown(changed.value(key)) != unknown(before.value(key));
    }
    return lost;
}

void drag(int times)
{
    KDecoration3::Preview::ButtonsModel model;
    KWinDecorationSettings settings;
    for (int i = 0; i < times; ++i) {
        model.move(i % 11, i * 7 % 11);
    }
}

}
