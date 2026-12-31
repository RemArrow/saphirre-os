// Compares how KWin's original and our code put together programs for the graphics card: the files that they include, what
// they become for old and new versions of OpenGL ES, which parts are switched on, which one is bound, and all numbers that
// they get for colours and colour profiles. Both work with a made-up OpenGL and the same types for colours, which have
// comparisons of their own.
#include "opengl.h"

#include "core/colorlut3d.h"
#include "core/colorpipeline.h"
#include "core/colorspace.h"
#include "core/colortransformation.h"
#include "facet/color.h"
#include "facet/shader.h"
#include "utils/version.h"

#include <QColor>
#include <QMatrix3x3>
#include <QMatrix4x4>
#include <QStack>
#include <numeric>
#include <QVector2D>
#include <QVector3D>
#include <QVector4D>

Q_LOGGING_CATEGORY(KWIN_OPENGL, "opengl")

#undef Q_ASSERT
#define Q_ASSERT(condition)

#undef glCreateProgram
#undef glDeleteProgram
#undef glLinkProgram
#undef glGetProgramiv
#undef glGetProgramInfoLog
#undef glCreateShader
#undef glShaderSource
#undef glCompileShader
#undef glGetShaderiv
#undef glGetShaderInfoLog
#undef glAttachShader
#undef glDeleteShader
#undef glBindAttribLocation
#undef glUseProgram
#undef glGetUniformLocation
#undef glUniform1f
#undef glUniform1i
#undef glUniform3i
#undef glUniform4f
#undef glUniform2fv
#undef glUniform3fv
#undef glUniform4fv
#undef glUniformMatrix3fv
#undef glUniformMatrix4fv
#undef glGetAttribLocation
#undef glVertexAttrib1f
#undef glActiveTexture
#undef glBindTexture
#define glDeleteProgram(...) told("delete program", __VA_ARGS__)
#define glLinkProgram(...) told("link", __VA_ARGS__)
#define glCompileShader(...) told("compile", __VA_ARGS__)
#define glAttachShader(...) told("attach", __VA_ARGS__)
#define glDeleteShader(...) told("delete shader", __VA_ARGS__)
#define glBindAttribLocation(program, index, name) told("bind attribute", program, index, std::string(name))
#define glUseProgram(...) told("use", __VA_ARGS__)
#define glUniform1f(location, value) told("float", location, exact(value))
#define glUniform1i(...) told("int", __VA_ARGS__)
#define glUniform3i(...) told("3 ints", __VA_ARGS__)
#define glUniform4f(location, a, b, c, d) told("4 floats", location, exact(a), exact(b), exact(c), exact(d))
#define glUniform2fv(location, count, values) told("floats", location, contents(values, 8))
#define glUniform3fv(location, count, values) told("floats", location, contents(values, 12))
#define glUniform4fv(location, count, values) told("floats", location, contents(values, 16))
#define glUniformMatrix3fv(location, count, turned, values) told("floats", location, contents(values, 36))
#define glUniformMatrix4fv(location, count, turned, values) told("floats", location, contents(values, 64))
#define glVertexAttrib1f(location, value) told("attribute", location, exact(value))
#define glActiveTexture(...) told("texture unit", __VA_ARGS__)
#define glBindTexture(...) told("bind texture", __VA_ARGS__)

