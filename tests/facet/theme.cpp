// Finds the cursors of random themes and draws them, with KWin's original code and with ours: real folders with files, links,
// links to links and themes that build on others, and descriptions of drawings that are good, odd or broken. Only what
// draws an SVG file, reads an Xcursor file and reads index.theme is made up. See tests/facet/compare.sh.
//
// Fixed on purpose, and added to the original as well:
// - A theme says how large its drawings are, so a tiny number there made KWin ask for a picture as large as the whole memory. Now
//   all pictures of a cursor have at most 256 MiB together, and one that wants more is as broken as one that can't be drawn.
// - A picture without any pixels, or with a side that is too long for Qt, counted as a cursor that nobody can see. Now it's
//   broken too, and somebody looks for another cursor.
#include <QtGui>

#include <filesystem>
#include <memory>

#include "compare.h"
#include "facet/cursor.h"

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtFatalMsg)

namespace
{

// A drawing says in its name how large it is: 32x48.svg. Others are broken.
class QSvgRenderer
{
public:
    explicit QSvgRenderer(const QString &path)
        : m_name(QFileInfo(path).fileName())
    {
        static const QRegularExpression pattern(QStringLiteral("^(-?\\d+)x(-?\\d+)\\.svg$"));
        const auto match = pattern.match(m_name);
        m_valid = match.hasMatch();
        m_size = QSize(match.captured(1).toInt(), match.captured(2).toInt());
    }
    bool isValid() const { return m_valid; }
    QSize defaultSize() const { return m_size; }
    void render(QPainter *painter, const QRect &where)
    {
        painter->fillRect(where.adjusted(1, 1, 0, 0), QColor::fromRgba(qHash(m_name) | 0x80000000));
    }

private:
    QString m_name;
    QSize m_size;
    bool m_valid;
};

struct KConfig
{
    enum { NoGlobals };
    KConfig(const QString &path, int) { QFile file(path); if (file.open(QFile::ReadOnly)) inherits = QString::fromUtf8(file.readAll()).split(',', Qt::SkipEmptyParts); }
    QStringList inherits;
};
struct KConfigGroup
{
    KConfigGroup(const KConfig *config, const QString &) : config(config) {}
    QStringList readEntry(const char *, const QStringList &) const { return config->inherits; }
    const KConfig *config;
};
namespace KShell
{
QString tildeExpand(const QString &path) { return path; }
}

uint64_t pixels = 0;
int tooMuch = 0;
bool isTooMuch(const QSize &size)
{
    pixels += uint64_t(std::max(size.width(), 0)) * std::max(size.height(), 0);
    tooMuch += pixels > 67108864;
    return pixels > 67108864 || size.isEmpty() || size.width() > (INT_MAX - 31) / 32; // Qt counts the bits of a line
}

}

#define XCURSOR \
    struct XCursorReader \
    { \
        static QList<class CursorSprite> load(const QString &path, int size, qreal ratio); \
    };
#define XCURSOR_LOAD \
    QList<CursorSprite> XCursorReader::load(const QString &path, int size, qreal ratio) \
    { \
        return path.endsWith("empty") ? QList<CursorSprite>() : QList{CursorSprite(QImage(), QPointF(qHash(path) % 100000, size * ratio), std::chrono::milliseconds(1))}; \
    }

namespace Original
{
XCURSOR
#include "theme-old.inc"
XCURSOR_LOAD
}
namespace Ours
{
namespace Facet = KWin::Facet;
XCURSOR
#include "theme-new.inc"
XCURSOR_LOAD
}

static bool isSame(double a, double b) { return std::bit_cast<uint64_t>(a) == std::bit_cast<uint64_t>(b) || (std::isnan(a) && std::isnan(b)); }

template<typename A, typename B>
static bool isSame(const QList<A> &before, const QList<B> &after)
{
    return std::ranges::equal(before, after, [](const A &a, const B &b) {
        return a.data() == b.data() && a.data().devicePixelRatio() == b.data().devicePixelRatio() && a.delay() == b.delay() && isSame(a.hotspot().x(), b.hotspot().x()) && isSame(a.hotspot().y(), b.hotspot().y());
    });
}

static const std::array<const char *, 9> names{"default", "arrow", "text", "xterm", "wait", "watch", "empty", "grab", "copy"};
static const std::array<const char *, 5> themes{"one", "two", "three", "four", "none"};

template<typename T, size_t N>
static T any(const std::array<T, N> &all) { return all[roll(N)]; }

static QByteArray number()
{
    switch (roll(12)) {
    case 0: return any(std::array{"0", "-1", "1e-300", "1e300", "0.001", "-24", "\"24\"", "null", "true", "1e999", "-0.0", "9999999999"});
    case 1: return QByteArray::number(roll(-10.0, 100.0), 'g', 17);
    default: return QByteArray::number(1 + roll(64));
    }
}

