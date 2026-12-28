// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Loaded into a program with windows in Qt Quick, KDE's or ours, in a test. It writes down what is in each window, into
// `asked` in the home folder, and does what `say` there wants: with the mouse and the keyboard, as a person would.
#include <QElapsedTimer>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlProperty>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
#include <QtTest/qtestkeyboard.h>
#include <QtTest/qtestmouse.h>
#include <algorithm>

static QString home() { return qEnvironmentVariable("HOME") + u'/'; }

static QString plain(QString text) { return text.replace(QLatin1String("&&"), QLatin1String("&")); }

static QPoint middle(const QQuickItem *item) { return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint(); }

// All that people see of this kind, from top to bottom and from left to right
static QList<QQuickItem *> find(const QQuickWindow *window, const char *kind)
{
    QList<QQuickItem *> all, next{window->contentItem()};
    while (!next.isEmpty()) {
        const auto item = next.takeFirst();
        if (!item->isVisible() || item->opacity() == 0)
            continue;
        next += item->childItems();
        if (item->inherits(kind))
            all += item;
    }
    std::ranges::stable_sort(all, {}, [](const QQuickItem *i) { return std::pair(middle(i).y(), middle(i).x()); });
    return all;
}

static QString picture(QQuickItem *button) { return QQmlProperty(button, QStringLiteral("icon.name")).read().toString(); }

static QStringList words(const QQuickItem *box)
{
    QStringList all;
    for (int i = 0; i < box->property("count").toInt(); i++) {
        QString text;
        QMetaObject::invokeMethod(const_cast<QQuickItem *>(box), "textAt", Q_RETURN_ARG(QString, text), Q_ARG(int, i));
        all += text;
    }
    return all;
}

static bool isInside(const QQuickItem *item, const char *kind)
{
    for (item = item->parentItem(); item; item = item->parentItem()) {
        if (item->inherits(kind))
            return true;
    }
    return false;
}

// A line of a list is a button as well.
static bool isOfButton(const QQuickItem *item)
{
    for (item = item->parentItem(); item; item = item->parentItem()) {
        if (item->inherits("QQuickAbstractButton"))
            return !item->inherits("QQuickItemDelegate");
    }
    return false;
}

// Its text is a word of its own.
static bool isOfItem(const QQuickItem *item)
{
    for (item = item->parentItem(); item; item = item->parentItem()) {
        if (item->inherits("QQuickItemDelegate"))
            return !item->property("text").toString().isEmpty() || item->property("modelData").toMap().contains("words");
    }
    return false;
}

// The field for keys has questions in windows of another kind.
static QWindow *question()
{
    const auto all = QGuiApplication::topLevelWindows();
    const auto found = std::ranges::find_if(all, [](const QWindow *w) { return w->isVisible() && !qobject_cast<const QQuickWindow *>(w) && w->type() == Qt::Dialog; });
    return found == all.end() ? nullptr : *found;
}

static QJsonObject look(const QQuickWindow *window)
{
    QJsonArray texts, formatted, buttons, ticks, picks, fields, items;
    for (const auto i : find(window, "QQuickText")) {
        const QString text = i->property("text").toString();
        if (text.isEmpty() || isOfButton(i) || isOfItem(i) || isInside(i, "QQuickComboBox") || isInside(i, "QQuickTextField"))
            continue;
        texts += text;
        // Somebody could write a link or a picture into it.
        if (i->property("textFormat").toInt() != Qt::PlainText)
            formatted += text;
    }
    for (const auto i : find(window, "QQuickAbstractButton")) {
        const QString text = plain(i->property("text").toString());
        if (i->inherits("QQuickCheckBox"))
            ticks += QJsonArray{text, i->property("checked").toBool()};
        else if (!isInside(i, "QQuickComboBox") && !isInside(i, "QQuickSpinBox") && !i->inherits("QQuickItemDelegate"))
            buttons += text.isEmpty() ? picture(i) : text;
    }
    for (const auto i : find(window, "QQuickItemDelegate")) {
        QStringList all{i->property("text").toString()};
        for (const auto t : find(window, "QQuickText")) {
            if (all.first().isEmpty() && i->isAncestorOf(t))
                all += t->property("text").toString();
        }
        all.removeAll(QString());
        if (!isInside(i, "QQuickComboBox"))
            items += all.join(QLatin1String("<nl/>"));
    }
    for (const auto i : find(window, "QQuickComboBox"))
        picks += QJsonArray{i->property("currentIndex").toInt(), QJsonArray::fromStringList(words(i))};
    for (const auto i : find(window, "QQuickTextInput")) {
        if (!isInside(i, "QQuickComboBox"))
            fields += i->property("text").toString();
    }
    // Buttons that can't be pressed, and small pictures that say that something is wrong
    QJsonArray off;
    for (const auto i : find(window, "QQuickAbstractButton")) {
        if (!i->isEnabled() && !i->property("text").toString().isEmpty())
            off += plain(i->property("text").toString());
    }
    const auto pictures = find(window, "QQuickItem");
    const auto warnings = std::ranges::count_if(pictures, [](const QQuickItem *i) { return i->property("source").toString() == QLatin1String("data-warning"); });
    const auto focus = window->activeFocusItem();
    return {{"title", window->title()}, {"question", question() ? question()->title() : QString()}, {"focus", focus ? QString::fromLatin1(focus->metaObject()->className()) + u' ' + focus->property("text").toString() : QString()}, {"texts", texts}, {"formatted", formatted}, {"buttons", buttons}, {"ticks", ticks}, {"picks", picks}, {"fields", fields}, {"items", items}, {"off", off}, {"warnings", warnings},
            {"size", QJsonArray{window->width(), window->height()}}, {"modal", window->modality() != Qt::NonModal}};
}