static std::string exact(float value) { return contents(&value, sizeof(value)); }
static GLuint glCreateProgram()
{
    told("program", ++card->names);
    return card->names;
}
static GLuint glCreateShader(GLenum type)
{
    told("shader", type, ++card->names);
    return card->names;
}
static void glShaderSource(GLuint shader, int, const char **text, const int *) { told("source", shader, std::string(*text)); }
static void glGetShaderiv(GLuint, GLenum what, int *value) { *value = what == GL_COMPILE_STATUS ? !card->lucky(12) : 1 + card->luck() % 8; }
static void glGetProgramiv(GLuint, GLenum what, int *value) { *value = what == GL_LINK_STATUS ? !card->lucky(12) : 1 + card->luck() % 8; }
static void glGetShaderInfoLog(GLuint, int most, int *length, char *text)
{
    *length = card->luck() % most;
    std::memset(text, 'x', *length);
}
static void glGetProgramInfoLog(GLuint program, int most, int *length, char *text) { glGetShaderInfoLog(program, most, length, text); }
// Some programs don't use all of them.
static int placeOf(GLuint program, const char *name)
{
    const int place = std::hash<std::string_view>()(name) % 1000;
    return (place + program) % 9 == 0 ? -1 : place;
}
static int glGetUniformLocation(GLuint program, const char *name) { return placeOf(program, name); }
static int glGetAttribLocation(GLuint program, const char *name) { return placeOf(program, name); }

namespace KWin
{

// Curves and tables that need no colour library, each with a number of its own.
class ColorPipelineStage
{
};
static std::map<const void *, int> numbers;
ColorTransformation::ColorTransformation(std::vector<std::unique_ptr<ColorPipelineStage>> &&stages)
    : m_pipeline(nullptr)
    , m_stages(std::move(stages))
{
}
ColorTransformation::~ColorTransformation() = default;
QVector3D ColorTransformation::transform(QVector3D in) const
{
    const float number = numbers[this];
    return in * (1 / (1 + number)) + QVector3D(0.1f * number, 0, in.x() * in.y());
}
ColorLUT3D::ColorLUT3D(std::unique_ptr<ColorTransformation> &&transformation, size_t xSize, size_t ySize, size_t zSize)
    : m_transformation(std::move(transformation))
    , m_xSize(xSize)
    , m_ySize(ySize)
    , m_zSize(zSize)
{
}
size_t ColorLUT3D::xSize() const { return m_xSize; }
size_t ColorLUT3D::ySize() const { return m_ySize; }
size_t ColorLUT3D::zSize() const { return m_zSize; }
QVector3D ColorLUT3D::sample(const QVector3D &in) { return in; }
QVector3D ColorLUT3D::sample(size_t x, size_t y, size_t z) { return QVector3D(x, y, z) * numbers[this]; }

struct IccProfile
{
    std::shared_ptr<ColorTransformation> video, inverse;
    std::optional<ColorPipeline> perceptual, relative;
    QMatrix4x4 matrix;
    bool isMicrosofts = false;
    Colorimetry colors = Colorimetry::BT709;
    const std::shared_ptr<ColorTransformation> &vcgt() const { return video; }
    const std::shared_ptr<ColorTransformation> &inverseTransferFunction() const { return inverse; }
    const ColorPipeline *BToATag(RenderingIntent intent) const
    {
        const auto &tag = intent == RenderingIntent::Perceptual ? perceptual : relative;
        return tag ? &*tag : nullptr;
    }
    const QMatrix4x4 &mhc2Matrix() const { return matrix; }
    const Colorimetry &colorimetry() const { return colors; }
    bool hasMHC2Tag() const { return isMicrosofts; }
    static inline const ColorDescription s_connectionSpace{Colorimetry(XYZ{0.4, 0.2, 0.02}, XYZ{0.36, 0.72, 0.12}, XYZ{0.18, 0.07, 0.95}, XYZ{0.9642, 1, 0.8249}), TransferFunction(TransferFunction::linear, 0, 1), 1, 0, 1, 1};
};

struct GlLookUpTable
{
    unsigned name;
    size_t length;
    size_t size() const { return length; }
    void bind() { told("bind curves", name); }
    static std::unique_ptr<GlLookUpTable> create(const std::function<QVector3D(size_t)> &curves, size_t size)
    {
        std::vector<QVector3D> values;
        for (size_t i = 0; i < size; ++i) {
            values.push_back(curves(i));
        }
        told("curves", ++card->names, size, contents(values.data(), size * sizeof(QVector3D)));
        return card->lucky(30) ? nullptr : std::make_unique<GlLookUpTable>(card->names, size);
    }
};
struct GlLookUpTable3D
{
    unsigned name;
    size_t x, y, z;
    size_t xSize() const { return x; }
    size_t ySize() const { return y; }
    size_t zSize() const { return z; }
    void bind() { told("bind table", name); }
    static std::unique_ptr<GlLookUpTable3D> create(const std::function<QVector3D(size_t, size_t, size_t)> &table, size_t x, size_t y, size_t z)
    {
        std::vector<QVector3D> values;
        for (size_t i = 0; i < x * y * z; ++i) {
            values.push_back(table(i % x, i / x % y, i / x / y));
        }
        told("table", ++card->names, x, y, z, contents(values.data(), values.size() * sizeof(QVector3D)));
        return card->lucky(30) ? nullptr : std::make_unique<GlLookUpTable3D>(card->names, x, y, z);
    }
};

}

