/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2012 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2018 David Edmundson <davidedmundson@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-2.0-or-later
*/

#include "scriptedeffect.h"
#include "opengl/glshader.h"
#include "opengl/glshadermanager.h"
#include "scripting_logging.h"
#include "workspace_wrapper.h"

#include "core/output.h"
#include "effect/effecthandler.h"
#include "facet/scripting.h"
#include "screenedge.h"
#include "workspace.h"
// KDE
#include <KConfigGroup>
#include <KPluginMetaData>
#include <kconfigloader.h>
// Qt
#include <QFile>
#include <QJSEngine>
#include <QList>
#include <QStandardPaths>

Q_DECLARE_METATYPE(KSharedConfigPtr)

namespace KWin
{

struct AnimationSettings
{
    Facet::ScriptedAnimation animation;
    QJSValue from;
    QJSValue to;
    qint64 frozenTime = -1;
    uint metaData = 0;
};

AnimationSettings animationSettingsFromObject(const QJSValue &object)
{
    using Facet::ScriptedAnimation;
    AnimationSettings settings;
    ScriptedAnimation &animation = settings.animation;
    settings.to = object.property(QStringLiteral("to"));
    settings.from = object.property(QStringLiteral("from"));

    const auto number = [&](const QString &name, uint32_t bit, auto &value) {
        if (const QJSValue given = object.property(name); given.isNumber()) {
            value = given.toInt();
            animation.said |= bit;
        }
    };
    const auto flag = [&](const QString &name, uint32_t bit, bool &value) {
        if (const QJSValue given = object.property(name); given.isBool()) {
            value = given.toBool();
            animation.said |= bit;
        }
    };
    number(QStringLiteral("duration"), ScriptedAnimation::Duration, animation.duration);
    number(QStringLiteral("delay"), ScriptedAnimation::Delay, animation.delay);
    number(QStringLiteral("curve"), ScriptedAnimation::Curve, animation.curve);
    number(QStringLiteral("type"), ScriptedAnimation::Attribute, animation.attribute);
    flag(QStringLiteral("fullScreen"), ScriptedAnimation::FullScreen, animation.fullScreen);
    flag(QStringLiteral("keepAlive"), ScriptedAnimation::KeepAlive, animation.keepAlive);
    number(QStringLiteral("frozenTime"), 0, settings.frozenTime);
    number(QStringLiteral("fragmentShader"), ScriptedAnimation::Shader, animation.shader);

    static const std::pair<AnimationEffect::MetaType, QString> metaTypes[] = {
        {AnimationEffect::SourceAnchor, QStringLiteral("sourceAnchor")},
        {AnimationEffect::TargetAnchor, QStringLiteral("targetAnchor")},
        {AnimationEffect::RelativeSourceX, QStringLiteral("relativeSourceX")},
        {AnimationEffect::RelativeSourceY, QStringLiteral("relativeSourceY")},
        {AnimationEffect::RelativeTargetX, QStringLiteral("relativeTargetX")},
        {AnimationEffect::RelativeTargetY, QStringLiteral("relativeTargetY")},
        {AnimationEffect::Axis, QStringLiteral("axis")},
    };
    for (const auto &[type, name] : metaTypes) {
        if (const QJSValue given = object.property(name); given.isNumber()) {
            AnimationEffect::setMetaData(type, given.toInt(), settings.metaData);
        }
    }

    return settings;
}

static KWin::FPx2 fpx2FromScriptValue(const QJSValue &value)
{
    if (value.isNull()) {
        return FPx2();
    }
    if (value.isNumber()) {
        return FPx2(value.toNumber());
    }
    if (value.isObject()) {
        const QJSValue value1 = value.property(QStringLiteral("value1"));
        const QJSValue value2 = value.property(QStringLiteral("value2"));
        if (!value1.isNumber() || !value2.isNumber()) {
            qCDebug(KWIN_SCRIPTING) << "Cannot cast scripted FPx2 to C++";
            return FPx2();
        }
        return FPx2(value1.toNumber(), value2.toNumber());
    }
    return FPx2();
}

ScriptedEffect *ScriptedEffect::create(const KPluginMetaData &effect)
{
    const QString name = effect.pluginId();
    const QString scriptFile = QStandardPaths::locate(QStandardPaths::GenericDataLocation, QLatin1StringView("kwin/effects/") + name + QLatin1StringView("/contents/code/main.js"));
    if (scriptFile.isEmpty()) {
        qCDebug(KWIN_SCRIPTING) << "Could not locate effect script" << name;
        return nullptr;
    }

    return ScriptedEffect::create(name, scriptFile, effect.value(QStringLiteral("X-KDE-Ordering"), 0), effect.value(QStringLiteral("X-KWin-Exclusive-Category")));
}

ScriptedEffect *ScriptedEffect::create(const QString &effectName, const QString &pathToScript, int chainPosition, const QString &exclusiveCategory)
{
    ScriptedEffect *effect = new ScriptedEffect();
    effect->m_exclusiveCategory = exclusiveCategory;
    if (!effect->init(effectName, pathToScript)) {
        delete effect;
        return nullptr;
    }
    effect->m_chainPosition = chainPosition;

    return effect;
}

bool ScriptedEffect::supported()
{
    return effects->animationsSupported();
}

ScriptedEffect::ScriptedEffect()
    : AnimationEffect()
    , m_engine(new QJSEngine(this))
    , m_hooks(ScriptHooks::Kind::Effect, this, m_engine, "borderActivated")
    , m_scriptFile(QString())
    , m_config(nullptr)
    , m_chainPosition(0)
{
    Q_ASSERT(effects);
    connect(effects, &EffectsHandler::activeFullScreenEffectChanged, this, [this]() {
        Effect *fullScreenEffect = effects->activeFullScreenEffect();
        if (fullScreenEffect == m_activeFullScreenEffect) {
            return;
        }
        if (m_activeFullScreenEffect == this || fullScreenEffect == this) {
            const QPointer<ScriptedEffect> self(this);
            Q_EMIT isActiveFullScreenEffectChanged();
            if (!self) {
                return; // The script has unloaded it.
            }
        }
        m_activeFullScreenEffect = fullScreenEffect;
    });
}

ScriptedEffect::~ScriptedEffect()
{
    // The script itself can have unloaded the effect, and then the engine is still in the middle of that call. It doesn't
    // get to do anything else.
    m_engine->setInterrupted(true);
    m_engine->setParent(nullptr);
    m_engine->deleteLater();
}

bool ScriptedEffect::init(const QString &effectName, const QString &pathToScript)
{
    qRegisterMetaType<QJSValueList>();
    qRegisterMetaType<QList<KWin::EffectWindow *>>();

    QFile scriptFile(pathToScript);
    if (!scriptFile.open(QIODevice::ReadOnly)) {
        qCDebug(KWIN_SCRIPTING) << "Could not open script file: " << pathToScript;
        return false;
    }
    m_effectName = effectName;
    m_scriptFile = pathToScript;

    // does the effect contain an KConfigXT file?
    const QString kconfigXTFile = QStandardPaths::locate(QStandardPaths::GenericDataLocation, QLatin1StringView("kwin/effects/") + m_effectName + QLatin1StringView("/contents/config/main.xml"));
    if (!kconfigXTFile.isNull()) {
        KConfigGroup cg = QCoreApplication::instance()->property("config").value<KSharedConfigPtr>()->group(QStringLiteral("Effect-%1").arg(m_effectName));
        QFile xmlFile(kconfigXTFile);
        m_config = new KConfigLoader(cg, &xmlFile, this);
        m_config->load();
    }

    m_engine->installExtensions(QJSEngine::ConsoleExtension);

    QJSValue globalObject = m_engine->globalObject();

    QJSValue effectsObject = m_engine->newQObject(effects);
    QJSEngine::setObjectOwnership(effects, QJSEngine::CppOwnership);
    globalObject.setProperty(QStringLiteral("effects"), effectsObject);

    QJSValue selfObject = m_engine->newQObject(this);
    QJSEngine::setObjectOwnership(this, QJSEngine::CppOwnership);
    globalObject.setProperty(QStringLiteral("effect"), selfObject);

    globalObject.setProperty(QStringLiteral("Effect"),
                             m_engine->newQMetaObject(&ScriptedEffect::staticMetaObject));
    globalObject.setProperty(QStringLiteral("KWin"),
                             m_engine->newQMetaObject(&QtScriptWorkspaceWrapper::staticMetaObject));
    globalObject.setProperty(QStringLiteral("Globals"),
                             m_engine->newQMetaObject(&KWin::staticMetaObject));
    globalObject.setProperty(QStringLiteral("QEasingCurve"),
                             m_engine->newQMetaObject(&QEasingCurve::staticMetaObject));

    static const QStringList globalProperties{
        QStringLiteral("animationTime"),
        QStringLiteral("displayWidth"),
        QStringLiteral("displayHeight"),

        QStringLiteral("registerShortcut"),
        QStringLiteral("registerScreenEdge"),
        QStringLiteral("registerRealtimeScreenEdge"),
        QStringLiteral("registerTouchScreenEdge"),
        QStringLiteral("unregisterScreenEdge"),
        QStringLiteral("unregisterTouchScreenEdge"),

        QStringLiteral("animate"),
        QStringLiteral("set"),
        QStringLiteral("retarget"),
        QStringLiteral("freezeInTime"),
        QStringLiteral("redirect"),
        QStringLiteral("complete"),
        QStringLiteral("cancel"),
        QStringLiteral("addShader"),
        QStringLiteral("setUniform"),
    };

    for (const QString &propertyName : globalProperties) {
        globalObject.setProperty(propertyName, selfObject.property(propertyName));
    }

    const QJSValue result = m_engine->evaluate(QString::fromUtf8(scriptFile.readAll()));

    if (result.isError()) {
        qCWarning(KWIN_SCRIPTING, "%s:%d: error: %s", qPrintable(scriptFile.fileName()),
                  result.property(QStringLiteral("lineNumber")).toInt(),
                  qPrintable(result.property(QStringLiteral("message")).toString()));
        return false;
    }

    return true;
}

void ScriptedEffect::animationEnded(KWin::EffectWindow *w, Attribute a, uint meta)
{
    AnimationEffect::animationEnded(w, a, meta);
    Q_EMIT animationEnded(w, 0);
}

QString ScriptedEffect::pluginId() const
{
    return m_effectName;
}

bool ScriptedEffect::isActiveFullScreenEffect() const
{
    return effects->activeFullScreenEffect() == this;
}

QList<int> ScriptedEffect::touchEdgesForAction(const QString &action) const
{
    QList<int> ret;
    if (m_exclusiveCategory == QLatin1StringView("show-desktop") && action == QLatin1StringView("show-desktop")) {
        for (const auto b : {ElectricTop, ElectricRight, ElectricBottom, ElectricLeft}) {
            if (workspace()->screenEdges()->actionForTouchBorder(b) == ElectricActionShowDesktop) {
                ret.append(b);
            }
        }
        return ret;
    } else {
        if (!m_config) {
            return ret;
        }
        return m_config->property(QStringLiteral("TouchBorderActivate") + action).value<QList<int>>();
    }
}

QJSValue ScriptedEffect::animate_helper(const QJSValue &object, AnimationType animationType)
{
    QJSValue windowProperty = object.property(QStringLiteral("window"));
    if (!windowProperty.isObject()) {
        m_engine->throwError(QStringLiteral("Window property missing in animation options"));
        return QJSValue();
    }

    EffectWindow *window = qobject_cast<EffectWindow *>(windowProperty.toQObject());
    if (!isThere(window)) {
        return QJSValue();
    }

    AnimationSettings global = animationSettingsFromObject(object);
    QList<AnimationSettings> settings;
    // Whether an animation can end. If not, the script hears about it.
    const auto complete = [this](AnimationSettings &one, const AnimationSettings *all) {
        switch (Facet::facet_script_complete(one.animation, all ? &all->animation : nullptr)) {
        case Facet::ScriptedLack::Nothing:
            return true;
        case Facet::ScriptedLack::Attribute:
            m_engine->throwError(QStringLiteral("Type property missing in animation options"));
            return false;
        case Facet::ScriptedLack::Duration:
            m_engine->throwError(QStringLiteral("Duration property missing in animation options"));
            return false;
        }
        Q_UNREACHABLE();
    };

    QJSValue animations = object.property(QStringLiteral("animations")); // array
    if (!animations.isUndefined()) {
        if (!animations.isArray()) {
            m_engine->throwError(QStringLiteral("Animations provided but not an array"));
            return QJSValue();
        }

        const int length = static_cast<int>(animations.property(QStringLiteral("length")).toInt());
        for (int i = 0; i < length; ++i) {
            QJSValue value = animations.property(QString::number(i));
            if (value.isObject()) {
                AnimationSettings s = animationSettingsFromObject(value);
                if (!complete(s, &global)) {
                    return QJSValue();
                }

                if (s.animation.attribute == ShaderUniform && s.animation.said & Facet::ScriptedAnimation::Shader) {
                    auto uniformProperty = value.property(QStringLiteral("uniform")).toString();
                    auto shader = findShader(s.animation.shader);
                    if (!shader) {
                        m_engine->throwError(QStringLiteral("Shader for given shaderId not found"));
                        return {};
                    }
                    if (!effects->makeOpenGLContextCurrent()) {
                        m_engine->throwError(QStringLiteral("Failed to make OpenGL context current"));
                        return {};
                    }
                    ShaderBinder binder{shader};
                    s.metaData = shader->uniformLocation(uniformProperty.toUtf8().constData());
                }

                settings << s;
            }
        }
    }

    // If it isn't a whole animation, it's only there to complete the others.
    if (settings.isEmpty() && !complete(global, nullptr)) {
        return QJSValue();
    } else if (Facet::facet_script_complete(global.animation, nullptr) == Facet::ScriptedLack::Nothing) {
        settings.prepend(global);
    }

    const QPointer<ScriptedEffect> self(this); // The script can unload it when an animation gets the whole screen.
    QJSValue array = m_engine->newArray(settings.length());
    for (int i = 0; i < settings.count(); i++) {
        const auto &[animation, from, to, frozenTime, metaData] = settings[i];
        const auto start = [&](auto... options) {
            return animationType == AnimationType::Set ? set(options...) : animate(options...);
        };
        const int animationId = start(window, AnimationEffect::Attribute(animation.attribute), animation.duration, to, from, metaData, animation.curve,
                                      animation.delay, animation.fullScreen, animation.keepAlive, animation.shader);
        if (!self) {
            return QJSValue();
        }
        if (frozenTime >= 0) {
            freezeInTime(animationId, frozenTime);
        }
        array.setProperty(i, animationId);
    }

    return array;
}

// How far it is gets divided by the time it takes, so it always takes some.
static std::chrono::milliseconds timeFor(int wish)
{
    return std::chrono::milliseconds(std::max(wish, 1));
}

static QEasingCurve easingCurve(int curve)
{
    QEasingCurve qec;
    if (curve >= 0 && curve < QEasingCurve::Custom) {
        qec.setType(static_cast<QEasingCurve::Type>(curve));
    } else if (curve == ScriptedEffect::GaussianCurve) {
        qec.setCustomType(AnimationEffect::qecGaussian);
    }
    return qec;
}

// A script can hand over none, for example the active window when nothing is active.
bool ScriptedEffect::isThere(EffectWindow *window) const
{
    if (!window) {
        m_engine->throwError(QStringLiteral("Window property references invalid window"));
    }
    return window;
}

quint64 ScriptedEffect::animate(KWin::EffectWindow *window, KWin::AnimationEffect::Attribute attribute,
                                int ms, const QJSValue &to, const QJSValue &from, uint metaData, int curve,
                                int delay, bool fullScreen, bool keepAlive, uint shaderId)
{
    if (!isThere(window)) {
        return 0;
    }
    return AnimationEffect::animate(window, attribute, metaData, timeFor(ms), fpx2FromScriptValue(to), easingCurve(curve),
                                    delay, fpx2FromScriptValue(from), fullScreen, keepAlive, findShader(shaderId));
}

QJSValue ScriptedEffect::animate(const QJSValue &object)
{
    return animate_helper(object, AnimationType::Animate);
}

quint64 ScriptedEffect::set(KWin::EffectWindow *window, KWin::AnimationEffect::Attribute attribute,
                            int ms, const QJSValue &to, const QJSValue &from, uint metaData, int curve,
                            int delay, bool fullScreen, bool keepAlive, uint shaderId)
{
    if (!isThere(window)) {
        return 0;
    }
    return AnimationEffect::set(window, attribute, metaData, timeFor(ms), fpx2FromScriptValue(to), easingCurve(curve),
                                delay, fpx2FromScriptValue(from), fullScreen, keepAlive, findShader(shaderId));
}

QJSValue ScriptedEffect::set(const QJSValue &object)
{
    return animate_helper(object, AnimationType::Set);
}

bool ScriptedEffect::retarget(quint64 animationId, const QJSValue &newTarget, int newRemainingTime)
{
    return AnimationEffect::retarget(animationId, fpx2FromScriptValue(newTarget), newRemainingTime != -1 ? std::make_optional(timeFor(newRemainingTime)) : std::nullopt);
}

bool ScriptedEffect::retarget(const QList<quint64> &animationIds, const QJSValue &newTarget, int newRemainingTime)
{
    return std::all_of(animationIds.begin(), animationIds.end(), [&](quint64 animationId) {
        return retarget(animationId, newTarget, newRemainingTime);
    });
}

bool ScriptedEffect::freezeInTime(quint64 animationId, qint64 frozenTime)
{
    return AnimationEffect::freezeInTime(animationId, frozenTime);
}

bool ScriptedEffect::freezeInTime(const QList<quint64> &animationIds, qint64 frozenTime)
{
    return std::all_of(animationIds.begin(), animationIds.end(), [&](quint64 animationId) {
        return AnimationEffect::freezeInTime(animationId, frozenTime);
    });
}

bool ScriptedEffect::redirect(quint64 animationId, Direction direction, TerminationFlags terminationFlags)
{
    return AnimationEffect::redirect(animationId, direction, terminationFlags);
}

bool ScriptedEffect::redirect(const QList<quint64> &animationIds, Direction direction, TerminationFlags terminationFlags)
{
    return std::all_of(animationIds.begin(), animationIds.end(), [&](quint64 animationId) {
        return redirect(animationId, direction, terminationFlags);
    });
}

bool ScriptedEffect::complete(quint64 animationId)
{
    return AnimationEffect::complete(animationId);
}

bool ScriptedEffect::complete(const QList<quint64> &animationIds)
{
    return std::all_of(animationIds.begin(), animationIds.end(), [&](quint64 animationId) {
        return complete(animationId);
    });
}

bool ScriptedEffect::cancel(quint64 animationId)
{
    return AnimationEffect::cancel(animationId);
}

bool ScriptedEffect::cancel(const QList<quint64> &animationIds)
{
    bool ret = false;
    const QPointer<ScriptedEffect> self(this); // The script can unload it when the whole screen is free again.
    for (const quint64 &animationId : animationIds) {
        ret |= cancel(animationId);
        if (!self) {
            break;
        }
    }
    return ret;
}

// Whoever has grabbed the window, if there is one
static void *grabber(EffectWindow *w, ScriptedEffect::DataRole role)
{
    return w ? w->data(role).value<void *>() : nullptr;
}

bool ScriptedEffect::isGrabbed(EffectWindow *w, ScriptedEffect::DataRole grabRole)
{
    void *holder = grabber(w, grabRole);
    return holder && holder != this;
}

bool ScriptedEffect::grab(EffectWindow *w, DataRole grabRole, bool force)
{
    if (!w || (isGrabbed(w, grabRole) && !force)) {
        return false;
    }
    if (grabber(w, grabRole) != this) {
        w->setData(grabRole, QVariant::fromValue(static_cast<void *>(this)));
    }
    return true;
}

bool ScriptedEffect::ungrab(EffectWindow *w, DataRole grabRole)
{
    if (isGrabbed(w, grabRole)) {
        return false;
    }
    if (grabber(w, grabRole)) {
        w->setData(grabRole, QVariant());
    }
    return true;
}

void ScriptedEffect::reconfigure(ReconfigureFlags flags)
{
    AnimationEffect::reconfigure(flags);
    if (m_config) {
        m_config->read();
    }
    Q_EMIT configChanged();
}

void ScriptedEffect::registerShortcut(const QString &objectName, const QString &text,
                                      const QString &keySequence, const QJSValue &callback)
{
    m_hooks.addShortcut(objectName, text, keySequence, callback);
}

bool ScriptedEffect::borderActivated(ElectricBorder edge)
{
    m_hooks.callEdge(edge);
    return true;
}

QJSValue ScriptedEffect::readConfig(const QString &key, const QJSValue &defaultValue)
{
    if (!m_config) {
        return defaultValue;
    }
    return m_engine->toScriptValue(m_config->property(key));
}

int ScriptedEffect::displayWidth() const
{
    return workspace()->geometry().width();
}

int ScriptedEffect::displayHeight() const
{
    return workspace()->geometry().height();
}

int ScriptedEffect::animationTime(int defaultTime) const
{
    return Effect::animationTime(std::chrono::milliseconds(defaultTime)).count();
}

bool ScriptedEffect::registerScreenEdge(int edge, const QJSValue &callback)
{
    return m_hooks.addEdge(edge, callback);
}

bool ScriptedEffect::registerRealtimeScreenEdge(int edge, const QJSValue &callback)
{
    return m_hooks.addRealtimeEdge(edge, callback);
}

bool ScriptedEffect::unregisterScreenEdge(int edge)
{
    return m_hooks.removeEdge(edge);
}

bool ScriptedEffect::registerTouchScreenEdge(int edge, const QJSValue &callback)
{
    return m_hooks.addTouchEdge(edge, callback);
}

bool ScriptedEffect::unregisterTouchScreenEdge(int edge)
{
    return m_hooks.removeTouchEdge(edge);
}

QJSEngine *ScriptedEffect::engine() const
{
    return m_engine;
}

uint ScriptedEffect::addFragmentShader(ShaderTrait traits, const QString &fragmentShaderFile)
{
    if (!effects->makeOpenGLContextCurrent()) {
        m_engine->throwError(QStringLiteral("Failed to make OpenGL context current"));
        return 0;
    }

    QString fragment;
    if (!fragmentShaderFile.isEmpty()) {
        fragment = QStandardPaths::locate(QStandardPaths::GenericDataLocation, QLatin1StringView("kwin/effects/") + m_effectName + QLatin1StringView("/contents/shaders/") + fragmentShaderFile);

        // Ensure backwards compatibility with older effects,
        // which provide shaders for both "core" and legacy.
        QString coreVersion = fragment;
        coreVersion.replace(".frag", "_core.frag");
        if (QFile::exists(coreVersion)) {
            fragment = coreVersion;
        }
    }

    auto shader = ShaderManager::instance()->generateShaderFromFile(static_cast<KWin::ShaderTraits>(int(traits)), {}, fragment);
    if (!shader) {
        m_engine->throwError(QStringLiteral("Shader failed to load"));
        // 0 is never a valid shader identifier, it's ensured the first shader gets id 1
        return 0;
    }

    const uint shaderId{m_nextShaderId};
    m_nextShaderId++;
    m_shaders[shaderId] = std::move(shader);
    return shaderId;
}

GLShader *ScriptedEffect::findShader(uint shaderId) const
{
    if (auto it = m_shaders.find(shaderId); it != m_shaders.end()) {
        return it->second.get();
    }
    return nullptr;
}

void ScriptedEffect::setUniform(uint shaderId, const QString &name, const QJSValue &value)
{
    auto shader = findShader(shaderId);
    if (!shader) {
        m_engine->throwError(QStringLiteral("Shader for given shaderId not found"));
        return;
    }
    if (!effects->makeOpenGLContextCurrent()) {
        m_engine->throwError(QStringLiteral("Failed to make OpenGL context current"));
        return;
    }
    const auto set = [&, place = name.toUtf8()](const auto &given) {
        if (!shader->setUniform(place.constData(), given)) {
            m_engine->throwError(QStringLiteral("Failed to set uniform ") + name);
        }
    };
    const auto at = [&](int i) {
        return float(value.property(i).toNumber());
    };
    ShaderBinder binder{shader};
    if (value.isNumber()) {
        set(float(value.toNumber()));
    } else if (value.isArray()) {
        switch (value.property(QStringLiteral("length")).toInt()) {
        case 2:
            set(QVector2D{at(0), at(1)});
            break;
        case 3:
            set(QVector3D{at(0), at(1), at(2)});
            break;
        case 4:
            set(QVector4D{at(0), at(1), at(2), at(3)});
            break;
        default:
            m_engine->throwError(QStringLiteral("Invalid number of elements in array"));
        }
    } else if (value.isString() || value.isVariant()) {
        if (const QColor color = value.isString() ? QColor(value.toString()) : value.toVariant().value<QColor>(); color.isValid()) {
            set(color);
        }
    } else {
        m_engine->throwError(QStringLiteral("Invalid value provided for uniform"));
    }
}

} // namespace

#include "moc_scriptedeffect.cpp"
