// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Reads the EDIDs of made-up displays (edids.h) and of three real ones with KWin's original class, which asks the library
// libdisplay-info 0.4, and with ours, which needs no library, and compares everything that they say. See compare.sh.
//
// One thing is not like the original. If a block of DisplayID describes the panel with a wrong length, the library doesn't
// set errno, but looks at it afterwards: with EINVAL or ENOTSUP left over from something else, it skips the block, and
// with anything else it refuses the whole EDID. Ours always skips the block, as for every other mistake in one. Here errno
// is EINVAL every time, and it is counted how often it mattered.
#include <QtCore>
#include <QtGui>
#include <cerrno>
#include <tuple>

#define KWin Original
#include "original/core/colorspace.h"
#include "original/utils/edid.h"
#undef KWin
#include "core/colorspace.h"
#include "edid.h"

#include "edids.h"

Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtWarningMsg)

static QString said;
static void listen(QtMsgType, const QMessageLogContext &, const QString &message) { said += message + u'\n'; }

static int read = 0, refused = 0, leftover = 0;
static QMap<QString, int> seen;

static void check(const char *what, const auto &old, const auto &ours, const Bytes &data)
{
    if (old == ours) {
        return;
    }
    if (++differences <= 12) {
        QString text;
        QDebug(&text) << what << "original" << old << "ours" << ours;
        printf("%s\n  %s\n", qPrintable(text), QByteArray(reinterpret_cast<const char *>(data.data()), data.size()).toHex().constData());
    }
}

// Down to the last bit.
static QList<quint64> numbers(const auto &colorimetry)
{
    QList<quint64> all;
    if (colorimetry) {
        for (const auto &color : {colorimetry->red(), colorimetry->green(), colorimetry->blue(), colorimetry->white()}) {
            all << std::bit_cast<quint64>(color.X) << std::bit_cast<quint64>(color.Y) << std::bit_cast<quint64>(color.Z);
        }
    }
    return all;
}
static qint64 number(const auto &maybe) { return maybe ? std::bit_cast<qint64>(double(*maybe)) : -1; }

static void compare(const Bytes &data)
{
    const QByteArrayView view(data.data(), data.size());
    said.clear();
    errno = EINVAL;
    const Original::Edid old(view);
    const QString before = std::exchange(said, {});
    const KWin::Edid ours(view);
    check("what the log says", before, said, data);
    check("valid", old.isValid(), ours.isValid(), data);
    check("raw", old.raw(), ours.raw(), data);
    check("hash", old.hash(), ours.hash(), data);
    check("size", old.physicalSize(), ours.physicalSize(), data);
    check("maker", old.eisaId(), ours.eisaId(), data);
    check("code", old.pnpId(), ours.pnpId(), data);
    check("vendor", old.vendor(), ours.vendor(), data);
    check("name", old.monitorName(), ours.monitorName(), data);
    check("serial", old.serialNumber(), ours.serialNumber(), data);
    check("identifier", old.identifier(), ours.identifier(), data);
    check("maker for people", old.manufacturerString(), ours.manufacturerString(), data);
    check("name for people", old.nameString(), ours.nameString(), data);
    check("default colors", numbers(old.defaultColorimetry()), numbers(ours.defaultColorimetry()), data);
    check("native colors", numbers(old.nativeColorimetry()), numbers(ours.nativeColorimetry()), data);
    check("darkest", old.desiredMinLuminance(), ours.desiredMinLuminance(), data);
    check("brightest", number(old.desiredMaxLuminance()), number(ours.desiredMaxLuminance()), data);
    check("average", number(old.desiredMaxFrameAverageLuminance()), number(ours.desiredMaxFrameAverageLuminance()), data);
    check("PQ", old.supportsPQ(), ours.supportsPQ(), data);
    check("BT.2020", old.supportsBT2020(), ours.supportsBT2020(), data);
    check("native size", old.likelyNativeResolution(), ours.likelyNativeResolution(), data);
    check("slowest", old.minVrrRefreshRateHz(), ours.minVrrRefreshRateHz(), data);

    old.isValid() ? ++read : ++refused;
    seen["a vendor"] += !old.vendor().isEmpty();
    seen["a name"] += !old.monitorName().isEmpty();
    seen["a serial number"] += !old.serialNumber().isEmpty();
    seen["default colors"] += old.defaultColorimetry().has_value();
    seen["native colors"] += old.nativeColorimetry().has_value();
    seen["impossible colors"] += before.contains("invalid");
    seen["PQ"] += old.supportsPQ();
    seen["BT.2020"] += old.supportsBT2020();
    seen["the darkest"] += old.desiredMinLuminance() > 0;
    seen["the brightest"] += old.desiredMaxLuminance().has_value();
    seen["the average"] += old.desiredMaxFrameAverageLuminance().has_value();
    seen["a native size"] += old.likelyNativeResolution().has_value();
    seen["the slowest rate"] += old.minVrrRefreshRateHz().has_value();
    if (old.isValid() && rarely(8)) {
        errno = 0;
        leftover += !Original::Edid(view).isValid();
    }
}

