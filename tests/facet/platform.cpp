// Pastes into the compositor's own windows and copies out of them, and tells Qt what kind of OpenGL it gets, with KWin's
// original code and with ours. Both are cut out of plugins/qpa and work on real pipes. See tests/facet/compare.sh.
//
// Two things differ on purpose, and are only asked of ours:
// - Everything stood still for good while a program sent one byte now and then, or never stopped. Now it's over after three
//   seconds, or with too much.
// - What was copied out of a window went into the pipe in one piece, and a program that didn't read it held a thread for good.
#include <QtCore>
#include <QtGui>
#include <climits>
#include <csignal>
#include <fcntl.h>
#include <poll.h>
#include <thread>

#include "compare.h"
#include "facet/clipboard.h"
#include "utils/filedescriptor.h"

namespace Facet = KWin::Facet;
using KWin::FileDescriptor;
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtCriticalMsg)
#undef qCWarning
#define qCWarning(...) QNoDebug()

// What OpenGL says
static struct
{
    QByteArray version;
    int major, minor, flags, profile;
    bool works;
} context;
static const GLubyte *sayString(GLenum) { return reinterpret_cast<const GLubyte *>(context.version.constData()); }
static void sayInteger(GLenum what, GLint *value) { *value = what == GL_CONTEXT_FLAGS ? context.flags : context.profile; }
static bool parseOpenGLVersion(const char *version, int &major, int &minor)
{
    major = context.major, minor = context.minor;
    return qstrcmp(version, "nonsense") != 0;
}
#define glGetString sayString
#define glGetIntegerv sayInteger
struct Context
{
    bool makeCurrent() const { return context.works; }
};
#define CLASS                                       \
    struct EGLPlatformContext                       \
    {                                               \
        const Context *m_eglContext = &theContext;  \
        QSurfaceFormat m_format;                    \
        void updateFormatFromContext();             \
    };
static const Context theContext;

namespace Before
{
CLASS
#include "platform-old.inc"
}
namespace After
{
CLASS
#include "platform-new.inc"
}

static void check(const char *what, bool same)
{
    if (!same && ++differences < 20) {
        printf("%s differs\n", what);
    }
}

struct Ends
{
    FileDescriptor from, to;
    Ends()
    {
        int fds[2];
        if (pipe2(fds, O_CLOEXEC) == 0) {
            from = FileDescriptor(fds[0]), to = FileDescriptor(fds[1]);
        }
    }
};
static QByteArray someData()
{
    QByteArray data(roll(4) ? roll(20000) : roll(3) ? roll(400000) : roll(3), Qt::Uninitialized);
    for (char &byte : data) {
        byte = char(dice());
    }
    return data;
}
static void rest(int microseconds) { std::this_thread::sleep_for(std::chrono::microseconds(microseconds)); }

// Another program that writes, in pieces and with pauses
static QVariant pasted(auto read, const QByteArray &data, int piece, int pause)
{
    Ends ends;
    std::thread program([&, to = std::move(ends.to)] {
        for (qsizetype at = 0; at < data.size();) {
            const ssize_t n = write(to.get(), data.constData() + at, std::min<qsizetype>(piece, data.size() - at));
            if (n <= 0) {
                return;
            }
            at += n, rest(pause);
        }
    });
    const QVariant result = read(std::move(ends.from));
    program.join();
    return result;
}
// Another program that reads, and stops after so much
static QByteArray copied(auto write, const QByteArray &data, int piece, int pause, qsizetype most)
{
    Ends ends;
    QByteArray result;
    std::thread program([&, from = std::move(ends.from)] {
        QByteArray buffer(piece, 0);
        while (result.size() < most) {
            const ssize_t n = read(from.get(), buffer.data(), std::min<qsizetype>(piece, most - result.size()));
            if (n <= 0) {
                return;
            }
            result.append(buffer.constData(), n), rest(pause);
        }
    });
    write(std::move(ends.to), data);
    program.join();
    return result;
}

static double seconds(auto work)
{
    QElapsedTimer timer;
    timer.start();
    work();
    return timer.elapsed() / 1000.0;
}