#define MADE_UP \
    enum VertexAttributeType { VA_Position = 0, VA_TexCoord = 1 }; \
    class ShaderManager; \
    class EglContext \
    { \
    public: \
        Version version; \
        ShaderManager *manager = nullptr; \
        static inline EglContext *current = nullptr; \
        static EglContext *currentContext() { return current; } \
        bool isCompatibleWith(EglContext *) const { return true; } \
        Version glslVersion() const { return version; } \
        ShaderManager *shaderManager() const { return manager; } \
        void glGetnUniformfv(GLuint program, int location, int size, float *values) \
        { \
            told("get", program, location, size); \
            std::iota(values, values + 16, location); \
        } \
    };

namespace KWin::Original
{
MADE_UP
#include "shaders-old-types.inc"
#include "shaders-old.inc"
}
namespace KWin
{
MADE_UP
#include "shaders-new-types.inc"
#include "shaders-new.inc"
}
using namespace KWin;

static std::string randomText(int lines)
{
    static const char *const starts[] = {"#version 140", "in vec2 a;", "out vec4 fragColor;", "in ", "out ", "input", " in vec2 b;", "", "void main() {", "#include", "#include \"", "#include \"\"",
                                         "#include <f1>", "#include \"f1\" ", "#versio", "\tout vec2 c;", "inout", "#include \"nothing\""};
    std::string text;
    for (; lines > 0; --lines) {
        if (roll(4) == 0) {
            text += "#include \"f" + std::to_string(roll(12)) + "\"";
        } else {
            text += starts[roll(roll(8) ? 9 : 18)];
        }
        text += lines > 1 || roll(2) ? "\n" : "";
    }
    return text;
}

static void write(const QString &name, const std::string &text)
{
    QFile file(QStringLiteral("files/") + name);
    if (!file.open(QIODevice::WriteOnly) || file.write(text.data(), text.size()) != qint64(text.size())) {
        abort();
    }
}

