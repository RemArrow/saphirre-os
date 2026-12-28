// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Windows of a program, for a test: window ID TITLE. More orders come from standard input, one in each line:
// "open TITLE", "title NUMBER TITLE", "close NUMBER". Each is done when a line comes back.
#include <QGuiApplication>
#include <QPainter>
#include <QRasterWindow>
#include <QSocketNotifier>
#include <iostream>
#include <string>
#include <vector>

struct Plain : QRasterWindow {
    void paintEvent(QPaintEvent *) override { QPainter(this).fillRect(QRect(QPoint(), size()), QColor(30, 120, 200)); }
};

static std::vector<Plain *> all;

static void open(const QString &title)
{
    all.push_back(new Plain);
    all.back()->setTitle(title);
    all.back()->resize(300, 200);
    all.back()->show();
}

int main(int count, char **words)
{
    QGuiApplication app(count, words);
    app.setQuitOnLastWindowClosed(false);
    app.setDesktopFileName(QString::fromUtf8(words[1]));
    open(QString::fromUtf8(words[2]));
    QSocketNotifier orders(0, QSocketNotifier::Read);
    QObject::connect(&orders, &QSocketNotifier::activated, [&] {
        std::string line;
        if (!std::getline(std::cin, line))
            return app.quit();
        const auto text = QString::fromStdString(line);
        const auto what = text.section(u' ', 0, 0);
        const auto window = [&] { return all.at(text.section(u' ', 1, 1).toInt()); };
        if (what == QLatin1String("open"))
            open(text.section(u' ', 1));
        else if (what == QLatin1String("title"))
            window()->setTitle(text.section(u' ', 2));
        else if (what == QLatin1String("close"))
            window()->close();
        std::cout << "done" << std::endl;
    });
    return app.exec();
}