// Who makes displays, in a list that isn't always in good shape.
static void writeVendors(const QString &path)
{
    QFile::remove(path);
    if (rarely(10)) {
        return;
    }
    QByteArray list;
    for (int i = roll(400); i > 0; --i) {
        QByteArray code;
        for (int k = rarely(10) ? roll(5) : 3; k > 0; --k) {
            code += '@' + roll(32);
        }
        list += code + (rarely(10) ? "" : "\t") + QByteArray(roll(12), ' ' + roll(90)) + QByteArray("  \v\r").left(roll(5)) + (rarely(20) ? "\n\n" : "\n");
    }
    if (rarely(2)) {
        list += "SAM\tSamsung Electric Company\nSAM\tsomeone else";
    }
    QFile file(path);
    if (!file.open(QIODevice::WriteOnly) || file.write(list) != list.size()) {
        qFatal("can't write %s", qPrintable(path));
    }
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 1000000;
    const bool forced = argc > 2; // called by itself
    qInstallMessageHandler(listen);

    std::vector<Bytes> real;
    for (const char *name : {"Odyssey G5.bin", "same serial number/edid.bin", "same serial number/edid2.bin"}) {
        QFile file(QStringLiteral("/src/facet/autotests/integration/data/") + QLatin1String(name));
        if (!file.open(QIODevice::ReadOnly)) {
            printf("can't read %s\n", name);
            return 1;
        }
        const QByteArray data = file.readAll();
        real.emplace_back(data.begin(), data.end());
        compare(real.back());
    }
    if (read != 3) {
        printf("the real displays are not understood\n");
        return 1;
    }
    // Displays of the computer at hand, if somebody put their EDIDs there (they stay out of the repository).
    const QDir own(QStringLiteral("/src/tests/facet/own-edids"));
    for (const QString &name : own.entryList({QStringLiteral("*.bin")}, QDir::Files)) {
        QFile file(own.filePath(name));
        if (file.open(QIODevice::ReadOnly)) {
            const QByteArray data = file.readAll();
            real.emplace_back(data.begin(), data.end());
            compare(real.back());
            printf("own display %s: %s\n", qPrintable(name), read == int(real.size()) ? "understood" : "NOT understood");
        }
    }

    // Without a list of the system's, so that ours is the only one.
    const QByteArray systemwide = qgetenv("XDG_DATA_DIRS");
    qputenv("XDG_DATA_HOME", "/work/compare/edid/data");
    qputenv("XDG_DATA_DIRS", "/work/compare/edid/nowhere");
    QDir().mkpath("/work/compare/edid/data/hwdata");
    for (int i = 0; i < rounds; ++i) {
        if (i % 1000 == 0) {
            writeVendors("/work/compare/edid/data/hwdata/pnp.ids");
        }
        compare(makeEdid(real));
    }
    printf("%d displays, %d of them refused, %d differences\n", read + refused, refused, differences);
    if (forced) {
        return differences != 0;
    }
    for (const auto &[what, count] : seen.asKeyValueRange()) {
        printf("  %-20s %d\n", qPrintable(what), count);
        if (count < rounds / 100) {
            printf("this is too rare to prove anything\n");
            return 1;
        }
    }
    printf("  %d of an eighth would have been refused with another errno\n", leftover);

    // Whoever starts the compositor can say that every display can do HDR, or none.
    for (const char *value : {"1", "0", "2", "yes", ""}) {
        qputenv("KWIN_FORCE_ASSUME_HDR_SUPPORT", value);
        printf("forced to \"%s\": ", value);
        fflush(stdout);
        differences += std::system("./compare 20000 forced") != 0;
    }

    const auto time = [&](const char *name) {
        const QByteArrayView view(real[0].data(), real[0].size());
        printTimes(name, nanoseconds([&] {
            keep(Original::Edid(view));
        }), nanoseconds([&] {
            keep(KWin::Edid(view));
        }));
    };
    printTimesHeader();
    QFile::remove("/work/compare/edid/data/hwdata/pnp.ids");
    time("a display without a vendor");
    systemwide.isNull() ? qunsetenv("XDG_DATA_DIRS") : qputenv("XDG_DATA_DIRS", systemwide);
    time("with the list of the system");
    return differences != 0;
}
