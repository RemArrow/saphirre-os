/*
    SPDX-FileCopyrightText: 2020 Vlad Zahorodnii <vlad.zahorodnii@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "utils/cursortheme.h"
#include "facet/cursor.h"
#include "utils/svgcursorreader.h"
#include "utils/xcursorreader.h"

#include <KConfig>
#include <KConfigGroup>
#include <KShell>

#include <QDir>
#include <QSet>
#include <QSharedData>
#include <QStack>
#include <QStandardPaths>

namespace KWin
{

class CursorSpritePrivate : public QSharedData
{
public:
    QImage data;
    QPointF hotspot;
    std::chrono::milliseconds delay;
};

struct CursorThemeEntry
{
    QString path;
    bool isSvg;
    QList<CursorSprite> sprites;
};

class CursorThemePrivate : public QSharedData
{
public:
    CursorThemePrivate();
    CursorThemePrivate(const QString &themeName, int size, qreal devicePixelRatio);

    void discover(const QStringList &searchPaths);
    void discoverCursors(const QString &packagePath, bool areSvg);

    QString name;
    int size = 0;
    qreal devicePixelRatio = 0;

    // Knows which of the entries a name stands for.
    std::shared_ptr<Facet::Theme> names{Facet::facet_theme_new(), Facet::facet_theme_free};
    std::vector<std::shared_ptr<CursorThemeEntry>> entries;
};

CursorSprite::CursorSprite()
    : d(new CursorSpritePrivate)
{
}

CursorSprite::CursorSprite(const CursorSprite &other)
    : d(other.d)
{
}

CursorSprite::~CursorSprite()
{
}

CursorSprite &CursorSprite::operator=(const CursorSprite &other)
{
    d = other.d;
    return *this;
}

CursorSprite::CursorSprite(const QImage &data, const QPointF &hotspot, const std::chrono::milliseconds &delay)
    : d(new CursorSpritePrivate)
{
    d->data = data;
    d->hotspot = hotspot;
    d->delay = delay;
}

QImage CursorSprite::data() const
{
    return d->data;
}

QPointF CursorSprite::hotspot() const
{
    return d->hotspot;
}

std::chrono::milliseconds CursorSprite::delay() const
{
    return d->delay;
}

CursorThemePrivate::CursorThemePrivate()
{
}

CursorThemePrivate::CursorThemePrivate(const QString &themeName, int size, qreal devicePixelRatio)
    : name(themeName)
    , size(size)
    , devicePixelRatio(devicePixelRatio)
{
}

void CursorThemePrivate::discoverCursors(const QString &packagePath, bool areSvg)
{
    const QFileInfoList folder = QDir(packagePath).entryInfoList((areSvg ? QDir::Dirs : QDir::Files) | QDir::NoDotAndDotDot);
    std::vector<std::pair<QByteArray, QByteArray>> kept;
    std::vector<Facet::ThemeFile> files;
    kept.reserve(folder.size());
    for (const QFileInfo &entry : folder) {
        const QFileInfo target = entry.isSymLink() ? QFileInfo(entry.symLinkTarget()) : QFileInfo();
        const auto &[name, targetName] = kept.emplace_back(QFile::encodeName(entry.fileName()), QFile::encodeName(target.fileName()));
        files.push_back({
            .name = name.constData(),
            .nameLen = size_t(name.size()),
            .target = targetName.constData(),
            .targetLen = size_t(targetName.size()),
            .isLink = entry.isSymLink(),
            .hasTarget = entry.isSymLink() && target.absolutePath() == entry.absolutePath(),
        });
    }
    auto add = [&](size_t index) {
        entries.push_back(std::make_shared<CursorThemeEntry>(folder[index].absoluteFilePath(), areSvg));
    };
    Facet::facet_theme_add(*names, files.data(), files.size(), &add, [](void *context, size_t index) {
        (*static_cast<decltype(add) *>(context))(index);
    });
}

static QStringList defaultSearchPaths()
{
    static QStringList paths;
    if (paths.isEmpty()) {
        if (const QString env = qEnvironmentVariable("XCURSOR_PATH"); !env.isEmpty()) {
            const QStringList rawPaths = env.split(':', Qt::SkipEmptyParts);
            for (const QString &rawPath : rawPaths) {
                paths.append(KShell::tildeExpand(rawPath));
            }
        } else {
            const QString home = QDir::homePath();
            if (!home.isEmpty()) {
                paths.append(home + QLatin1StringView("/.icons"));
            }
            const QStringList dataDirs = QStandardPaths::standardLocations(QStandardPaths::GenericDataLocation);
            for (const QString &dataDir : dataDirs) {
                paths.append(dataDir + QLatin1StringView("/icons"));
            }
        }
    }
    return paths;
}

void CursorThemePrivate::discover(const QStringList &searchPaths)
{
    const QStringList paths = !searchPaths.isEmpty() ? searchPaths : defaultSearchPaths();

    QStack<QString> stack;
    QSet<QString> loaded;

    stack.push(name);

    while (!stack.isEmpty()) {
        const QString themeName = stack.pop();
        if (loaded.contains(themeName)) {
            continue;
        }

        QStringList inherits;

        for (const QString &path : paths) {
            const QDir dir(path + QLatin1Char('/') + themeName);
            if (!dir.exists()) {
                continue;
            }
            if (const QDir package = dir.filePath(QLatin1StringView("cursors_scalable")); package.exists()) {
                discoverCursors(package.path(), true);
            } else if (const QDir package = dir.filePath(QLatin1StringView("cursors")); package.exists()) {
                discoverCursors(package.path(), false);
            }
            if (inherits.isEmpty()) {
                const KConfig config(dir.filePath(QStringLiteral("index.theme")), KConfig::NoGlobals);
                inherits << KConfigGroup(&config, QStringLiteral("Icon Theme")).readEntry("Inherits", QStringList());
            }
        }

        loaded.insert(themeName);
        for (auto it = inherits.crbegin(); it != inherits.crend(); ++it) {
            stack.push(*it);
        }
    }
}

CursorTheme::CursorTheme()
    : d(new CursorThemePrivate)
{
}

CursorTheme::CursorTheme(const QString &themeName, int size, qreal devicePixelRatio, const QStringList &searchPaths)
    : d(new CursorThemePrivate(themeName, size, devicePixelRatio))
{
    d->discover(searchPaths);
}

CursorTheme::CursorTheme(const CursorTheme &other)
    : d(other.d)
{
}

CursorTheme::~CursorTheme()
{
}

CursorTheme &CursorTheme::operator=(const CursorTheme &other)
{
    d = other.d;
    return *this;
}

bool CursorTheme::operator==(const CursorTheme &other)
{
    return d == other.d;
}

bool CursorTheme::operator!=(const CursorTheme &other)
{
    return !(*this == other);
}

QString CursorTheme::name() const
{
    return d->name;
}

int CursorTheme::size() const
{
    return d->size;
}

qreal CursorTheme::devicePixelRatio() const
{
    return d->devicePixelRatio;
}

bool CursorTheme::isEmpty() const
{
    return Facet::facet_theme_is_empty(*d->names);
}

QList<CursorSprite> CursorTheme::shape(const QByteArray &name) const
{
    const auto index = Facet::facet_theme_find(*d->names, name.constData(), name.size());
    if (index < 0) {
        return {};
    }
    CursorThemeEntry &entry = *d->entries[index];
    if (entry.sprites.isEmpty()) {
        entry.sprites = (entry.isSvg ? SvgCursorReader::load : XCursorReader::load)(entry.path, d->size, d->devicePixelRatio);
    }
    return entry.sprites;
}

} // namespace KWin