static void write(const char *name, const QJsonObject &what)
{
    QFile file(home() + QLatin1String(name));
    if (file.open(QIODevice::Append))
        file.write(QJsonDocument(what).toJson(QJsonDocument::Compact) + '\n');
}

static QQuickItem *nth(const QList<QQuickItem *> &all, const QJsonValue &n) { return all.value(n.toInt()); }

// Says no if it doesn't work yet.
static bool act(QQuickWindow *window, const QJsonArray &step)
{
    const QString what = step[0].toString();
    const auto click = [window](const QQuickItem *item) {
        // What is outside can't be reached. The window may still grow.
        if (!item || !item->isEnabled() || !QRect(QPoint(), window->size()).contains(middle(item)))
            return false;
        QTest::mouseClick(window, Qt::LeftButton, {}, middle(item));
        return true;
    };
    // One with any of these words
    if (what == QLatin1String("click")) {
        const auto all = find(window, "QQuickAbstractButton");
        const auto found = std::ranges::find_if(all, [&](QQuickItem *b) { return step.contains(plain(b->property("text").toString())); });
        return found != all.end() && click(*found);
    }
    // Whether it can be pressed or not
    if (what == QLatin1String("poke")) {
        for (const auto button : find(window, "QQuickAbstractButton")) {
            if (plain(button->property("text").toString()) == step[1].toString())
                QTest::mouseClick(window, Qt::LeftButton, {}, middle(button));
        }
        return true;
    }
    if (what == QLatin1String("press")) {
        auto all = find(window, "QQuickAbstractButton");
        all.removeIf([&](QQuickItem *b) { return picture(b) != step[1].toString(); });
        return click(nth(all, step[2]));
    }
    // Says yes (enter) or no (escape) to a question, if there is one.
    if (what == QLatin1String("question")) {
        if (const auto dialog = question())
            QTest::keyClick(dialog, step[1].toString() == QLatin1String("enter") ? Qt::Key_Return : Qt::Key_Escape);
        return true;
    }
    // The pointer goes, and so does what it shows about something, which can be above something else.
    if (what == QLatin1String("leave")) {
        QTest::mouseMove(window, {2, 2});
        return true;
    }
    // The keys of one line of the list, if it has any. Lines further down have to come into view. Buttons and short messages
    // are in lists as well.
    if (what == QLatin1String("clear")) {
        for (const auto list : find(window, "QQuickListView")) {
            const auto show = [&](int line, int how) { QMetaObject::invokeMethod(list, "positionViewAtIndex", Q_ARG(int, line), Q_ARG(int, how)); };
            constexpr int beginning = 0, contain = 4;
            show(step[1].toInt(), contain);
            QQuickItem *line = nullptr;
            QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, line), Q_ARG(int, step[1].toInt()));
            for (const auto b : find(window, "QQuickAbstractButton")) {
                if (line && line->isAncestorOf(b) && picture(b).startsWith(QLatin1String("edit-clear-locationbar"))) {
                    click(b);
                    show(0, beginning);
                    return true;
                }
            }
        }
        return false;
    }
    // Only if the button works. Otherwise it's no.
    if (what == QLatin1String("agree")) {
        const auto all = find(window, "QQuickAbstractButton");
        const auto found = std::ranges::find_if(all, [&](QQuickItem *b) { return plain(b->property("text").toString()) == step[1].toString(); });
        if (found == all.end() || !click(*found))
            window->close();
        return true;
    }
    if (what == QLatin1String("keys")) {
        const auto keys = QKeySequence(step[1].toString());
        for (int i = 0; i < keys.count(); i++)
            QTest::keyClick(window, keys[i].key(), keys[i].keyboardModifiers());
        return true;
    }
    // A program, for example
    if (what == QLatin1String("choose"))
        return click(nth(find(window, "QQuickItemDelegate"), step[1]));
    // The one with exactly this text on it, wherever it is in a longer list
    if (what == QLatin1String("card")) {
        const auto texts = find(window, "QQuickText");
        for (const auto card : find(window, "QQuickItemDelegate")) {
            if (std::ranges::none_of(texts, [&](QQuickItem *t) { return card->isAncestorOf(t) && t->property("text").toString() == step[1].toString(); }))
                continue;
            for (auto list = card->parentItem(); list; list = list->parentItem()) {
                if (list->inherits("QQuickFlickable")) {
                    const auto at = card->mapToItem(list->property("contentItem").value<QQuickItem *>(), QPointF()).y();
                    const auto end = std::max(0.0, list->property("contentHeight").toReal() - list->height());
                    list->setProperty("contentY", std::clamp(at + (card->height() - list->height()) / 2, 0.0, end));
                    break;
                }
            }
            if (step[2].toString() == QLatin1String("twice")) {
                QTest::mouseDClick(window, Qt::LeftButton, {}, middle(card));
                return true;
            }
            return click(card);
        }
        return false;
    }
    // An area of the whole desktop, on windows that are as large as their screens
    if (what == QLatin1String("draw")) {
        const QPoint from(step[1].toInt(), step[2].toInt()), to(step[3].toInt(), step[4].toInt());
        // A window that comes to the front meanwhile would take the pointer away.
        static QElapsedTimer waits;
        if (!waits.isValid())
            waits.start();
        const auto there = std::ranges::count_if(QGuiApplication::topLevelWindows(), [](QWindow *w) { return w->visibility() == QWindow::FullScreen && w->isExposed(); });
        if ((there < QGuiApplication::screens().size() || !QGuiApplication::focusWindow()) && waits.elapsed() < 2500)
            return false;
        waits.invalidate();
        for (const auto w : QGuiApplication::topLevelWindows()) {
            if (!w->isVisible() || w->visibility() != QWindow::FullScreen || !w->isExposed() || !w->screen()->geometry().contains(from))
                continue;
            const auto start = w->screen()->geometry().topLeft();
            QTest::mousePress(w, Qt::LeftButton, {}, from - start);
            for (int i = 1; i <= 4; i++)
                QTest::mouseMove(w, from + (to - from) * i / 4 - start);
            QTest::mouseRelease(w, Qt::LeftButton, {}, to - start);
            return true;
        }
        return false;
    }
    if (what == QLatin1String("tick"))
        return click(nth(find(window, "QQuickCheckBox"), step[1]));
    if (what == QLatin1String("pick")) {
        const auto box = nth(find(window, "QQuickComboBox"), step[1]);
        if (!box)
            return false;
        box->forceActiveFocus();
        QTest::keyClick(window, Qt::Key_Home);
        for (int i = 0; i < step[2].toInt(); i++)
            QTest::keyClick(window, Qt::Key_Down);
        return true;
    }
    if (what == QLatin1String("type")) {
        const auto field = nth(find(window, "QQuickTextInput"), step[1]);
        if (!field)
            return false;
        field->forceActiveFocus();
        QMetaObject::invokeMethod(field, "selectAll");
        QInputMethodEvent event;
        event.setCommitString(step[2].toString());
        QCoreApplication::sendEvent(field, &event);
        return true;
    }
    if (what == QLatin1String("key")) {
        static const QHash<QString, Qt::Key> keys{{"enter", Qt::Key_Return}, {"escape", Qt::Key_Escape}, {"tab", Qt::Key_Tab}, {"space", Qt::Key_Space}};
        QTest::keyClick(window, keys.value(step[1].toString()));
        return true;
    }
    if (what == QLatin1String("close"))
        window->close();
    return true;
}