static QByteArray description()
{
    QByteArray text = "[";
    for (int i = roll(5) ? 1 + roll(3) : 0; i > 0; --i) {
        const QByteArray file = roll(20) ? QByteArray::number(roll(20) ? 1 + roll(64) : any(std::array{0, -5, 4000, 100000})) + "x" + QByteArray::number(1 + roll(64)) + ".svg" : QByteArray("broken.svg");
        QByteArrayList fields{"\"filename\": \"" + file + "\"", "\"nominal_size\": " + number(), "\"hotspot_x\": " + number(), "\"hotspot_y\": " + number()};
        if (roll(2)) {
            fields.append("\"delay\": " + number());
        }
        if (roll(20) == 0) {
            fields.removeAt(roll(fields.size()));
        }
        if (roll(20) == 0) {
            fields.append(fields[roll(fields.size())]);
        }
        std::ranges::shuffle(fields, dice);
        text += "{" + fields.join(",\r\n") + (i > 1 ? "}," : "}");
    }
    text += "]";
    if (roll(10) == 0) {
        text[roll(text.size())] = char(roll(256));
    }
    return text;
}

static void write(const QString &path, const QByteArray &text)
{
    QFile file(path);
    if (!file.open(QFile::WriteOnly)) {
        abort();
    }
    file.write(text);
}

static void make(const QString &root)
{
    std::filesystem::remove_all(root.toStdString());
    for (const char *path : {"/a/", "/b/"}) {
        for (const char *theme : themes) {
            if (roll(3) == 0 || theme == std::string_view("none")) {
                continue;
            }
            const QString folder = root + path + theme;
            QDir().mkpath(folder);
            if (roll(3)) {
                write(folder + "/index.theme", QByteArrayList{any(themes), any(themes)}.join(','));
            }
            const int kinds = roll(5);
            for (const bool svg : {false, true}) {
                if (kinds != 0 && kinds != 1 + svg && kinds != 3) {
                    continue;
                }
                const QString cursors = folder + (svg ? "/cursors_scalable/" : "/cursors/");
                QDir().mkpath(cursors);
                for (int i = roll(10); i > 0; --i) {
                    const QString name = cursors + any(names);
                    if (QFileInfo(name).isSymLink() || QFile::exists(name)) {
                        continue;
                    }
                    if (roll(2)) {
                        const QString target = any(names);
                        QFile::link(roll(8) ? (roll(8) ? target : cursors + target) : root + path + any(themes) + (svg ? "/cursors_scalable/" : "/cursors/") + target, name);
                    } else if (svg == (roll(10) != 0)) {
                        QDir().mkpath(name);
                        if (roll(10)) {
                            write(name + "/metadata.json", description());
                        }
                    } else {
                        write(name, "x");
                    }
                }
            }
        }
    }
}

int main(int argc, char **argv)
{
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &) {}); // about pictures without any pixels
    const int rounds = argc > 1 ? atoi(argv[1]) : 6000;
    QTemporaryDir folder;
    const QStringList paths{folder.path() + "/a", folder.path() + "/b"};
    long found = 0, sprites = 0, wrong = 0;
    for (int round = 0; round < rounds; ++round) {
        make(folder.path());
        const char *name = any(themes);
        const int size = roll(20) ? 1 + roll(96) : any(std::array{0, -24, 1000});
        const double ratio = any(std::array{1.0, 1.25, 1.5, 2.0, 3.0, 0.75});
        const Original::CursorTheme before(name, size, ratio, paths);
        const Ours::CursorTheme after(name, size, ratio, paths);
        bool same = before.isEmpty() == after.isEmpty() && after.name() == name && after.size() == size && after.devicePixelRatio() == ratio;
        for (int twice = 0; twice < 2; ++twice) {
            for (const char *shape : names) {
                pixels = 0;
                const auto old = before.shape(shape);
                const auto now = after.shape(shape);
                same &= isSame(old, now);
                found += !old.isEmpty();
                sprites += old.size();
            }
        }
        same &= before.shape("missing").isEmpty() && after.shape("missing").isEmpty();
        wrong += !same;
    }
    printf("%d themes with %ld cursors, %ld pictures, %d times too much: %ld differ\n", rounds, found, sprites, tooMuch, wrong);

    // One as they really are, with a lot of links
    make(folder.path());
    const QString cursors = folder.path() + "/a/real/cursors_scalable/";
    for (int i = 0; i < 60; ++i) {
        const QString cursor = cursors + QString::number(i);
        QDir().mkpath(cursor);
        write(cursor + "/metadata.json", R"([{"filename": "32x32.svg", "nominal_size": 24, "hotspot_x": 5, "hotspot_y": 5}])");
        for (int link = 0; link < 2; ++link) {
            QFile::link(QString::number(i), cursors + QStringLiteral("link%1-%2").arg(i).arg(link));
        }
    }
    printTimesHeader();
    printTimes("find 60 cursors, 120 links", nanoseconds([&] { keep(Original::CursorTheme("real", 24, 1, paths).isEmpty()); }), nanoseconds([&] { keep(Ours::CursorTheme("real", 24, 1, paths).isEmpty()); }));
    printTimes("draw one", nanoseconds([&] { keep(Original::SvgCursorReader::load(cursors + "7", 24, 1)); pixels = 0; }), nanoseconds([&] { keep(Ours::SvgCursorReader::load(cursors + "7", 24, 1)); }));
    return wrong != 0;
}