static TransferFunction randomCurve()
{
    const auto type = TransferFunction::Type(roll(6));
    return roll(2) ? TransferFunction(type) : TransferFunction(type, roll(2) * roll(0.0, 1.0), roll(50.0, 10000.0));
}
static const Colorimetry &randomColors()
{
    static const Colorimetry all[] = {Colorimetry::BT709, Colorimetry::BT2020, Colorimetry::DCIP3, Colorimetry::AdobeRGB, Colorimetry::NTSC};
    return all[roll(5)];
}
static std::shared_ptr<ColorDescription> randomDescription()
{
    const auto maybe = [](double from, double to) { return roll(3) ? std::optional(roll(from, to)) : std::nullopt; };
    return std::make_shared<ColorDescription>(randomColors(), randomCurve(), roll(50.0, 500.0), roll(0.0, 0.5), maybe(50, 600), maybe(80, 4000), randomColors(), randomColors());
}
static std::shared_ptr<ColorTransformation> randomCurves()
{
    auto curves = std::make_shared<ColorTransformation>(std::vector<std::unique_ptr<ColorPipelineStage>>());
    numbers[curves.get()] = roll(1000);
    return curves;
}
static ColorPipeline randomSteps()
{
    ColorPipeline steps;
    const auto add = [&](ColorOp::Operation &&operation) { steps.ops.push_back(ColorOp{.input = {}, .operation = std::move(operation), .output = {}}); };
    const auto table = [] {
        auto table = std::make_shared<ColorLUT3D>(nullptr, 1 + roll(5), 1 + roll(5), 1 + roll(5));
        numbers[table.get()] = roll(1000);
        return table;
    };
    const bool isUsual = roll(4);
    for (int part = 0; part < 5; ++part) {
        if (roll(3)) {
            switch (isUsual ? part : roll(8)) {
            case 1:
                roll(2) ? add(ColorMatrix(QMatrix4x4(1, 2, roll(5), 0, 0, 3, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1))) : add(ColorMultiplier(QVector3D(roll(5), 2, 3)));
                break;
            case 3:
                add(table());
                break;
            case 5:
                add(ColorTransferFunction(randomCurve()));
                break;
            case 6:
                add(ColorClamp(0, 1));
                break;
            default:
                add(randomCurves());
            }
        }
    }
    return steps;
}
static std::shared_ptr<IccProfile> randomProfile()
{
    auto profile = std::make_shared<IccProfile>();
    if (roll(2)) {
        profile->video = randomCurves();
    }
    profile->inverse = randomCurves();
    if (roll(3)) {
        profile->perceptual = randomSteps();
        profile->relative = randomSteps();
    }
    profile->isMicrosofts = roll(3) == 0;
    if (profile->isMicrosofts && roll(3)) {
        profile->matrix.scale(1.1, 0.9, roll(3));
    }
    profile->colors = randomColors();
    return profile;
}

template<typename Context, typename Manager, typename Shader, typename Icc, typename Traits>
struct Side
{
    Card gl;
    Context context;
    std::unique_ptr<Manager> manager;
    std::vector<std::unique_ptr<Shader>> shaders;
    std::unique_ptr<Icc> icc;

    void use() { card = &gl, Context::current = &context; }
    Side(unsigned seed, const Version &version)
    {
        gl.luck.seed(seed);
        context.version = version;
        use();
        manager = std::make_unique<Manager>();
        context.manager = manager.get();
    }
    ~Side()
    {
        use();
        manager.reset(), icc.reset(), shaders.clear();
        Context::current = nullptr, card = nullptr;
    }
    void keepShader(std::unique_ptr<Shader> &&shader)
    {
        told(shader ? "made" : "failed");
        if (shader) {
            shaders.push_back(std::move(shader));
        }
    }
    void load(int way, unsigned traits, const QByteArray &vertices, const QByteArray &pixels)
    {
        use();
        if (way == 0) {
            keepShader(manager->loadShaderFromCode(vertices, pixels));
        } else if (way == 1) {
            keepShader(manager->generateCustomShader(Traits::fromInt(traits), vertices, pixels));
        } else {
            keepShader(manager->generateShaderFromFile(Traits::fromInt(traits), QString::fromUtf8(vertices), QString::fromUtf8(pixels)));
        }
    }
    void deeper(const QByteArray &text, GLenum type, int depth)
    {
        use();
        if (shaders.empty()) {
            return;
        }
        const auto result = shaders[0]->preprocess(text, type, depth);
        told("prepared", result ? result->toStdString() : "nothing");
    }
    void stack(int what, unsigned traits)
    {
        use();
        if (what == 0) {
            told("pushed", manager->pushShader(Traits::fromInt(traits)) != nullptr);
        } else if (what == 1 && !shaders.empty()) {
            manager->pushShader(shaders[traits % shaders.size()].get());
        } else {
            manager->popShader();
        }
        told("bound", manager->isShaderBound(), manager->getBoundShader() ? manager->getBoundShader()->m_program : 0);
    }
    void colors(const std::shared_ptr<ColorDescription> &from, const std::shared_ptr<ColorDescription> &to, RenderingIntent intent)
    {
        use();
        for (const auto &shader : shaders) {
            shader->setColorspaceUniforms(from, to, intent);
        }
    }
    void profile(const std::shared_ptr<IccProfile> &profile, const std::shared_ptr<ColorDescription> &input, const Colorimetry &wire, TransferFunction::Type curve, RenderingIntent intent)
    {
        use();
        if (!icc) {
            icc = Icc::create();
        }
        if (icc) {
            icc->setUniforms(profile, input, wire, curve, intent);
        }
    }
};
using Before = Side<Original::EglContext, Original::ShaderManager, Original::GLShader, Original::IccShader, Original::ShaderTraits>;
using After = Side<KWin::EglContext, KWin::ShaderManager, KWin::GLShader, KWin::IccShader, KWin::ShaderTraits>;

