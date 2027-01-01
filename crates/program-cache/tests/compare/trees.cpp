// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

// Reads each of the given files as KDE's program reads a menu, and writes down the tree that comes out.
#include <QDomDocument>
#include <QFile>
#include <algorithm>

static QByteArray text(const QString &s) { return s.toUtf8().toHex(); }

static void show(const QDomNode &node, QByteArray &out)
{
    for (QDomNode n = node.firstChild(); !n.isNull(); n = n.nextSibling()) {
        if (n.isElement()) {
            out += '<' + text(n.nodeName());
            QList<QByteArray> all;
            for (int i = 0; i < n.attributes().count(); i++) {
                all << ' ' + text(n.attributes().item(i).nodeName()) + '=' + text(n.attributes().item(i).nodeValue());
            }
            std::sort(all.begin(), all.end());
            out += all.join() + '>';
            show(n, out);
            out += "</>";
        } else if (n.isText()) {
            out += '\'' + text(n.nodeValue()) + '\'';
        }
    }
}

int main(int argc, char **argv)
{
    for (int i = 1; i < argc; i++) {
        QFile file(QString::fromLocal8Bit(argv[i]));
        QDomDocument doc;
        const bool isGood = file.open(QIODevice::ReadOnly) && doc.setContent(&file);
        QByteArray out = isGood ? "good " : "bad ";
        show(doc, out);
        puts(out.constData());
    }
    return 0;
}
