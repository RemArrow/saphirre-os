// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Asks KDE's library about all programs, menus and kinds of files, and writes down what it says. The library reads the
// cache for that, or makes a new one if it doesn't like the one that is there.
#include <KApplicationTrader>
#include <KService>
#include <KServiceAction>
#include <KServiceGroup>
#include <KSycoca>
#include <QCoreApplication>
#include <QFile>
#include <QTextStream>
#include <algorithm>

static QTextStream out(stdout);

static QString text(const KService::Ptr &s)
{
    if (!s) {
        return QStringLiteral("nothing");
    }
    QStringList all{s->entryPath(), s->name(), s->exec(), s->icon(), QString::number(s->terminal()), s->terminalOptions(), QString::number(s->runOnDiscreteGpu()), s->username(), s->desktopEntryName(), s->menuId(), s->storageId(), s->workingDirectory(), s->comment(), s->genericName(), s->untranslatedGenericName(), s->untranslatedName(), s->keywords().join(u'|'), s->categories().join(u'|'), s->mimeTypes().join(u'|'), s->schemeHandlers().join(u'|'), s->supportedProtocols().join(u'|'), QString::number(s->noDisplay()), QString::number(s->showInCurrentDesktop()), s->docPath(), s->aliasFor(), s->property<QString>(QStringLiteral("X-Own")), QString::number(s->property<bool>(QStringLiteral("StartupNotify"))), QString::number(s->isValid())};
    for (const KServiceAction &a : s->actions()) {
        all << a.name() << a.text() << a.icon() << a.exec() << QString::number(a.noDisplay()) << a.property<QString>(QStringLiteral("X-Own"));
    }
    return all.join(QStringLiteral(" # "));
}

static void menu(const KServiceGroup::Ptr &g, int depth)
{
    if (!g || !g->isValid() || depth > 20) {
        out << "no menu\n";
        return;
    }
    out << "menu " << g->relPath() << " # " << g->caption() << " # " << g->icon() << " # " << g->comment() << " # " << g->childCount() << g->noDisplay() << g->showEmptyMenu() << g->showInlineHeader() << g->inlineAlias() << g->allowInline() << g->inlineValue() << " # " << g->suppressGenericNames().join(u'|') << " # " << g->layoutInfo().join(u'|') << " # " << g->baseGroupName() << " # " << g->directoryEntryPath() << "\n";
    for (const KServiceGroup::SPtr &p : g->entries(true, false, true, true)) {
        if (p->isType(KST_KServiceGroup)) {
            const KServiceGroup::Ptr inner(static_cast<KServiceGroup *>(p.data()));
            const KServiceGroup::Ptr again = KServiceGroup::group(inner->relPath());
            out << "in it: " << inner->relPath() << (again && again->relPath() == inner->relPath()) << "\n";
            menu(again, depth + 1);
        } else {
            out << "in it: " << p->name() << " # " << p->entryPath() << "\n";
        }
    }
    const KServiceGroup::Ptr child = g->baseGroupName().isEmpty() ? KServiceGroup::Ptr() : KServiceGroup::childGroup(g->baseGroupName());
    out << "for its name: " << (child ? child->relPath() : QStringLiteral("nothing")) << "\n";
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    QCoreApplication::setApplicationName(QStringLiteral("reader"));
    KSycoca::self()->ensureCacheValid();
    out << "there: " << KSycoca::isAvailable() << "\n";
    KService::List all = KService::allServices();
    std::sort(all.begin(), all.end(), [](const auto &a, const auto &b) { return a->storageId() < b->storageId(); });
    for (const KService::Ptr &s : std::as_const(all)) {
        out << text(s) << "\n";
        for (const KService::Ptr &same : {KService::serviceByDesktopPath(s->entryPath()), KService::serviceByMenuId(s->menuId()), KService::serviceByStorageId(s->storageId()), KService::serviceByDesktopName(s->desktopEntryName())}) {
            out << (same ? same->entryPath() : QStringLiteral("nothing")) << " ";
        }
        out << "\n";
    }
    for (const char *name : {"gone", "", "gone.desktop", "/gone.desktop"}) {
        const QString n = QString::fromLatin1(name);
        out << name << ": " << text(KService::serviceByDesktopName(n)) << text(KService::serviceByDesktopPath(n)) << text(KService::serviceByMenuId(n)) << text(KService::serviceByStorageId(n)) << "\n";
    }
    QFile in;
    if (!in.open(stdin, QIODevice::ReadOnly)) {
        return 1;
    }
    while (!in.atEnd()) {
        const QString kind = QString::fromUtf8(in.readLine()).trimmed();
        out << kind << ":";
        for (const KService::Ptr &s : KApplicationTrader::queryByMimeType(kind)) {
            out << " " << s->storageId() << s->hasMimeType(kind);
        }
        const KService::Ptr first = KApplicationTrader::preferredService(kind);
        out << " first " << (first ? first->storageId() : QStringLiteral("nothing")) << "\n";
    }
    menu(KServiceGroup::root(), 0);
    return 0;
}