// Two mistakes that the original makes and compare.sh takes out of it: a shader whose text includes a file that isn't there was
// never deleted, and a colour profile that comes back after none was drawn without its curves and tables.
template<typename Side>
static int mistakes()
{
    Side side(1, Version(3, 0));
    const auto count = [&](const char *start) { return std::ranges::count_if(side.gl.log, [&](const std::string &line) { return line.starts_with(start); }); };
    side.load(0, 0, "#include \"none\"\n", "");
    side.load(0, 0, "void main() {\n", "#include \"none\"\n");
    const bool stays = count("shader ") != count("delete shader ");

    auto profile = std::make_shared<IccProfile>();
    profile->inverse = randomCurves();
    const auto input = std::make_shared<ColorDescription>(Colorimetry::BT709, TransferFunction(TransferFunction::gamma22), 200, 0, 200, 200);
    const auto draw = [&](const std::shared_ptr<IccProfile> &profile) {
        const size_t start = side.gl.log.size();
        side.profile(profile, input, Colorimetry::BT709, TransferFunction::gamma22, RenderingIntent::Perceptual);
        return std::ranges::count_if(side.gl.log.begin() + start, side.gl.log.end(), [](const std::string &line) { return line.starts_with("bind curves "); });
    };
    for (int i = 0; i < 1000 && !draw(profile); ++i) { } // until no part of it fails by chance
    draw(nullptr);
    const bool forgets = !draw(profile) && !draw(profile) && !draw(profile);
    return stays + 2 * forgets;
}

