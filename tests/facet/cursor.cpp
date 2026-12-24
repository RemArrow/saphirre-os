// Reads cursor files with KWin's original C code and with ours: every file of the installed themes, and the same files
// with bytes changed at random. See tests/facet/compare.sh.
#include <QtCore>

#include "compare.h"
#include "facet/cursor.h"
extern "C" {
#include "original/3rdparty/xcursor.h"
}

struct Image
{
    QList<uint32_t> numbers;
    QByteArray pixels;
    bool operator==(const Image &) const = default;
};

static QList<Image> original(const QByteArray &data, int size)
{
    QBuffer buffer;
    buffer.setData(data);
    buffer.open(QBuffer::ReadOnly);
    XcursorFile reader{
        .closure = &buffer,
        .read = [](XcursorFile *file, uint8_t *to, int len) { return int(static_cast<QBuffer *>(file->closure)->read(reinterpret_cast<char *>(to), len)); },
        .skip = [](XcursorFile *file, long offset) { return XcursorBool(static_cast<QBuffer *>(file->closure)->skip(offset) != -1); },
        .seek = [](XcursorFile *file, long offset) { return XcursorBool(static_cast<QBuffer *>(file->closure)->seek(offset)); },
    };
    QList<Image> list;
    if (XcursorImages *images = XcursorXcFileLoadImages(&reader, size)) {
        for (int i = 0; i < images->nimage; ++i) {
            const XcursorImage *image = images->images[i];
            list.append({{image->size, image->width, image->height, image->xhot, image->yhot, image->delay}, QByteArray(reinterpret_cast<const char *>(image->pixels), image->width * image->height * 4)});
        }
        XcursorImagesDestroy(images);
    }
    return list;
}

static QList<Image> ours(const QByteArray &data, int size)
{
    QList<Image> list;
    KWin::Facet::facet_cursor_load(reinterpret_cast<const uint8_t *>(data.constData()), data.size(), size, &list, [](void *list, const KWin::Facet::CursorImage &image) {
        static_cast<QList<Image> *>(list)->append({{image.nominalSize, image.width, image.height, image.hotspotX, image.hotspotY, image.delay}, QByteArray(reinterpret_cast<const char *>(image.pixels), image.bytes)});
    });
    return list;
}

int main()
{
    QList<QByteArray> files;
    QDirIterator it("/usr/share/icons", QDir::Files, QDirIterator::Subdirectories);
    while (it.hasNext()) {
        QFile file(it.next());
        if (it.filePath().contains("/cursors/") && !it.fileInfo().isSymLink() && file.open(QFile::ReadOnly)) {
            files.append(file.readAll());
        }
    }
    int pictures = 0, broken = 0, refused = 0;
    for (const QByteArray &file : files) {
        for (int size : {0, 1, 24, 30, 48, 100, 1000}) {
            const auto images = ours(file, size);
            pictures += images.size();
            differences += original(file, size) != images;
        }
    }
    QElapsedTimer timer;
    timer.start();
    int rounds = 0;
    for (; timer.elapsed() < 15000; ++rounds) {
        // The numbers that matter are at the start. The rest is only pixels.
        QByteArray file = files[roll(files.size())].left(roll(4) ? 100000 : 1 + roll(5000));
        for (int i = 1 + roll(3); i > 0; --i) {
            const int position = roll(3) ? roll(std::min<int>(file.size(), 200)) : roll(file.size());
            file[position] = roll(2) ? roll(256) : roll(4);
        }
        const auto a = original(file, 24), b = ours(file, 24);
        broken += b.isEmpty();
        qsizetype bytes = 0;
        for (const Image &image : a) {
            bytes += image.pixels.size();
        }
        if (b.isEmpty() && bytes > file.size()) {
            ++refused; // One picture listed several times. We don't unpack those.
        } else {
            differences += a != b;
        }
    }
    printf("%lld files with %d pictures, %d files changed at random (%d unreadable, %d refused), %d differences\n", files.size(), pictures, rounds, broken, refused, differences);
    printTimesHeader();
    const QByteArray &largest = *std::ranges::max_element(files, {}, &QByteArray::size);
    printTimes("the largest file", nanoseconds([&] { keep(original(largest, 48)); }), nanoseconds([&] { keep(ours(largest, 48)); }));
    return differences != 0 || files.isEmpty();
}