static void clipboard()
{
    qint64 bytes = 0;
    int cut = 0;
    for (int round = 0; round < 3000; ++round) {
        const QByteArray data = someData();
        const int piece = 1 + roll(roll(2) ? 100000 : 5000), pause = data.size() / piece < 20 ? roll(3) * 40 : 0;
        const QVariant was = pasted(Before::readData, data, piece, pause), now = pasted(After::readData, data, piece, pause);
        check("what is pasted", was == now && was.typeId() == now.typeId() && now.toByteArray() == data);
        const qsizetype most = roll(4) ? LLONG_MAX : roll(int(data.size()) + 1);
        const QByteArray before = copied(Before::writeData, data, piece, pause, most), after = copied(After::writeData, data, piece, pause, most);
        check("what is copied", before == after && after == data.first(std::min(most, data.size())));
        bytes += now.toByteArray().size() + after.size(), cut += most < data.size();
    }
    printf("6000 texts and pictures with %lld bytes, %d times somebody stopped reading\n", qlonglong(bytes), cut);

    // Programs that don't behave
    const auto silent = [](auto read) {
        Ends ends;
        return read(std::move(ends.from));
    };
    check("a program that says nothing", silent(Before::readData) == silent(After::readData) && !silent(After::readData).isValid());
    for (const auto &[piece, pause] : {std::pair(1, 400000), std::pair(65536, 0)}) {
        std::atomic<bool> over = false;
        std::atomic<qint64> sent = 0;
        Ends ends;
        std::thread program([&, to = std::move(ends.to)] {
            const QByteArray data(piece, 'x');
            while (!over && write(to.get(), data.constData(), piece) > 0) {
                sent += piece, rest(pause);
            }
        });
        QVariant result;
        const double time = seconds([&] { result = After::readData(std::move(ends.from)); });
        over = true, program.join();
        printf("a program that never stops, %d bytes at a time: over after %.1f seconds\n", piece, time);
        check("a program that never stops", !result.isValid() && time < 3.5 && sent < 260 << 20);
    }
    Ends ends;
    const double time = seconds([&] { After::writeData(std::move(ends.to), QByteArray(1 << 20, 'x')); });
    printf("a program that doesn't read: over after %.1f seconds\n", time);
    check("a program that doesn't read", time < 6);
}

static void formats()
{
    int core = 0;
    for (int round = 0; round < 1000000; ++round) {
        context = {roll(20) ? "fine" : "nonsense", roll(5), roll(7), roll(2) ? roll(8) : int(dice()), roll(2) ? roll(4) : int(dice()), roll(50) != 0};
        Before::EGLPlatformContext before;
        After::EGLPlatformContext after;
        before.updateFormatFromContext(), after.updateFormatFromContext();
        check("the kind of OpenGL", before.m_format == after.m_format && before.m_format.options() == after.m_format.options());
        core += after.m_format.profile() == QSurfaceFormat::CoreProfile;
    }
    printf("1000000 kinds of OpenGL, %d with a core profile\n", core);
}

int main()
{
    signal(SIGPIPE, SIG_IGN);
    clipboard();
    formats();
    printf("platform: %d differences\n", differences);
    printTimesHeader();
    const QByteArray data(1 << 20, 'x');
    printTimes("a megabyte is pasted", nanoseconds([&] { keep(pasted(Before::readData, data, 65536, 0)); }), nanoseconds([&] { keep(pasted(After::readData, data, 65536, 0)); }));
    printTimes("a megabyte is copied", nanoseconds([&] { keep(copied(Before::writeData, data, 65536, 0, LLONG_MAX)); }), nanoseconds([&] { keep(copied(After::writeData, data, 65536, 0, LLONG_MAX)); }));
    context = {"fine", 3, 2, 0, 1, true};
    printTimes("the kind of OpenGL", nanoseconds([] { Before::EGLPlatformContext one; one.updateFormatFromContext(); keep(one.m_format); }), nanoseconds([] { After::EGLPlatformContext one; one.updateFormatFromContext(); keep(one.m_format); }));
    return differences != 0;
}