int main(int argc, char **argv)
{
    const int rounds = argc > 1 ? atoi(argv[1]) : 1500;
    listen();
    QLoggingCategory::setFilterRules(QStringLiteral("opengl.debug=true"));
    const int old = mistakes<Before>(), now = mistakes<After>();
    printf("mistakes: %d in the original, %d in ours\n", old, now);
    differences += now != 0;
    int calls = 0, made = 0, deep = 0, missing = 0, profiles = 0, refused = 0;
    for (int round = 0; round < rounds; ++round) {
        // Few of them include others, or there would be no end to it.
        for (int i = 0; i < 12; ++i) {
            write(QStringLiteral("f%1").arg(i), i == 0 && roll(4) == 0 ? "#include \"f0\"\n" : i > 6 ? randomText(roll(4)) : i > 3 ? "in vec2 deep;\n\nout x;" : "");
        }
        numbers.clear();
        Original::s_disableTonemapping = KWin::s_disableTonemapping = roll(8) == 0;
        const Version version(1 + roll(3), roll(4) * 10);
        const unsigned seed = dice();
        {
            Before before(seed, version);
            After after(seed, version);
            const auto both = [&](auto &&work) { work(before), work(after); };
            std::vector<std::shared_ptr<IccProfile>> all;
            std::vector<std::shared_ptr<ColorDescription>> descriptions;
            for (int i = 0; i < 3; ++i) {
                all.push_back(randomProfile());
                descriptions.push_back(randomDescription());
            }
            all.push_back(nullptr);
            for (int step = 5 + roll(25); step > 0; --step) {
                const unsigned traits = dice() % 512;
                switch (roll(6)) {
                case 0:
                case 1: {
                    const int way = roll(3);
                    const auto source = [way] {
                        const char *const names[] = {"files/f5", "files/f7", "files/none", "files/f0", "files/base.vert"};
                        return roll(4) == 0 ? QByteArray() : way == 2 ? QByteArray(names[roll(5)]) : QByteArray::fromStdString(randomText(roll(12)));
                    };
                    both([&, vertices = source(), pixels = source()](auto &side) { side.load(way, traits, vertices, pixels); });
                    break;
                }
                case 2:
                    both([&, text = QByteArray::fromStdString(randomText(5)), type = roll(2) ? GL_VERTEX_SHADER : GL_FRAGMENT_SHADER, depth = roll(14)](auto &side) { side.deeper(text, type, depth); });
                    break;
                case 3:
                    both([&, what = roll(3), few = roll(2) ? traits : 1u << roll(3)](auto &side) { side.stack(what, few); });
                    break;
                case 4:
                    both([&, from = randomDescription(), to = randomDescription(), intent = RenderingIntent(roll(4))](auto &side) { side.colors(from, to, intent); });
                    break;
                case 5: {
                    const auto &profile = all[roll(4)];
                    const auto curve = TransferFunction::Type(roll(6));
                    if (!profile && curve == TransferFunction::PerceptualQuantizer) {
                        break; // Nobody asks for that, and the original crashes.
                    }
                    both([&, input = descriptions[roll(3)], intent = RenderingIntent(roll(4)), wire = randomColors()](auto &side) { side.profile(profile, input, wire, curve, intent); });
                    ++profiles;
                    break;
                }
                }
            }
            both([](auto &side) { side.use(); });
            before.use();
            compareLogs("shaders", before.gl, after.gl);
            const auto count = [&](const char *start) { return std::ranges::count_if(before.gl.log, [&](const std::string &line) { return line.starts_with(start); }); };
            calls += before.gl.log.size();
            made += count("made");
            deep += count("message shader has too many");
            missing += count("message failed to read include");
            refused += count("message Couldn't represent");
        }
    }
    printf("%d rounds, %d calls, %d programs, %d with too many files in files, %d with missing files, %d times a colour profile, %d of them too complicated\n%d differ\n", rounds, calls, made, deep, missing,
           profiles, refused, differences);

    printTimesHeader();
    Before before(3, Version(3, 0));
    After after(3, Version(3, 0));
    const auto from = std::make_shared<ColorDescription>(Colorimetry::BT2020, TransferFunction(TransferFunction::HLG), 203, 0, 1000, 1000);
    const auto to = std::make_shared<ColorDescription>(Colorimetry::BT709, TransferFunction(TransferFunction::BT1886), 100, 0, 100, 100);
    const auto quiet = [](auto &side) {
        side.use();
        side.gl.writes = false;
        while (side.shaders.empty()) {
            side.load(1, 0x1ff, "", "");
        }
        side.shaders.resize(1);
    };
    quiet(before), quiet(after);
    const auto time = [&](const char *name, auto &&work) { printTimes(name, nanoseconds([&] { before.use(), work(before); }), nanoseconds([&] { after.use(), work(after); })); };
    time("a program with all parts", [](auto &side) { side.load(1, 0x1ff, "", ""), side.shaders.resize(1); });
    time("numbers for colours", [&](auto &side) { side.shaders[0]->setColorspaceUniforms(from, to, RenderingIntent::Perceptual); });
    return differences != 0;
}