static void work()
{
    static QPointer<QQuickWindow> current;
    static QJsonArray steps;
    static QElapsedTimer since;
    for (const auto w : QGuiApplication::topLevelWindows()) {
        const auto window = qobject_cast<QQuickWindow *>(w);
        // A moment later, everything has its place.
        if (!window || !window->isVisible() || window->property("seen").toBool())
            continue;
        const int ticks = window->property("ticks").toInt() + 1;
        window->setProperty("ticks", ticks);
        if (ticks < 8)
            continue;
        window->setProperty("seen", true);
        write("asked", look(window));
        current = window;
    }
    // Behind a window that is gone, there can be the one from before.
    for (const auto w : QGuiApplication::topLevelWindows()) {
        if (!current && w->isVisible() && w->property("seen").toBool())
            current = qobject_cast<QQuickWindow *>(w);
    }
    if (steps.isEmpty()) {
        QFile say(home() + QLatin1String("say"));
        if (!current || !say.open(QIODevice::ReadOnly))
            return;
        steps = QJsonDocument::fromJson(say.readAll()).array();
        say.remove();
        since.start();
    }
    if (steps.isEmpty())
        return;
    if (!current) {
        steps = {};
        return;
    }
    const auto step = steps[0].toArray();
    if (step[0].toString() == QLatin1String("wait")) {
        if (since.elapsed() >= step[1].toInt())
            steps.removeFirst(), since.start();
    } else if (step[0].toString() == QLatin1String("look")) {
        write("asked", look(current));
        steps.removeFirst();
    } else if (steps.removeFirst(); act(current, step)) {
        since.start();
    } else if (since.elapsed() < 3000) {
        steps.prepend(step);
    } else {
        write("asked", {{"impossible", step}});
    }
}

static void begin()
{
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, work);
    timer->start(10);
}
Q_COREAPP_STARTUP_FUNCTION(begin)
